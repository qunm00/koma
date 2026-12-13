// The append-only session log: one file per device, written once, never edited.

use crate::session::Session;
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// What one read of the folder found. `skipped_lines` counts lines that were
/// present but unreadable, so a torn file shows up instead of disappearing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LoadedLog {
    pub sessions: Vec<Session>,
    pub skipped_lines: usize,
}

/// The log file one device owns. No two devices ever write the same path.
pub fn device_file_name(device: &str) -> String {
    format!("sessions-{device}.jsonl")
}

/// Add one session. The line is written in a single append and flushed, so a
/// crash leaves either the whole line or none of it, and a sync client never
/// sees a half-written line from us.
pub fn append_session(sessions_dir: &Path, device: &str, session: &Session) -> io::Result<()> {
    fs::create_dir_all(sessions_dir)?;
    let path = sessions_dir.join(device_file_name(device));
    let mut file = OpenOptions::new().append(true).create(true).open(path)?;
    let mut bytes = session.to_line().into_bytes();
    bytes.push(b'\n');
    file.write_all(&bytes)?;
    file.sync_data()
}

/// Read every `sessions-*.jsonl` in the folder. A missing folder is an empty
/// log, not an error: a first launch has nothing to read.
pub fn read_log(sessions_dir: &Path) -> io::Result<LoadedLog> {
    let mut loaded = LoadedLog::default();
    let mut seen: HashSet<String> = HashSet::new();

    for path in log_files(sessions_dir)? {
        let bytes = fs::read(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match Session::from_line(line) {
                Ok(session) => {
                    if seen.insert(session.id.clone()) {
                        loaded.sessions.push(session);
                    }
                }
                Err(_) => loaded.skipped_lines += 1,
            }
        }
    }

    loaded.sessions.sort_by_key(|a| a.started_at);
    Ok(loaded)
}

fn log_files(sessions_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let dir = match fs::read_dir(sessions_dir) {
        Ok(dir) => dir,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };

    let mut paths: Vec<PathBuf> = dir
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("sessions-") && name.ends_with(".jsonl")
        })
        .collect();
    paths.sort();
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{End, wall};
    use std::path::PathBuf;

    #[test]
    fn appends_one_line_and_never_rewrites_the_file() {
        let dir = TempDir::new();
        append_session(dir.path(), "aaaa", &sample(1, "first")).unwrap();
        append_session(dir.path(), "aaaa", &sample(2, "second")).unwrap();

        let text = fs::read_to_string(dir.path().join("sessions-aaaa.jsonl")).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.ends_with('\n'));
        assert_eq!(read_log(dir.path()).unwrap().sessions.len(), 2);
    }

    #[test]
    fn skips_a_truncated_last_line_and_keeps_the_rest() {
        let dir = TempDir::new();
        append_session(dir.path(), "aaaa", &sample(1, "first")).unwrap();
        let mut file = OpenOptions::new()
            .append(true)
            .open(dir.path().join("sessions-aaaa.jsonl"))
            .unwrap();
        file.write_all(b"{\"v\":1,\"id\":\"0199a2c4-5d31").unwrap();
        drop(file);

        let loaded = read_log(dir.path()).unwrap();
        assert_eq!(loaded.sessions.len(), 1);
        assert_eq!(loaded.skipped_lines, 1);
    }

    #[test]
    fn dedupes_the_same_id_across_two_files_first_wins() {
        let dir = TempDir::new();
        append_session(dir.path(), "aaaa", &sample(1, "first")).unwrap();
        append_session(dir.path(), "bbbb", &sample(1, "second")).unwrap();

        let loaded = read_log(dir.path()).unwrap();
        assert_eq!(loaded.sessions.len(), 1);
        assert_eq!(loaded.sessions[0].title, "first");
    }

    #[test]
    fn reads_a_missing_folder_as_an_empty_log() {
        let loaded = read_log(Path::new("/nonexistent/koma/sessions")).unwrap();
        assert_eq!(loaded, LoadedLog::default());
    }

    #[test]
    fn ignores_files_that_are_not_session_logs() {
        let dir = TempDir::new();
        fs::write(
            dir.path()
                .join("presets.sync-conflict-20261213-101500-AAAAAAA.json"),
            "[]",
        )
        .unwrap();
        fs::write(dir.path().join("notes.txt"), "hello").unwrap();
        assert_eq!(read_log(dir.path()).unwrap(), LoadedLog::default());
    }

    #[test]
    fn keeps_a_title_with_trailing_spaces_and_an_emoji() {
        let dir = TempDir::new();
        let mut session = sample(1, "  🔥 focus  ");
        session.project = "Sakuin".to_string();
        append_session(dir.path(), "aaaa", &session).unwrap();

        let loaded = read_log(dir.path()).unwrap();
        assert_eq!(loaded.sessions[0].title, "  🔥 focus  ");
        assert_eq!(loaded.sessions[0].project, "Sakuin");
    }

    fn sample(n: u8, title: &str) -> Session {
        Session {
            version: crate::VERSION,
            id: format!("0199a2c4-5d31-7c8e-9a11-2f9b7c0d4e{n:02}"),
            device: "7f3a2b1c".to_string(),
            title: title.to_string(),
            project: "sakuin".to_string(),
            started_at: wall(&format!("2026-12-13T09:4{n}:07+07:00")),
            seconds: 1500,
            target_seconds: 1500,
            end: End::Completed,
        }
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "koma-test-{}-{}",
                std::process::id(),
                next_id()
            ));
            fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn next_id() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }
}
