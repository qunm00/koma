// The preset list. This is the only file two Macs can change, so it is the only
// place a sync conflict can appear, and it is merged here instead of by hand.

use crate::paths::presets_path;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A saved start: what to call it, which project, how many minutes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub title: String,
    pub project: String,
    pub minutes: u32,
    pub updated_at: DateTime<FixedOffset>,
}

/// Read `presets.json` and every `presets.sync-conflict-*.json` beside it, and
/// fold them into one list: for each `id`, the newest `updated_at` wins. A file
/// that does not parse is skipped whole, so one bad copy cannot empty the list.
pub fn read_presets(data_dir: &Path) -> Vec<Preset> {
    let mut newest: BTreeMap<String, Preset> = BTreeMap::new();

    for path in preset_files(data_dir) {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(presets) = serde_json::from_str::<Vec<Preset>>(&text) else {
            continue;
        };
        for preset in presets {
            match newest.get(&preset.id) {
                Some(existing) if existing.updated_at >= preset.updated_at => {}
                _ => {
                    newest.insert(preset.id.clone(), preset);
                }
            }
        }
    }

    let mut presets: Vec<Preset> = newest.into_values().collect();
    presets.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.title.cmp(&b.title)));
    presets
}

/// Write the list as one whole file, through a rename, so a sync client never
/// sees a half-written one.
pub fn write_presets(data_dir: &Path, presets: &[Preset]) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let text = serde_json::to_string_pretty(presets)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let path = presets_path(data_dir);
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text)?;
    fs::rename(temp, path)
}

/// Add a preset, or replace the one with the same id.
pub fn upsert_preset(mut presets: Vec<Preset>, preset: Preset) -> Vec<Preset> {
    presets.retain(|p| p.id != preset.id);
    presets.push(preset);
    presets.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.title.cmp(&b.title)));
    presets
}

pub fn remove_preset(mut presets: Vec<Preset>, id: &str) -> Vec<Preset> {
    presets.retain(|p| p.id != id);
    presets
}

fn preset_files(data_dir: &Path) -> Vec<PathBuf> {
    let Ok(dir) = fs::read_dir(data_dir) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = dir
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                return false;
            };
            name.starts_with("presets") && name.ends_with(".json")
        })
        .collect();
    paths.sort();
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TempDir;
    use crate::wall;

    fn preset(id: &str, title: &str, minutes: u32, updated_at: &str) -> Preset {
        Preset {
            id: id.to_string(),
            title: title.to_string(),
            project: "sakuin".to_string(),
            minutes,
            updated_at: wall(updated_at),
        }
    }

    fn write_file(dir: &TempDir, name: &str, presets: &[Preset]) {
        fs::write(
            dir.path().join(name),
            serde_json::to_string(presets).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn merges_a_sync_conflict_copy_by_newest_updated_at() {
        let dir = TempDir::new();
        write_file(
            &dir,
            "presets.json",
            &[
                preset("a", "Review PR", 25, "2026-12-13T10:00:00+07:00"),
                preset("b", "Sakuin", 50, "2026-12-13T09:00:00+07:00"),
            ],
        );
        write_file(
            &dir,
            "presets.sync-conflict-20261213-101500-AAAAAAA.json",
            &[preset("a", "Review PR", 15, "2026-12-13T10:15:00+07:00")],
        );

        let merged = read_presets(dir.path());
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].title, "Review PR");
        assert_eq!(merged[0].minutes, 15);
        assert_eq!(merged[1].title, "Sakuin");
    }

    #[test]
    fn an_older_conflict_copy_does_not_win() {
        let dir = TempDir::new();
        write_file(
            &dir,
            "presets.json",
            &[preset("a", "Review PR", 25, "2026-12-13T10:00:00+07:00")],
        );
        write_file(
            &dir,
            "presets.sync-conflict-20261213-090000-AAAAAAA.json",
            &[preset("a", "Review PR", 5, "2026-12-13T09:00:00+07:00")],
        );

        assert_eq!(read_presets(dir.path())[0].minutes, 25);
    }

    #[test]
    fn a_corrupt_presets_file_is_skipped_whole() {
        let dir = TempDir::new();
        fs::write(dir.path().join("presets.json"), "{").unwrap();
        write_file(
            &dir,
            "presets.sync-conflict-20261213-101500-AAAAAAA.json",
            &[preset("a", "Review PR", 25, "2026-12-13T10:00:00+07:00")],
        );

        assert_eq!(read_presets(dir.path()).len(), 1);
    }

    #[test]
    fn a_missing_folder_reads_as_no_presets() {
        assert!(read_presets(Path::new("/nonexistent/koma")).is_empty());
    }

    #[test]
    fn removing_a_preset_removes_it_from_the_file() {
        let dir = TempDir::new();
        let presets = upsert_preset(
            upsert_preset(
                Vec::new(),
                preset("a", "Review PR", 25, "2026-12-13T10:00:00+07:00"),
            ),
            preset("b", "Sakuin", 50, "2026-12-13T11:00:00+07:00"),
        );
        write_presets(dir.path(), &presets).unwrap();
        assert_eq!(read_presets(dir.path()).len(), 2);

        let kept = remove_preset(read_presets(dir.path()), "a");
        write_presets(dir.path(), &kept).unwrap();

        let after = read_presets(dir.path());
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "b");
    }

    #[test]
    fn upserting_the_same_id_replaces_it_and_sorts_newest_first() {
        let presets = upsert_preset(
            vec![preset("a", "Review PR", 25, "2026-12-13T10:00:00+07:00")],
            preset("a", "Review PR", 15, "2026-12-13T12:00:00+07:00"),
        );
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].minutes, 15);
    }
}
