// The record of one finished focus session: its line format and its type.

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The only format version this build reads and writes.
pub const VERSION: u8 = 1;

/// One finished session. A session that is cancelled or still running has no
/// record; only what actually happened is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Serialised as `v`, so the line stays short.
    #[serde(rename = "v")]
    pub version: u8,
    pub id: String,
    pub device: String,
    pub title: String,
    pub project: String,
    pub started_at: DateTime<FixedOffset>,
    pub seconds: u32,
    pub target_seconds: u32,
    pub end: End,
}

/// How a session ended. `completed` reached zero; `stopped` was ended by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    Completed,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordError {
    BadJson(String),
    WrongVersion(u8),
    BadTimestamp(String),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecordError::BadJson(e) => write!(f, "session line is not valid JSON: {e}"),
            RecordError::WrongVersion(v) => {
                write!(f, "session line is version {v}, this build reads {VERSION}")
            }
            RecordError::BadTimestamp(e) => write!(f, "started_at is not a timestamp: {e}"),
        }
    }
}

impl std::error::Error for RecordError {}

impl Session {
    /// The line that goes into `sessions-<device>.jsonl`, without its newline.
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).expect("a Session always serialises")
    }

    /// Read one line. The caller decides what to do with a failure: the log
    /// reader skips the line and counts it.
    pub fn from_line(line: &str) -> Result<Session, RecordError> {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(|e| RecordError::BadJson(e.to_string()))?;

        let version = value.get("v").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
        if version != VERSION {
            return Err(RecordError::WrongVersion(version));
        }

        // Validate the timestamp here, so a bad one says so instead of hiding
        // inside a generic deserialisation error.
        let raw = value
            .get("started_at")
            .and_then(|v| v.as_str())
            .ok_or_else(|| RecordError::BadTimestamp("missing".to_string()))?;
        DateTime::parse_from_rfc3339(raw).map_err(|e| RecordError::BadTimestamp(e.to_string()))?;

        serde_json::from_value(value).map_err(|e| RecordError::BadJson(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wall;

    const LINE: &str = r#"{"v":1,"id":"0199a2c4-5d31-7c8e-9a11-2f9b7c0d4e10","device":"7f3a2b1c","title":"triage sakuin issue","project":"sakuin","started_at":"2026-12-13T09:41:07+07:00","seconds":1500,"target_seconds":1500,"end":"completed"}"#;

    #[test]
    fn round_trips_one_session_line() {
        let s = Session::from_line(LINE).unwrap();
        assert_eq!(s.seconds, 1500);
        assert_eq!(s.target_seconds, 1500);
        assert_eq!(s.end, End::Completed);
        assert_eq!(s.project, "sakuin");
        assert_eq!(s.to_line(), LINE);
    }

    #[test]
    fn keeps_hostile_text_byte_for_byte() {
        let title = "  🔥 focus \u{202E}abc ";
        let project = "Sakuin";
        let s = Session::from_line(&sample_line(title, project)).unwrap();
        assert_eq!(s.title, title);
        assert_eq!(s.project, project);
        assert_eq!(s.to_line(), sample_line(title, project));
    }

    #[test]
    fn rejects_a_version_it_does_not_know() {
        let line = LINE.replace("\"v\":1", "\"v\":2");
        assert_eq!(Session::from_line(&line), Err(RecordError::WrongVersion(2)));
    }

    #[test]
    fn rejects_a_line_that_is_not_json() {
        assert!(matches!(
            Session::from_line("{\"v\":1,\"id\":\"0199a2c4-5d31"),
            Err(RecordError::BadJson(_))
        ));
    }

    #[test]
    fn names_a_bad_timestamp_as_such() {
        let line = LINE.replace("2026-12-13T09:41:07+07:00", "yesterday");
        assert!(matches!(
            Session::from_line(&line),
            Err(RecordError::BadTimestamp(_))
        ));
    }

    fn sample_line(title: &str, project: &str) -> String {
        Session {
            version: VERSION,
            id: "0199a2c4-5d31-7c8e-9a11-2f9b7c0d4e10".to_string(),
            device: "7f3a2b1c".to_string(),
            title: title.to_string(),
            project: project.to_string(),
            started_at: wall("2026-12-13T09:41:07+07:00"),
            seconds: 1500,
            target_seconds: 1500,
            end: End::Completed,
        }
        .to_line()
    }
}
