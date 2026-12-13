// The SQLite cache. It is rebuilt from the log files and can be deleted at any
// time; nothing here is the truth.

use crate::aggregate::local_day;
use crate::log::{LoadedLog, read_log};
use crate::session::{End, RecordError, Session, VERSION};
use chrono::DateTime;
use rusqlite::{Connection, params};
use std::fmt;
use std::io;
use std::path::Path;

#[derive(Debug)]
pub enum CacheError {
    Database(rusqlite::Error),
    Io(io::Error),
    Record(RecordError),
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CacheError::Database(e) => write!(f, "cache database: {e}"),
            CacheError::Io(e) => write!(f, "cache file: {e}"),
            CacheError::Record(e) => write!(f, "cache row: {e}"),
        }
    }
}

impl std::error::Error for CacheError {}

impl From<rusqlite::Error> for CacheError {
    fn from(e: rusqlite::Error) -> Self {
        CacheError::Database(e)
    }
}

impl From<io::Error> for CacheError {
    fn from(e: io::Error) -> Self {
        CacheError::Io(e)
    }
}

impl From<RecordError> for CacheError {
    fn from(e: RecordError) -> Self {
        CacheError::Record(e)
    }
}

const SCHEMA_VERSION: i64 = 1;

/// Open the cache, creating its table when the file is new or older than this
/// build. The file itself is disposable, so a version bump may rebuild it.
pub fn open_cache(path: &Path) -> Result<Connection, CacheError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    migrate(&conn)?;
    Ok(conn)
}

/// An in-memory cache, for tests and for a launch that could not open the file.
pub fn open_memory_cache() -> Result<Connection, CacheError> {
    let conn = Connection::open_in_memory()?;
    migrate(&conn)?;
    Ok(conn)
}

fn migrate(conn: &Connection) -> Result<(), CacheError> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }

    conn.execute_batch(
        "DROP TABLE IF EXISTS sessions;
         CREATE TABLE sessions (
           id TEXT PRIMARY KEY,
           device TEXT NOT NULL,
           title TEXT NOT NULL,
           project TEXT NOT NULL,
           started_at TEXT NOT NULL,
           local_day TEXT NOT NULL,
           seconds INTEGER NOT NULL,
           target_seconds INTEGER NOT NULL,
           ends TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS sessions_by_day ON sessions(local_day);",
    )?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

/// Insert every session the log holds. Rows already present are left alone, so
/// running this twice changes nothing. Returns how many rows were added.
pub fn rebuild(conn: &mut Connection, log: &LoadedLog) -> Result<usize, CacheError> {
    let tx = conn.transaction()?;
    let mut added = 0;
    {
        let mut insert = tx.prepare(
            "INSERT OR IGNORE INTO sessions
               (id, device, title, project, started_at, local_day, seconds, target_seconds, ends)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for session in &log.sessions {
            added += insert.execute(params![
                session.id,
                session.device,
                session.title,
                session.project,
                session.started_at.to_rfc3339(),
                local_day(session).to_string(),
                session.seconds,
                session.target_seconds,
                match session.end {
                    End::Completed => "completed",
                    End::Stopped => "stopped",
                },
            ])?;
        }
    }
    tx.commit()?;
    Ok(added)
}

/// Read every cached session back, oldest first.
pub fn load_all(conn: &Connection) -> Result<Vec<Session>, CacheError> {
    let mut statement = conn.prepare(
        "SELECT id, device, title, project, started_at, seconds, target_seconds, ends
         FROM sessions ORDER BY started_at",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, u32>(5)?,
            row.get::<_, u32>(6)?,
            row.get::<_, String>(7)?,
        ))
    })?;

    let mut sessions = Vec::new();
    for row in rows {
        let (id, device, title, project, started_at, seconds, target_seconds, ends) = row?;
        let started_at = DateTime::parse_from_rfc3339(&started_at)
            .map_err(|e| CacheError::Record(RecordError::BadTimestamp(e.to_string())))?;
        sessions.push(Session {
            version: VERSION,
            id,
            device,
            title,
            project,
            started_at,
            seconds,
            target_seconds,
            end: if ends == "stopped" {
                End::Stopped
            } else {
                End::Completed
            },
        });
    }
    Ok(sessions)
}

/// Read the logs and bring the cache up to date in one pass.
pub fn refresh(conn: &mut Connection, sessions_dir: &Path) -> Result<LoadedLog, CacheError> {
    let log = read_log(sessions_dir)?;
    rebuild(conn, &log)?;
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::append_session;
    use crate::testdir::TempDir;
    use crate::wall;

    fn session(id: &str, started_at: &str, seconds: u32) -> Session {
        Session {
            version: VERSION,
            id: id.to_string(),
            device: "7f3a2b1c".to_string(),
            title: "read".to_string(),
            project: "sakuin".to_string(),
            started_at: wall(started_at),
            seconds,
            target_seconds: 1500,
            end: End::Completed,
        }
    }

    fn log_of(sessions: Vec<Session>) -> LoadedLog {
        LoadedLog {
            sessions,
            skipped_lines: 0,
        }
    }

    #[test]
    fn rebuild_is_idempotent() {
        let mut conn = open_memory_cache().unwrap();
        let log = log_of(vec![
            session("a", "2026-12-13T09:00:00+07:00", 900),
            session("b", "2026-12-13T10:00:00+07:00", 600),
            session("c", "2026-12-13T11:00:00+07:00", 300),
        ]);

        assert_eq!(rebuild(&mut conn, &log).unwrap(), 3);
        assert_eq!(rebuild(&mut conn, &log).unwrap(), 0);
        assert_eq!(load_all(&conn).unwrap().len(), 3);
    }

    #[test]
    fn local_day_uses_the_stored_offset_not_the_machine_zone() {
        let mut conn = open_memory_cache().unwrap();
        let late = session("a", "2026-12-13T23:50:00+07:00", 1500);
        rebuild(&mut conn, &log_of(vec![late])).unwrap();

        let day: String = conn
            .query_row("SELECT local_day FROM sessions WHERE id = 'a'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(day, "2026-12-13");
    }

    #[test]
    fn a_duplicate_id_updates_nothing() {
        let mut conn = open_memory_cache().unwrap();
        rebuild(
            &mut conn,
            &log_of(vec![session("a", "2026-12-13T09:00:00+07:00", 900)]),
        )
        .unwrap();
        rebuild(
            &mut conn,
            &log_of(vec![session("a", "2026-12-13T09:00:00+07:00", 60)]),
        )
        .unwrap();

        let rows = load_all(&conn).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].seconds, 900);
    }

    #[test]
    fn a_session_round_trips_through_the_cache() {
        let mut conn = open_memory_cache().unwrap();
        let original = Session {
            end: End::Stopped,
            project: "  Sakuin ".to_string(),
            title: "🔥 read".to_string(),
            ..session("a", "2026-12-13T09:00:00+07:00", 742)
        };
        rebuild(&mut conn, &log_of(vec![original.clone()])).unwrap();

        let rows = load_all(&conn).unwrap();
        assert_eq!(rows, vec![original]);
    }

    #[test]
    fn refresh_pulls_new_lines_into_the_cache() {
        let dir = TempDir::new();
        let mut conn = open_memory_cache().unwrap();
        let sessions_dir = dir.path().join("sessions");

        append_session(
            &sessions_dir,
            "aaaa",
            &session("a", "2026-12-13T09:00:00+07:00", 900),
        )
        .unwrap();
        refresh(&mut conn, &sessions_dir).unwrap();

        append_session(
            &sessions_dir,
            "bbbb",
            &session("b", "2026-12-13T10:00:00+07:00", 600),
        )
        .unwrap();
        let log = refresh(&mut conn, &sessions_dir).unwrap();

        assert_eq!(log.sessions.len(), 2);
        assert_eq!(load_all(&conn).unwrap().len(), 2);
    }
}
