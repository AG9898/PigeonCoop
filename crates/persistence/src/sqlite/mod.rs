// SQLite connection setup and migrations.

use rusqlite::{Connection, TransactionBehavior};
use std::path::Path;
use std::time::Duration;
use thiserror::Error;

/// Versioned, embedded migrations. Each tuple is (version, sql).
/// Migrations run in version order and are idempotent — the `migrations` table
/// tracks which versions have already been applied.
static MIGRATIONS: &[(u32, &str)] = &[
    (1, include_str!("../../migrations/001_initial_schema.sql")),
    (2, include_str!("../../migrations/002_assistant_reports.sql")),
    (3, include_str!("../../migrations/003_retention_prunes.sql")),
];

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("Migration error: {0}")]
    Migration(String),
}

/// How long a writer waits for another process's write lock before failing
/// with `SQLITE_BUSY` (DEC-017 multi-process write coordination).
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Switch to WAL journaling. SQLite can report `SQLITE_BUSY` for the journal
/// mode change without consulting the busy handler while another process is
/// opening the same fresh database, so retry within `BUSY_TIMEOUT`.
fn enable_wal(conn: &Connection) -> Result<(), DbError> {
    let deadline = std::time::Instant::now() + BUSY_TIMEOUT;
    loop {
        match conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0)) {
            Ok(_) => return Ok(()),
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Connection wrapper used by all repository modules.
pub struct Db {
    conn: Connection,
}

impl Db {
    /// Open (or create) a database file at `path` and run pending migrations.
    ///
    /// Every process (CLI, MCP, hook, viewer, desktop) opens the project database
    /// directly (DEC-017): the connection uses WAL journaling and a busy timeout
    /// so concurrent writers queue on SQLite's write lock instead of failing.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, DbError> {
        let conn = Connection::open(path)?;
        // Busy timeout first so switching to WAL also waits for other writers.
        conn.busy_timeout(BUSY_TIMEOUT)?;
        enable_wal(&conn)?;
        conn.execute_batch("PRAGMA synchronous = NORMAL;")?;
        let mut db = Db { conn };
        db.run_migrations()?;
        Ok(db)
    }

    /// Open an in-memory database and run all migrations.
    /// Use this in unit tests — never hit a real file.
    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        let mut db = Db { conn };
        db.run_migrations()?;
        Ok(db)
    }

    /// Expose the raw connection for repository modules within this crate.
    #[allow(dead_code)]
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Run all pending versioned migrations in order.
    /// Already-applied versions are skipped (idempotent). Runs inside one
    /// IMMEDIATE transaction so processes opening a fresh database at the same
    /// time apply each migration exactly once.
    fn run_migrations(&mut self) -> Result<(), DbError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Bootstrap the migrations tracking table if it doesn't exist yet.
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS migrations (
                version     INTEGER PRIMARY KEY,
                applied_at  TEXT NOT NULL
            );",
        )?;

        for (version, sql) in MIGRATIONS {
            let already_applied: bool = tx.query_row(
                "SELECT COUNT(*) FROM migrations WHERE version = ?1",
                [version],
                |row| row.get::<_, u32>(0),
            )? > 0;

            if already_applied {
                continue;
            }

            tx.execute_batch(sql).map_err(|e| {
                DbError::Migration(format!("migration v{version} failed: {e}"))
            })?;

            tx.execute(
                "INSERT INTO migrations (version, applied_at) VALUES (?1, ?2)",
                rusqlite::params![version, chrono::Utc::now().to_rfc3339()],
            )?;
        }

        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(db: &Db) -> Vec<String> {
        let mut stmt = db
            .conn()
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    #[test]
    fn open_in_memory_creates_all_tables() {
        let db = Db::open_in_memory().expect("in-memory db");
        let t = tables(&db);
        for name in &[
            "artifacts",
            "control_requests",
            "events",
            "migrations",
            "pruned_runs",
            "reports",
            "retention_prunes",
            "runs",
            "settings",
            "workflow_versions",
            "workflows",
        ] {
            assert!(t.contains(&name.to_string()), "missing table: {name}");
        }
    }

    #[test]
    fn migrations_are_idempotent() {
        let mut db = Db::open_in_memory().expect("in-memory db");
        // Running migrations a second time must not fail.
        db.run_migrations().expect("re-running migrations");

        let count: u32 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM migrations", [], |r| r.get(0))
            .unwrap();
        // Each migration version recorded exactly once.
        assert_eq!(count as usize, MIGRATIONS.len());
    }

    #[test]
    fn open_file_db_creates_file() {
        let path = std::env::temp_dir().join("pigeoncoupe_test_persist_001.sqlite");
        let _ = std::fs::remove_file(&path); // clean slate
        let db = Db::open(&path).expect("file db");
        let t = tables(&db);
        assert!(t.contains(&"workflows".to_string()));
        let mode: String = db
            .conn()
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal", "file databases use WAL for multi-process writers");
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    /// A database created before migration 002 keeps its legacy events readable
    /// and unchanged after upgrading; no provenance is backfilled.
    #[test]
    fn upgrade_from_v1_preserves_legacy_events() {
        use crate::repositories::EventRepository;

        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0].1).unwrap();
        conn.execute(
            "INSERT INTO migrations (version, applied_at) VALUES (1, '2026-03-07T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute_batch(
            "INSERT INTO workflows VALUES ('00000000-0000-4000-8000-000000000001', 'legacy', 't', 't');
             INSERT INTO runs (run_id, workflow_id, workflow_version, status, workspace_root, created_at)
               VALUES ('00000000-0000-4000-8000-000000000002', '00000000-0000-4000-8000-000000000001', 1, 'succeeded', '/w', 't');
             INSERT INTO events VALUES ('00000000-0000-4000-8000-000000000003',
               '00000000-0000-4000-8000-000000000002', '00000000-0000-4000-8000-000000000001',
               NULL, 'run.created', '2026-03-07T00:00:00+00:00', '{}', NULL, NULL, 1);",
        )
        .unwrap();

        let mut db = Db { conn };
        db.run_migrations().expect("upgrade to latest");
        assert!(tables(&db).contains(&"reports".to_string()));

        let events = EventRepository::new(&db)
            .list_events_for_run("00000000-0000-4000-8000-000000000002".parse().unwrap(), 0, u32::MAX)
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "run.created");

        let cols: Vec<String> = db
            .conn()
            .prepare("SELECT name FROM pragma_table_info('events')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert!(!cols.contains(&"source_tier".to_string()), "legacy events gain no tier");
    }

    fn insert_report(db: &Db, id: &str, seq: i64, tier: &str, mode: &str) -> rusqlite::Result<usize> {
        db.conn().execute(
            "INSERT INTO reports (report_id, run_id, sequence, schema_version, source_tier, mode, \
             body_kind, owner_session_id, envelope_json, received_at) \
             VALUES (?1, 'run-1', ?2, 1, ?3, ?4, 'activity', 'sess', '{}', 't')",
            rusqlite::params![id, seq, tier, mode],
        )
    }

    #[test]
    fn reports_table_enforces_identity_tier_and_order() {
        let db = Db::open_in_memory().unwrap();
        insert_report(&db, "r1", 1, "hook", "real").unwrap();
        // Same report identity cannot be appended twice.
        assert!(insert_report(&db, "r1", 2, "hook", "real").is_err());
        // Per-run sequence is unique.
        assert!(insert_report(&db, "r2", 1, "hook", "real").is_err());
        // Exactly one known tier.
        assert!(insert_report(&db, "r3", 3, "guess", "real").is_err());
        // Replay is a view, never a stored mode.
        assert!(insert_report(&db, "r4", 4, "hook", "replay").is_err());
        // Simulation records are assertions only.
        assert!(insert_report(&db, "r5", 5, "artifact", "simulation").is_err());
        insert_report(&db, "r6", 6, "assistant_report", "simulation").unwrap();
    }
}
