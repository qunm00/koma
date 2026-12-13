// Day totals and the Monday-to-Sunday grid.

use crate::session::Session;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One project's total for a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTotal {
    pub project: String,
    pub seconds: u32,
}

/// One project's row in the week grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeekRow {
    pub project: String,
    /// Minutes per day, Monday first.
    pub minutes: [u32; 7],
    pub total_minutes: u32,
}

/// One Monday-to-Sunday week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeekGrid {
    pub week_start: NaiveDate,
    pub rows: Vec<WeekRow>,
}

/// The project a session belongs to. An empty project is shown under `untitled`
/// so the grid never has a nameless row.
pub fn project_name(session: &Session) -> String {
    if session.project.is_empty() {
        "untitled".to_string()
    } else {
        session.project.clone()
    }
}

/// The local date a session belongs to, taken from its own offset. The machine's
/// timezone never enters, so a synced session keeps the day it happened on.
pub fn local_day(session: &Session) -> NaiveDate {
    session.started_at.date_naive()
}

/// Project totals for one day, largest first, ties broken by name so the order
/// never depends on hash iteration.
pub fn totals_for_day(sessions: &[Session], day: NaiveDate) -> Vec<ProjectTotal> {
    let mut by_project: BTreeMap<String, u32> = BTreeMap::new();
    for session in sessions.iter().filter(|s| local_day(s) == day) {
        *by_project.entry(project_name(session)).or_default() += session.seconds;
    }

    let mut totals: Vec<ProjectTotal> = by_project
        .into_iter()
        .map(|(project, seconds)| ProjectTotal { project, seconds })
        .collect();
    totals.sort_by(|a, b| b.seconds.cmp(&a.seconds).then(a.project.cmp(&b.project)));
    totals
}

/// The Monday of the week that holds `day`.
pub fn week_start_of(day: NaiveDate) -> NaiveDate {
    day - chrono::Duration::days(i64::from(day.weekday().num_days_from_monday()))
}

/// Minutes for a duration, rounded to the nearest minute. Seconds are exact in
/// the day list; the grid trades precision for a number you can read.
pub fn minutes_of(seconds: u32) -> u32 {
    (seconds + 30) / 60
}

/// The grid for one week, busiest project first.
pub fn totals_for_week(sessions: &[Session], week_start: NaiveDate) -> WeekGrid {
    let week_start = week_start_of(week_start);
    let mut rows: BTreeMap<String, [u32; 7]> = BTreeMap::new();

    for session in sessions {
        let offset = (local_day(session) - week_start).num_days();
        if !(0..7).contains(&offset) {
            continue;
        }
        let row = rows.entry(project_name(session)).or_insert([0; 7]);
        row[offset as usize] += minutes_of(session.seconds);
    }

    let mut grid: Vec<WeekRow> = rows
        .into_iter()
        .map(|(project, minutes)| WeekRow {
            project,
            minutes,
            total_minutes: minutes.iter().sum(),
        })
        .collect();
    grid.sort_by(|a, b| {
        b.total_minutes
            .cmp(&a.total_minutes)
            .then(a.project.cmp(&b.project))
    });

    WeekGrid {
        week_start,
        rows: grid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{End, Session, wall};

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn session(project: &str, started_at: &str, seconds: u32) -> Session {
        Session {
            version: crate::VERSION,
            id: format!("id-{started_at}-{project}"),
            device: "7f3a2b1c".to_string(),
            title: "t".to_string(),
            project: project.to_string(),
            started_at: wall(started_at),
            seconds,
            target_seconds: 1500,
            end: End::Completed,
        }
    }

    fn weekday_sessions() -> Vec<Session> {
        vec![
            session("sakuin", "2026-12-13T09:00:00+07:00", 900),
            session("sakuin", "2026-12-13T11:00:00+07:00", 900),
            session("desuku", "2026-12-13T14:00:00+07:00", 1800),
            session("dexcali", "2026-12-13T16:00:00+07:00", 300),
            // Another week entirely.
            session("sakuin", "2026-12-01T09:00:00+07:00", 60_000),
        ]
    }

    #[test]
    fn groups_a_day_by_project_and_sorts_by_seconds_desc() {
        let totals = totals_for_day(&weekday_sessions(), date(2026, 12, 13));
        assert_eq!(
            totals,
            vec![
                ProjectTotal {
                    project: "desuku".into(),
                    seconds: 1800
                },
                ProjectTotal {
                    project: "sakuin".into(),
                    seconds: 1800
                },
                ProjectTotal {
                    project: "dexcali".into(),
                    seconds: 300
                },
            ]
        );
    }

    #[test]
    fn a_sunday_belongs_to_the_week_that_started_on_monday() {
        assert_eq!(week_start_of(date(2026, 12, 13)), date(2026, 12, 7));
        assert_eq!(week_start_of(date(2026, 12, 7)), date(2026, 12, 7));
    }

    #[test]
    fn a_session_adds_to_the_day_it_started_even_past_midnight() {
        let late = session("sakuin", "2026-12-13T23:50:00+07:00", 1500);
        assert_eq!(local_day(&late), date(2026, 12, 13));
        assert_eq!(totals_for_day(&[late], date(2026, 12, 14)), vec![]);
    }

    #[test]
    fn an_empty_project_groups_under_untitled_and_case_is_significant() {
        let sessions = vec![
            session("", "2026-12-13T09:00:00+07:00", 600),
            session("Sakuin", "2026-12-13T10:00:00+07:00", 300),
            session("sakuin", "2026-12-13T11:00:00+07:00", 1200),
        ];
        let totals = totals_for_day(&sessions, date(2026, 12, 13));
        let names: Vec<&str> = totals.iter().map(|t| t.project.as_str()).collect();
        assert_eq!(names, vec!["sakuin", "untitled", "Sakuin"]);
    }

    #[test]
    fn an_absurd_session_does_not_panic() {
        let sessions = vec![
            session("zero", "2026-12-13T09:00:00+07:00", 0),
            session("long", "2026-12-13T10:00:00+07:00", 90_000),
            session("future", "2027-06-01T10:00:00+07:00", 1500),
        ];
        let totals = totals_for_day(&sessions, date(2026, 12, 13));
        assert_eq!(totals.len(), 2);
        assert_eq!(totals[0].project, "long");

        let grid = totals_for_week(&sessions, date(2026, 12, 7));
        assert_eq!(grid.rows.len(), 2);
        assert_eq!(grid.rows[0].total_minutes, 1500);
    }

    #[test]
    fn the_week_grid_puts_each_day_in_its_column() {
        let grid = totals_for_week(&weekday_sessions(), date(2026, 12, 13));
        assert_eq!(grid.week_start, date(2026, 12, 7));

        let sakuin = grid.rows.iter().find(|r| r.project == "sakuin").unwrap();
        assert_eq!(sakuin.minutes, [0, 0, 0, 0, 0, 0, 30]);
        assert_eq!(sakuin.total_minutes, 30);

        let desuku = grid.rows.iter().find(|r| r.project == "desuku").unwrap();
        assert_eq!(desuku.minutes[6], 30);
    }

    #[test]
    fn an_empty_week_has_no_rows() {
        assert!(totals_for_week(&[], date(2026, 12, 7)).rows.is_empty());
    }

    #[test]
    fn a_week_asks_for_sunday_and_gets_monday() {
        let grid = totals_for_week(&weekday_sessions(), date(2026, 12, 13));
        assert_eq!(grid.week_start, date(2026, 12, 7));
    }

    #[test]
    fn minutes_round_to_the_nearest_minute() {
        assert_eq!(minutes_of(0), 0);
        assert_eq!(minutes_of(29), 0);
        assert_eq!(minutes_of(30), 1);
        assert_eq!(minutes_of(1500), 25);
        assert_eq!(minutes_of(90_000), 1500);
    }
}
