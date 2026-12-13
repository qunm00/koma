// Label formatting for both windows. Every function here is pure, so the
// presentation rules are tested natively instead of by eye in a webview.

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Weekday};
use koma_core::{End, Preset, Session};

/// The durations offered as chips, in minutes.
pub fn duration_chips() -> [u32; 3] {
    [15, 25, 50]
}

/// A start needs a title and no session already running.
pub fn can_start(title: &str, running: bool) -> bool {
    !title.trim().is_empty() && !running
}

/// Projects you used recently, newest first, without duplicates.
pub fn recent_projects(sessions: &[Session], limit: usize) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for session in sessions.iter().rev() {
        let project = session.project.trim();
        if project.is_empty() || seen.iter().any(|p| p == project) {
            continue;
        }
        seen.push(project.to_string());
        if seen.len() == limit {
            break;
        }
    }
    seen
}

/// `Review PR  dexcali  25m`
pub fn preset_label(preset: &Preset) -> String {
    let project = if preset.project.trim().is_empty() {
        "untitled".to_string()
    } else {
        preset.project.clone()
    };
    format!("{}  {}  {}m", preset.title, project, preset.minutes)
}

/// `24:59`
pub fn mmss(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// `ends 10:06`, from the remaining seconds and the clock now.
pub fn end_clock_label(remaining_seconds: u32, now: DateTime<FixedOffset>) -> String {
    let ends = now + chrono::Duration::seconds(i64::from(remaining_seconds));
    format!("ends {}", ends.format("%H:%M"))
}

/// `09:41–10:06`
pub fn clock_range(session: &Session) -> String {
    let start = session.started_at;
    let end = start + chrono::Duration::seconds(i64::from(session.seconds));
    format!("{}–{}", start.format("%H:%M"), end.format("%H:%M"))
}

/// `1h 15m`, `12m`, `40s`
pub fn duration_label(seconds: u32) -> String {
    let minutes = seconds / 60;
    if minutes >= 60 {
        let hours = minutes / 60;
        let rest = minutes % 60;
        if rest == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {rest}m")
        }
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{seconds}s")
    }
}

/// `25m`, or `12m/25m` when the session was ended by hand.
pub fn session_duration_label(session: &Session) -> String {
    match session.end {
        End::Completed => duration_label(session.seconds),
        End::Stopped => format!(
            "{}/{}",
            duration_label(session.seconds),
            duration_label(session.target_seconds)
        ),
    }
}

/// The width of a project bar, as a percentage of the busiest project.
pub fn bar_percent(seconds: u32, busiest: u32) -> u8 {
    if busiest == 0 {
        return 0;
    }
    ((u64::from(seconds) * 100 / u64::from(busiest)).min(100)) as u8
}

/// `7–13 Dec 2026`, or `28 Dec 2026–3 Jan 2027` across a year.
pub fn week_label(week_start: NaiveDate) -> String {
    let week_end = week_start + chrono::Duration::days(6);
    if week_start.year() != week_end.year() {
        format!(
            "{}–{}",
            week_start.format("%-d %b %Y"),
            week_end.format("%-d %b %Y")
        )
    } else if week_start.month() != week_end.month() {
        format!(
            "{}–{}",
            week_start.format("%-d %b"),
            week_end.format("%-d %b %Y")
        )
    } else {
        format!(
            "{0}–{1} {2}",
            week_start.format("%-d"),
            week_end.format("%-d"),
            week_end.format("%b %Y")
        )
    }
}

/// The seven column headers, `Mon 7` and so on.
pub fn day_headers(week_start: NaiveDate) -> Vec<(String, String)> {
    (0..7)
        .map(|offset| {
            let day = week_start + chrono::Duration::days(offset);
            let name = match day.weekday() {
                Weekday::Mon => "Mon",
                Weekday::Tue => "Tue",
                Weekday::Wed => "Wed",
                Weekday::Thu => "Thu",
                Weekday::Fri => "Fri",
                Weekday::Sat => "Sat",
                Weekday::Sun => "Sun",
            };
            (name.to_string(), day.day().to_string())
        })
        .collect()
}

/// The Monday of the week a date falls in.
pub fn monday_of(day: NaiveDate) -> NaiveDate {
    koma_core::week_start_of(day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use koma_core::{VERSION, wall};

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn session(title: &str, project: &str, started_at: &str, seconds: u32) -> Session {
        Session {
            version: VERSION,
            id: format!("id-{started_at}-{title}"),
            device: "7f3a2b1c".to_string(),
            title: title.to_string(),
            project: project.to_string(),
            started_at: wall(started_at),
            seconds,
            target_seconds: 1500,
            end: End::Completed,
        }
    }

    fn preset(title: &str, project: &str, minutes: u32) -> Preset {
        Preset {
            id: "a".to_string(),
            title: title.to_string(),
            project: project.to_string(),
            minutes,
            updated_at: wall("2026-12-13T10:00:00+07:00"),
        }
    }

    #[test]
    fn can_start_needs_a_title_and_no_running_session() {
        assert!(can_start("read", false));
        assert!(!can_start("   ", false));
        assert!(!can_start("read", true));
    }

    #[test]
    fn recent_projects_are_unique_and_newest_first() {
        let sessions = vec![
            session("a", "desuku", "2026-12-13T09:00:00+07:00", 60),
            session("b", "sakuin", "2026-12-13T10:00:00+07:00", 60),
            session("c", "sakuin", "2026-12-13T11:00:00+07:00", 60),
        ];
        assert_eq!(recent_projects(&sessions, 4), vec!["sakuin", "desuku"]);
    }

    #[test]
    fn a_preset_row_reads_as_title_project_minutes() {
        assert_eq!(
            preset_label(&preset("Review PR", "dexcali", 25)),
            "Review PR  dexcali  25m"
        );
    }

    #[test]
    fn the_countdown_reads_as_minutes_and_seconds() {
        assert_eq!(mmss(1499), "24:59");
        assert_eq!(mmss(9), "0:09");
        assert_eq!(mmss(0), "0:00");
    }

    #[test]
    fn the_end_clock_reads_when_the_session_stops() {
        let now = wall("2026-12-13T09:41:07+07:00");
        assert_eq!(end_clock_label(1499, now), "ends 10:06");
    }

    #[test]
    fn a_session_reads_as_a_clock_range() {
        let s = session("read", "sakuin", "2026-12-13T09:41:07+07:00", 1500);
        assert_eq!(clock_range(&s), "09:41–10:06");
    }

    #[test]
    fn a_stopped_session_reads_as_a_share_of_its_target() {
        let mut s = session("read", "sakuin", "2026-12-13T09:41:07+07:00", 720);
        s.target_seconds = 1500;
        s.end = End::Stopped;
        assert_eq!(session_duration_label(&s), "12m/25m");
    }

    #[test]
    fn a_finished_session_reads_as_its_length() {
        let s = session("read", "sakuin", "2026-12-13T09:41:07+07:00", 1500);
        assert_eq!(session_duration_label(&s), "25m");
        assert_eq!(duration_label(4500), "1h 15m");
        assert_eq!(duration_label(3600), "1h");
        assert_eq!(duration_label(45), "45s");
    }

    #[test]
    fn a_bar_never_divides_by_zero_or_overflows() {
        assert_eq!(bar_percent(0, 0), 0);
        assert_eq!(bar_percent(1800, 1800), 100);
        assert_eq!(bar_percent(90_000, 900), 100);
        assert_eq!(bar_percent(900, 1800), 50);
    }

    #[test]
    fn the_week_label_names_its_range() {
        assert_eq!(week_label(date(2026, 12, 7)), "7–13 Dec 2026");
        assert_eq!(week_label(date(2026, 12, 28)), "28 Dec 2026–3 Jan 2027");
        assert_eq!(week_label(date(2026, 11, 30)), "30 Nov–6 Dec 2026");
    }

    #[test]
    fn the_day_headers_run_monday_to_sunday() {
        let headers = day_headers(date(2026, 12, 7));
        assert_eq!(headers.len(), 7);
        assert_eq!(headers[0], ("Mon".to_string(), "7".to_string()));
        assert_eq!(headers[6], ("Sun".to_string(), "13".to_string()));
    }

    #[test]
    fn a_mid_week_day_folds_back_to_monday() {
        assert_eq!(monday_of(date(2026, 12, 13)), date(2026, 12, 7));
    }
}
