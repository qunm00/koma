// The state behind the IPC surface: what is running, and the files it touches.
// No Tauri types live here, so the rules are tested without an app handle.

use koma_core::{
    Now, Resume, Running, Session, append_session, clear_running, resume, sessions_dir,
    write_running,
};
use std::io;
use std::path::{Path, PathBuf};

/// The error a caller is allowed to read. Starting twice or starting nothing is
/// a mistake in the click, not a crash.
#[derive(Debug, PartialEq, Eq)]
pub enum StartError {
    AlreadyRunning,
    NoTitle,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::AlreadyRunning => write!(f, "a session is already running"),
            StartError::NoTitle => write!(f, "a session needs a title"),
        }
    }
}

/// The longest a session may be: one day.
pub const MAX_TARGET_SECONDS: u32 = 86_400;

#[derive(Debug, Clone)]
pub struct SessionState {
    pub data_dir: PathBuf,
    pub device: String,
    pub running: Option<Running>,
}

impl SessionState {
    pub fn new(data_dir: PathBuf, device: String) -> SessionState {
        SessionState {
            data_dir,
            device,
            running: None,
        }
    }

    /// Take over a session that was running when the app last stopped.
    pub fn adopt(&mut self, found: Resume) -> Option<Session> {
        match found {
            Resume::Running(running) => {
                self.running = Some(running);
                None
            }
            Resume::Finished(session) => {
                let _ = self.record(&session);
                let _ = clear_running(&self.data_dir);
                Some(session)
            }
        }
    }

    /// Start a session. Writes `running.json` so a quit cannot lose it.
    pub fn start(
        &mut self,
        id: String,
        title: &str,
        project: &str,
        target_seconds: u32,
        now: &dyn Now,
    ) -> Result<(), StartError> {
        if self.running.is_some() {
            return Err(StartError::AlreadyRunning);
        }
        if title.trim().is_empty() {
            return Err(StartError::NoTitle);
        }

        let running = Running::new(
            id,
            self.device.clone(),
            title.to_string(),
            project.to_string(),
            target_seconds.clamp(1, MAX_TARGET_SECONDS),
            now,
        );
        let _ = write_running(&self.data_dir, &running);
        self.running = Some(running);
        Ok(())
    }

    /// End by hand and record what ran.
    pub fn stop(&mut self, now: &dyn Now) -> io::Result<Option<Session>> {
        let Some(running) = self.running.take() else {
            return Ok(None);
        };
        let session = running.stop(now);
        self.record(&session)?;
        clear_running(&self.data_dir)?;
        Ok(Some(session))
    }

    /// End by hand and record nothing.
    pub fn cancel(&mut self) -> io::Result<()> {
        self.running = None;
        clear_running(&self.data_dir)
    }

    /// Record a session that reached its deadline.
    pub fn finish(&mut self, running: Running) -> io::Result<Session> {
        let session = running.finish();
        self.record(&session)?;
        clear_running(&self.data_dir)?;
        self.running = None;
        Ok(session)
    }

    pub fn sessions_dir(&self) -> PathBuf {
        sessions_dir(&self.data_dir)
    }

    fn record(&self, session: &Session) -> io::Result<()> {
        append_session(&self.sessions_dir(), &self.device, session)
    }

    /// Pick up a session left on disk by a previous run, or record one whose
    /// deadline passed while nothing was watching.
    pub fn resume_from_disk(&mut self, now: &dyn Now) -> Option<Session> {
        match resume(Path::new(&self.data_dir), now) {
            Ok(Some(found)) => self.adopt(found),
            Ok(None) | Err(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koma_core::testdir::TempDir;
    use koma_core::testing::FakeNow;
    use koma_core::{End, read_log};

    fn state(dir: &TempDir) -> SessionState {
        SessionState::new(dir.path().to_path_buf(), "7f3a2b1c".to_string())
    }

    #[test]
    fn start_then_stop_writes_one_line() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");

        state
            .start("id-1".into(), "read", "sakuin", 1500, &now)
            .unwrap();
        now.advance_secs(742);
        let session = state.stop(&now).unwrap().unwrap();

        assert_eq!(session.seconds, 742);
        assert_eq!(session.end, End::Stopped);

        let log = read_log(&state.sessions_dir()).unwrap();
        assert_eq!(log.sessions.len(), 1);
        assert_eq!(log.sessions[0].id, "id-1");
    }

    #[test]
    fn a_second_start_is_rejected() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");

        state
            .start("id-1".into(), "read", "sakuin", 1500, &now)
            .unwrap();
        let second = state.start("id-2".into(), "write", "desuku", 1500, &now);

        assert_eq!(second, Err(StartError::AlreadyRunning));
        assert_eq!(state.running.as_ref().unwrap().id, "id-1");
    }

    #[test]
    fn a_session_without_a_title_is_rejected() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");

        assert_eq!(
            state.start("id-1".into(), "   ", "sakuin", 1500, &now),
            Err(StartError::NoTitle)
        );
    }

    #[test]
    fn cancel_writes_nothing_and_clears_running_json() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");

        state
            .start("id-1".into(), "read", "sakuin", 1500, &now)
            .unwrap();
        now.advance_secs(60);
        state.cancel().unwrap();

        assert!(read_log(&state.sessions_dir()).unwrap().sessions.is_empty());
        assert!(!dir.path().join("running.json").exists());
        assert!(state.running.is_none());
    }

    #[test]
    fn a_target_is_clamped_to_one_day() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");

        state
            .start("id-1".into(), "read", "sakuin", 999_999, &now)
            .unwrap();
        assert_eq!(
            state.running.as_ref().unwrap().target_seconds,
            MAX_TARGET_SECONDS
        );
    }

    #[test]
    fn a_finished_session_is_recorded_and_running_is_cleared() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        state
            .start("id-1".into(), "read", "sakuin", 1500, &now)
            .unwrap();

        let running = state.running.clone().unwrap();
        now.advance_secs(1500);
        let session = state.finish(running).unwrap();

        assert_eq!(session.seconds, 1500);
        assert_eq!(session.end, End::Completed);
        assert!(state.running.is_none());
        assert!(!dir.path().join("running.json").exists());
        assert_eq!(read_log(&state.sessions_dir()).unwrap().sessions.len(), 1);
    }

    #[test]
    fn starting_writes_running_json_so_a_quit_cannot_lose_it() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        state
            .start("id-1".into(), "read", "sakuin", 1500, &now)
            .unwrap();

        assert!(dir.path().join("running.json").exists());
    }
}
