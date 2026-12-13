//! koma-core: the session record, the append-only log, the clock, and the
//! aggregation. It builds for the host and for wasm32, so its rules are tested
//! natively and used directly by the Leptos views.

pub mod paths;
pub mod presets;
pub mod running;
pub mod session;

pub use paths::{cache_path, device_path, presets_path, running_path, sessions_dir};
pub use presets::{Preset, read_presets, remove_preset, upsert_preset, write_presets};
#[cfg(feature = "device")]
pub use running::device_id;
pub use running::{Resume, clear_running, read_running, resume, write_running};
pub use session::{End, RecordError, Session, VERSION};

use chrono::{DateTime, FixedOffset};

/// Parse a wall-clock timestamp with its offset. Panics on a bad literal, which
/// is what a fixture wants.
pub fn wall(text: &str) -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339(text).expect("a valid RFC 3339 timestamp")
}

pub mod log;

pub use log::{LoadedLog, append_session, device_file_name, read_log};

pub mod aggregate;

pub use aggregate::{
    ProjectTotal, WeekGrid, WeekRow, local_day, minutes_of, project_name, totals_for_day,
    totals_for_week, week_start_of,
};

#[cfg(feature = "cache")]
pub mod cache;
pub mod clock;

#[cfg(feature = "cache")]
pub use cache::{CacheError, load_all, open_cache, open_memory_cache, rebuild, refresh};
pub use clock::{Now, Running, SystemNow, remaining_seconds};

#[cfg(any(test, feature = "testing"))]
pub mod testdir;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
