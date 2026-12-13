//! Test doubles shared by the crate's own tests.

use crate::clock::Now;
use crate::wall;
use chrono::{DateTime, FixedOffset};
use std::cell::Cell;

/// A clock you can move by hand. Advancing moves the wall and the monotonic
/// clock together; a jump moves only the wall clock, which is what a DST change,
/// a flight, or a manual correction looks like.
#[derive(Debug)]
pub struct FakeNow {
    wall: Cell<DateTime<FixedOffset>>,
    mono: Cell<u64>,
}

impl FakeNow {
    pub fn at(text: &str) -> FakeNow {
        FakeNow {
            wall: Cell::new(wall(text)),
            mono: Cell::new(0),
        }
    }

    pub fn advance_secs(&self, seconds: u64) {
        self.wall
            .set(self.wall.get() + chrono::Duration::seconds(seconds as i64));
        self.mono.set(self.mono.get() + seconds * 1000);
    }

    /// Less than a second, for a test that ticks twice inside one second.
    pub fn advance_millis(&self, millis: u64) {
        self.wall.set(
            self.wall.get() + chrono::Duration::milliseconds(millis.min(i64::MAX as u64) as i64),
        );
        self.mono.set(self.mono.get() + millis);
    }

    pub fn jump_wall_back_secs(&self, seconds: i64) {
        self.wall
            .set(self.wall.get() - chrono::Duration::seconds(seconds));
    }

    /// A new process: the monotonic clock restarts at zero while the wall clock
    /// keeps going.
    pub fn restart_mono(&self) {
        self.mono.set(0);
    }
}

impl Now for FakeNow {
    fn wall(&self) -> DateTime<FixedOffset> {
        self.wall.get()
    }

    fn mono_millis(&self) -> u64 {
        self.mono.get()
    }
}
