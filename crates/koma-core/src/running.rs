// The session that is running right now, on disk so a quit cannot lose it.

use crate::clock::{Now, Running};
#[cfg(feature = "device")]
use crate::paths::device_path;
use crate::paths::running_path;
use crate::session::{End, Session, VERSION};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

/// What `running.json` holds. The monotonic clock restarts with the process, so
/// only the wall clock is stored; `resume` rebuilds the rest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredRunning {
    id: String,
    device: String,
    title: String,
    project: String,
    started_at: chrono::DateTime<chrono::FixedOffset>,
    target_seconds: u32,
}

/// What was found on launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resume {
    /// Still counting. Its deadlines are already rebased onto this process.
    Running(Running),
    /// The deadline passed while the app was closed or the Mac was asleep. This
    /// is the record to append.
    Finished(Session),
}

pub fn write_running(app_dir: &Path, running: &Running) -> io::Result<()> {
    let stored = StoredRunning {
        id: running.id.clone(),
        device: running.device.clone(),
        title: running.title.clone(),
        project: running.project.clone(),
        started_at: running.started_at,
        target_seconds: running.target_seconds,
    };
    let text = serde_json::to_string_pretty(&stored)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let path = running_path(app_dir);
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text)?;
    fs::rename(temp, path)
}

/// A missing file is not an error. A corrupt one is also not an error: it can
/// only mean a crash mid-write, and there is nothing to resume from it.
pub fn read_running(app_dir: &Path) -> io::Result<Option<Running>> {
    let text = match fs::read_to_string(running_path(app_dir)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let Ok(stored) = serde_json::from_str::<StoredRunning>(&text) else {
        return Ok(None);
    };
    Ok(Some(rebased(stored, &crate::clock::SystemNow)))
}

pub fn clear_running(app_dir: &Path) -> io::Result<()> {
    match fs::remove_file(running_path(app_dir)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Continue a session from a previous run, or turn it into a record when its
/// deadline passed while nothing was watching.
pub fn resume(app_dir: &Path, now: &dyn Now) -> io::Result<Option<Resume>> {
    let text = match fs::read_to_string(running_path(app_dir)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let Ok(stored) = serde_json::from_str::<StoredRunning>(&text) else {
        return Ok(None);
    };

    let target_seconds = stored.target_seconds.max(1);
    let deadline_wall = stored.started_at + chrono::Duration::seconds(i64::from(target_seconds));

    if now.wall() >= deadline_wall {
        return Ok(Some(Resume::Finished(Session {
            version: VERSION,
            id: stored.id,
            device: stored.device,
            title: stored.title,
            project: stored.project,
            started_at: stored.started_at,
            seconds: target_seconds,
            target_seconds,
            end: End::Completed,
        })));
    }

    Ok(Some(Resume::Running(rebased(stored, now))))
}

/// Rebuild a `Running` for this process. The monotonic clock restarted, so the
/// time already spent is carried as an offset measured on the wall clock, and
/// the monotonic anchor starts here.
fn rebased(stored: StoredRunning, now: &dyn Now) -> Running {
    let target_seconds = stored.target_seconds.max(1);
    let elapsed_ms = (now.wall() - stored.started_at).num_milliseconds().max(0) as u64;

    Running {
        id: stored.id,
        device: stored.device,
        title: stored.title,
        project: stored.project,
        started_at: stored.started_at,
        target_seconds,
        started_mono: now.mono_millis(),
        elapsed_offset_ms: elapsed_ms,
    }
}

/// The device id, created on first use. It lives beside the cache, never in the
/// synced folder, so two Macs never share one. Off in the browser build, which
/// never mints one.
#[cfg(feature = "device")]
pub fn device_id(app_dir: &Path) -> io::Result<String> {
    let path = device_path(app_dir);
    if let Ok(text) = fs::read_to_string(&path)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(id) = value.get("id").and_then(|v| v.as_str())
        && !id.is_empty()
    {
        return Ok(id.to_string());
    }

    let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
    fs::create_dir_all(app_dir)?;
    fs::write(&path, format!("{{\"id\":\"{id}\"}}\n"))?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Now;
    use crate::testdir::TempDir;
    use crate::testing::FakeNow;
    use crate::wall;

    fn stored_running(now: &dyn Now) -> Running {
        Running::new(
            "0199a2c4-5d31-7c8e-9a11-2f9b7c0d4e10".to_string(),
            "7f3a2b1c".to_string(),
            "read".to_string(),
            "sakuin".to_string(),
            1500,
            now,
        )
    }

    #[test]
    fn resumes_a_session_still_inside_its_deadline() {
        let dir = TempDir::new();
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        write_running(dir.path(), &stored_running(&now)).unwrap();

        now.advance_secs(60);
        // A new process: the monotonic clock starts again at zero.
        now.restart_mono();

        let Some(Resume::Running(running)) = resume(dir.path(), &now).unwrap() else {
            panic!("expected a running session");
        };
        assert_eq!(running.remaining(&now).as_secs(), 1440);
        assert_eq!(running.title, "read");
        assert_eq!(running.target_seconds, 1500);
    }

    #[test]
    fn a_resumed_session_still_counts_the_time_before_the_quit() {
        let dir = TempDir::new();
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        write_running(dir.path(), &stored_running(&now)).unwrap();

        now.advance_secs(60);
        now.restart_mono();
        let Some(Resume::Running(running)) = resume(dir.path(), &now).unwrap() else {
            panic!("expected a running session");
        };
        assert_eq!(running.elapsed_seconds(&now), 60);

        now.advance_secs(10);
        assert_eq!(running.stop(&now).seconds, 70);
    }

    #[test]
    fn records_a_session_completed_while_the_app_was_closed() {
        let dir = TempDir::new();
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        write_running(dir.path(), &stored_running(&now)).unwrap();

        now.advance_secs(3 * 3600);
        now.restart_mono();

        let Some(Resume::Finished(session)) = resume(dir.path(), &now).unwrap() else {
            panic!("expected a finished session");
        };
        // It ended at its deadline, not when the app happened to launch.
        assert_eq!(session.seconds, 1500);
        assert_eq!(session.end, End::Completed);
        assert_eq!(session.started_at, wall("2026-12-13T09:41:07+07:00"));
    }

    #[test]
    fn a_missing_or_corrupt_running_file_resumes_nothing() {
        let dir = TempDir::new();
        assert!(
            resume(dir.path(), &FakeNow::at("2026-12-13T09:41:07+07:00"))
                .unwrap()
                .is_none()
        );

        fs::write(dir.path().join("running.json"), "not json").unwrap();
        assert!(
            resume(dir.path(), &FakeNow::at("2026-12-13T09:41:07+07:00"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn clearing_running_twice_is_fine() {
        let dir = TempDir::new();
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        write_running(dir.path(), &stored_running(&now)).unwrap();
        clear_running(dir.path()).unwrap();
        clear_running(dir.path()).unwrap();
        assert!(read_running(dir.path()).unwrap().is_none());
    }

    #[test]
    fn a_device_id_is_stable_across_calls() {
        let dir = TempDir::new();
        let first = device_id(dir.path()).unwrap();
        assert_eq!(first, device_id(dir.path()).unwrap());
        assert_eq!(first.len(), 8);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
