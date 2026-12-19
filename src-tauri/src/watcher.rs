// Watch the data folder, so a session another Mac recorded shows up without a
// restart. Only the synced files matter: a change to the cache or to
// `running.json` is this app talking to itself.

use notify::{RecursiveMode, Watcher};
use std::path::Path;
use std::time::Duration;

/// True for the files another process, or another Mac through Syncthing, can
/// legitimately change.
pub fn should_refresh(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };

    if name.starts_with("sessions-") && name.ends_with(".jsonl") {
        return true;
    }

    name.starts_with("presets") && name.ends_with(".json") && !name.ends_with(".tmp")
}

/// A watcher on one folder. Dropping it stops the watch and ends its thread,
/// which is what lets the app move to another folder without leaking a watcher.
pub struct FolderWatcher {
    _watcher: notify::RecommendedWatcher,
}

impl FolderWatcher {
    /// Start watching `data_dir` and call `on_change` after a burst of changes
    /// settles.
    pub fn start<F>(data_dir: &Path, on_change: F) -> notify::Result<FolderWatcher>
    where
        F: Fn() + Send + 'static,
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |event| {
            let _ = tx.send(event);
        })?;
        watcher.watch(data_dir, RecursiveMode::Recursive)?;

        std::thread::spawn(move || {
            while let Ok(event) = rx.recv() {
                let Ok(event) = event else {
                    continue;
                };
                if !event.paths.iter().any(|path| should_refresh(path)) {
                    continue;
                }

                // A sync client writes a folder in bursts; wait for it to settle.
                std::thread::sleep(Duration::from_millis(500));
                while rx.try_recv().is_ok() {}

                on_change();
            }
        });

        Ok(FolderWatcher { _watcher: watcher })
    }
}

#[cfg(test)]
mod tests {
    use super::{FolderWatcher, should_refresh};
    use koma_core::testdir::TempDir;
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn only_session_and_preset_files_trigger_a_refresh() {
        assert!(should_refresh(Path::new(
            "sessions/sessions-7f3a2b1c.jsonl"
        )));
        assert!(should_refresh(Path::new(
            "presets.sync-conflict-20261213-101500-AAAAAAA.json"
        )));
        assert!(should_refresh(Path::new("presets.json")));
    }

    #[test]
    fn the_cache_and_the_running_file_are_ours_alone() {
        assert!(!should_refresh(Path::new("cache.db")));
        assert!(!should_refresh(Path::new("cache.db-wal")));
        assert!(!should_refresh(Path::new("running.json")));
        assert!(!should_refresh(Path::new("presets.json.tmp")));
        assert!(!should_refresh(Path::new("device.json")));
        assert!(!should_refresh(Path::new("sessions")));
    }

    #[test]
    fn a_new_line_in_the_watched_folder_calls_back() {
        let dir = TempDir::new();
        let (tx, rx) = mpsc::channel();
        let _watcher = FolderWatcher::start(dir.path(), move || {
            let _ = tx.send(());
        })
        .unwrap();

        // Let inotify register before the file appears.
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(dir.path().join("sessions-aaaa.jsonl"), "{}\n").unwrap();

        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());
    }

    #[test]
    fn a_watcher_moved_to_another_folder_sees_the_new_folder() {
        let old = TempDir::new();
        let new = TempDir::new();
        let (tx, rx) = mpsc::channel();

        let first = FolderWatcher::start(old.path(), {
            let tx = tx.clone();
            move || {
                let _ = tx.send("old");
            }
        })
        .unwrap();

        // Move the watch, the way switching the data folder does.
        drop(first);
        let _second = FolderWatcher::start(new.path(), move || {
            let _ = tx.send("new");
        })
        .unwrap();

        std::thread::sleep(Duration::from_millis(200));
        // A write in the old folder must not be heard any more.
        std::fs::write(old.path().join("sessions-old.jsonl"), "{}\n").unwrap();
        std::fs::write(new.path().join("sessions-new.jsonl"), "{}\n").unwrap();

        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).ok(), Some("new"));
    }
}
