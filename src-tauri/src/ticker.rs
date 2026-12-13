// One second of a running session. This decides nothing about windows, so the
// rules are tested directly; the caller does the notification and the tray.

use crate::state::SessionState;
use koma_core::{Now, Session, write_running};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tick {
    /// Nothing is running.
    Idle,
    /// Still counting. `remaining_seconds` is what the menu bar shows.
    Counting { remaining_seconds: u32 },
    /// The deadline passed. The record is already appended.
    Finished { session: Session },
}

/// Advance the running session to `now`. A session whose deadline has passed is
/// finished, recorded, and cleared — exactly once, because the state is empty
/// after that.
pub fn tick(state: &mut SessionState, now: &dyn Now) -> Tick {
    let Some(running) = state.running.clone() else {
        return Tick::Idle;
    };

    // A clock jump would otherwise leave `started_at` describing a different
    // day from the one the session really ran on.
    let mut running = running;
    if running.reconcile(now) {
        let _ = write_running(&state.data_dir, &running);
        state.running = Some(running.clone());
    }

    if !running.is_due(now) {
        return Tick::Counting {
            remaining_seconds: koma_core::remaining_seconds(running.remaining(now)),
        };
    }

    match state.finish(running) {
        Ok(session) => Tick::Finished { session },
        Err(_) => Tick::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koma_core::End;
    use koma_core::read_log;
    use koma_core::testdir::TempDir;
    use koma_core::testing::FakeNow;

    fn state(dir: &TempDir) -> SessionState {
        SessionState::new(dir.path().to_path_buf(), "7f3a2b1c".to_string())
    }

    fn start(state: &mut SessionState, now: &FakeNow) {
        state
            .start("id-1".into(), "read", "sakuin", 1500, now)
            .unwrap();
    }

    #[test]
    fn tick_finishes_the_session_exactly_at_the_deadline() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        start(&mut state, &now);

        now.advance_secs(1499);
        assert_eq!(
            tick(&mut state, &now),
            Tick::Counting {
                remaining_seconds: 1
            }
        );
        assert!(read_log(&state.sessions_dir()).unwrap().sessions.is_empty());

        now.advance_secs(1);
        let Tick::Finished { session } = tick(&mut state, &now) else {
            panic!("expected the session to finish at its deadline");
        };
        assert_eq!(session.seconds, 1500);
        assert_eq!(session.end, End::Completed);
    }

    #[test]
    fn tick_reports_the_remaining_seconds_once_per_second() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        start(&mut state, &now);

        now.advance_secs(1);
        let first = tick(&mut state, &now);
        // The same second, with a little drift inside it.
        now.advance_millis(400);
        let second = tick(&mut state, &now);

        assert_eq!(first, second);
        assert_eq!(
            first,
            Tick::Counting {
                remaining_seconds: 1499
            }
        );
    }

    #[test]
    fn a_finished_session_is_appended_once_then_the_state_is_idle() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        start(&mut state, &now);

        now.advance_secs(1500);
        assert!(matches!(tick(&mut state, &now), Tick::Finished { .. }));
        assert_eq!(tick(&mut state, &now), Tick::Idle);

        assert_eq!(read_log(&state.sessions_dir()).unwrap().sessions.len(), 1);
    }

    #[test]
    fn tick_keeps_the_start_time_honest_after_a_clock_jump() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        start(&mut state, &now);

        now.advance_secs(600);
        now.jump_wall_back_secs(3600);

        assert_eq!(
            tick(&mut state, &now),
            Tick::Counting {
                remaining_seconds: 900
            }
        );
        // An hour has moved on the clock, so the stored start moved with it, and
        // the record will still say the session began 600 s before now.
        assert_eq!(
            state.running.as_ref().unwrap().started_at,
            koma_core::wall("2026-12-13T08:41:07+07:00")
        );
    }

    #[test]
    fn tick_with_nothing_running_is_idle() {
        let dir = TempDir::new();
        let mut state = state(&dir);
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        assert_eq!(tick(&mut state, &now), Tick::Idle);
    }
}
