//! SQLite database (`Database`): opening (WAL, foreign keys), migrations, and the repository
//! implementations of core traits (one module per repository). Shared across threads via `Arc`.
//! Must not hold business rules: label merging, save priority... stay in core.

mod artwork;
mod convert;
mod filters;
mod games;
mod history;
mod migrate;
mod nas_sync;
mod saves;
mod settings;
mod versions;

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rusqlite::Connection;

use crate::error::{StorageError, StorageResult};

pub use migrate::{SCHEMA_VERSION, backup_path, schema_version};

/// How long a write waits for another connection's lock before failing.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// The lico database. Calls are serialized on one connection (lico's DB work is tiny).
#[derive(Debug)]
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    /// Opens (or creates) the database file and migrates it to the current schema.
    pub fn open(path: &Path) -> StorageResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| StorageError::io("cannot create directory", dir, e))?;
        }
        let mut conn = Connection::open(path)?;
        configure(&conn)?;
        let _: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        migrate::migrate(&mut conn, Some(path))?;
        Ok(Self::from_conn(conn))
    }

    /// In-memory database with the current schema (tests, other crates' tests).
    pub fn open_in_memory() -> StorageResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        configure(&conn)?;
        migrate::migrate(&mut conn, None)?;
        Ok(Self::from_conn(conn))
    }

    fn from_conn(conn: Connection) -> Self {
        Self {
            conn: Mutex::new(conn),
        }
    }

    /// Locks the connection. A panic in another thread leaves SQLite consistent (open
    /// transactions roll back on drop), so a poisoned lock is safe to reuse.
    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Current schema version.
    pub fn schema_version(&self) -> StorageResult<u32> {
        schema_version(&self.conn())
    }
}

fn configure(conn: &Connection) -> StorageResult<()> {
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}
