// Watch the data folder, so a session another Mac recorded shows up without a
// restart. Only the synced files matter: a change to the cache or to
// `running.json` is this app talking to itself.

use notify::{RecursiveMode, Watcher};
use std::path::Path;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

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

/// Start watching. The watcher lives in the thread that reads its events, so it
/// stays alive for as long as the app does.
pub fn start(app: AppHandle) -> notify::Result<()> {
    let data_dir = app
        .try_state::<crate::AppCtx>()
        .map(|ctx| ctx.data_dir())
        .unwrap_or_default();

    if data_dir.as_os_str().is_empty() {
        return Ok(());
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = tx.send(event);
    })?;
    watcher.watch(&data_dir, RecursiveMode::Recursive)?;

    std::thread::spawn(move || {
        // Moved into this thread so the watcher is not dropped.
        let _watcher = watcher;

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

            // The views poll on their own schedule, so this event is a hint, not
            // the only path to a redraw.
            let _ = app.emit("sessions-changed", ());
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::should_refresh;
    use std::path::Path;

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
}
