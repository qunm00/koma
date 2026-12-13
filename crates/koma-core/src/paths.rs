// Where koma keeps each file. Only `sessions/` and `presets.json` are meant to
// be synced; the rest is local to this Mac.

use std::path::{Path, PathBuf};

/// The folder holding this Mac's session logs.
pub fn sessions_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("sessions")
}

/// The shared preset list, written whole and merged by `presets.rs`.
pub fn presets_path(app_dir: &Path) -> PathBuf {
    app_dir.join("presets.json")
}

/// The session that is running, if any.
pub fn running_path(app_dir: &Path) -> PathBuf {
    app_dir.join("running.json")
}

/// This Mac's short id.
pub fn device_path(app_dir: &Path) -> PathBuf {
    app_dir.join("device.json")
}

/// The SQLite cache. Never inside the synced folder.
pub fn cache_path(app_dir: &Path) -> PathBuf {
    app_dir.join("cache.db")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_synced_files_sit_under_the_data_folder() {
        let dir = Path::new("/data/koma");
        assert_eq!(sessions_dir(dir), Path::new("/data/koma/sessions"));
        assert_eq!(presets_path(dir), Path::new("/data/koma/presets.json"));
    }

    #[test]
    fn the_cache_is_not_in_the_sessions_folder() {
        let dir = Path::new("/data/koma");
        assert!(!cache_path(dir).starts_with(sessions_dir(dir)));
    }
}
