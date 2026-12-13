// The running session and its rules. The length of a session is measured on the
// monotonic clock; the wall clock only says when it started.

use crate::session::{End, Session, VERSION};
use chrono::{DateTime, FixedOffset};
use std::time::{Duration, Instant};

/// The two clocks a session needs. Tests supply a fake; the app supplies
/// `SystemNow`.
pub trait Now {
    /// Wall-clock time with the local offset. Visible to the user, and stored
    /// in the record.
    fn wall(&self) -> DateTime<FixedOffset>;
    /// A monotonic count of milliseconds. Sleep does not move it backwards, and
    /// neither does a clock change.
    fn mono_millis(&self) -> u64;
}

/// The countdown number for a remaining duration, rounded up. A countdown that
/// truncates drops its display half a second after the tick; rounding up keeps
/// `25:00` on screen for the whole first second and `0:01` for the whole last.
pub fn remaining_seconds(left: Duration) -> u32 {
    let seconds = left.as_millis().div_ceil(1000);
    seconds.min(u128::from(u32::MAX)) as u32
}

/// The real clocks.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemNow;

impl Now for SystemNow {
    fn wall(&self) -> DateTime<FixedOffset> {
        chrono::Local::now().fixed_offset()
    }

    fn mono_millis(&self) -> u64 {
        static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        ORIGIN.get_or_init(Instant::now).elapsed().as_millis() as u64
    }
}

/// A session that is counting down. It carries everything the record needs, so
/// finishing it cannot lose the identity it was started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub id: String,
    pub device: String,
    pub title: String,
    pub project: String,
    pub started_at: DateTime<FixedOffset>,
    /// At least one second. A zero-second target is not a session.
    pub target_seconds: u32,
    /// The monotonic clock when this process took the session over.
    pub started_mono: u64,
    /// Time already spent before this process took over, which is what a session
    /// resumed after a quit carries. Zero for a session started here.
    pub elapsed_offset_ms: u64,
}

impl Running {
    pub fn new(
        id: String,
        device: String,
        title: String,
        project: String,
        target_seconds: u32,
        now: &dyn Now,
    ) -> Running {
        let target_seconds = target_seconds.max(1);
        let started_mono = now.mono_millis();
        Running {
            id,
            device,
            title,
            project,
            started_at: now.wall(),
            target_seconds,
            started_mono,
            elapsed_offset_ms: 0,
        }
    }

    fn elapsed_millis(&self, now: &dyn Now) -> u64 {
        self.elapsed_offset_ms
            .saturating_add(now.mono_millis().saturating_sub(self.started_mono))
    }

    /// Time left, never negative.
    pub fn remaining(&self, now: &dyn Now) -> Duration {
        Duration::from_millis(
            (u64::from(self.target_seconds) * 1000).saturating_sub(self.elapsed_millis(now)),
        )
    }

    /// Seconds to record if the session ends now, never more than the target.
    pub fn elapsed_seconds(&self, now: &dyn Now) -> u32 {
        let seconds = (self.elapsed_millis(now) / 1000).min(u64::from(u32::MAX)) as u32;
        seconds.min(self.target_seconds)
    }

    pub fn is_due(&self, now: &dyn Now) -> bool {
        self.elapsed_millis(now) >= u64::from(self.target_seconds) * 1000
    }

    /// The wall time this session ends. After `reconcile` this stays true even
    /// if the system clock moved.
    pub fn deadline_wall(&self) -> DateTime<FixedOffset> {
        self.started_at + chrono::Duration::seconds(i64::from(self.target_seconds))
    }

    /// Reached zero: the record holds the full target.
    pub fn finish(self) -> Session {
        let target_seconds = self.target_seconds;
        self.record(target_seconds, End::Completed)
    }

    /// Ended by hand: the record holds what ran.
    pub fn stop(self, now: &dyn Now) -> Session {
        let seconds = self.elapsed_seconds(now);
        self.record(seconds, End::Stopped)
    }

    fn record(self, seconds: u32, end: End) -> Session {
        Session {
            version: VERSION,
            id: self.id,
            device: self.device,
            title: self.title,
            project: self.project,
            started_at: self.started_at,
            seconds,
            target_seconds: self.target_seconds,
            end,
        }
    }

    /// The wall clock and the monotonic clock disagree — a DST change, a flight,
    /// an NTP correction, or a person setting the date. The session keeps the
    /// length it really ran, so `started_at` moves instead of the deadline.
    /// Returns whether anything changed.
    pub fn reconcile(&mut self, now: &dyn Now) -> bool {
        let mono_elapsed = self.elapsed_millis(now) / 1000;
        let wall_elapsed = (now.wall() - self.started_at).num_seconds();

        if (wall_elapsed - mono_elapsed as i64).abs() <= 120 {
            return false;
        }

        self.started_at = now.wall() - chrono::Duration::seconds(mono_elapsed as i64);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeNow;
    use crate::wall;

    fn running(now: &FakeNow) -> Running {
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
    fn stopping_after_12_of_25_minutes_records_12_minutes() {
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        let r = running(&now);
        now.advance_secs(742);

        let session = r.stop(&now);
        assert_eq!(session.seconds, 742);
        assert_eq!(session.target_seconds, 1500);
        assert_eq!(session.end, End::Stopped);
        assert_eq!(session.started_at, wall("2026-12-13T09:41:07+07:00"));
        assert_eq!(session.id, "0199a2c4-5d31-7c8e-9a11-2f9b7c0d4e10");
    }

    #[test]
    fn a_backward_clock_jump_does_not_extend_the_session() {
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        let mut r = running(&now);
        now.advance_secs(600);
        now.jump_wall_back_secs(3600);

        // Before the next reconcile, the wall clock alone would claim hours are
        // left. Remaining time comes from the monotonic clock.
        assert_eq!(r.remaining(&now).as_secs(), 900);

        assert!(r.reconcile(&now));
        assert_eq!(r.remaining(&now).as_secs(), 900);
        assert_eq!(r.elapsed_seconds(&now), 600);
        // The clock now reads an hour earlier, so the session reads as starting
        // 600 s before 08:51:07, and ends 25 minutes after that. Remaining time is
        // unchanged: the length came from the monotonic clock, not this one.
        assert_eq!(r.deadline_wall(), wall("2026-12-13T09:06:07+07:00"));
    }

    #[test]
    fn a_small_drift_changes_nothing() {
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        let mut r = running(&now);
        now.advance_secs(60);
        now.jump_wall_back_secs(30);
        assert!(!r.reconcile(&now));
        assert_eq!(r.started_at, wall("2026-12-13T09:41:07+07:00"));
    }

    #[test]
    fn finish_always_records_the_target() {
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        let r = running(&now);
        now.advance_secs(2000);

        let session = r.finish();
        assert_eq!(session.seconds, 1500);
        assert_eq!(session.end, End::Completed);
        assert_eq!(session.started_at, wall("2026-12-13T09:41:07+07:00"));
    }

    #[test]
    fn elapsed_is_capped_at_the_target() {
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        let r = running(&now);
        now.advance_secs(2000);
        assert_eq!(r.stop(&now).seconds, 1500);
    }

    #[test]
    fn a_session_is_due_when_the_deadline_passes() {
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        let r = running(&now);
        now.advance_secs(1499);
        assert!(!r.is_due(&now));
        now.advance_secs(1);
        assert!(r.is_due(&now));
    }

    #[test]
    fn the_countdown_number_rounds_up_so_it_changes_once_a_second() {
        assert_eq!(remaining_seconds(Duration::from_secs(1500)), 1500);
        assert_eq!(remaining_seconds(Duration::from_millis(1_499_500)), 1500);
        assert_eq!(remaining_seconds(Duration::from_millis(1_498_600)), 1499);
        assert_eq!(remaining_seconds(Duration::from_millis(1)), 1);
        assert_eq!(remaining_seconds(Duration::ZERO), 0);
    }

    #[test]
    fn a_target_under_one_second_becomes_one() {
        let now = FakeNow::at("2026-12-13T09:41:07+07:00");
        let r = Running::new("id".into(), "dev".into(), "t".into(), "p".into(), 0, &now);
        assert_eq!(r.target_seconds, 1);
    }
}
