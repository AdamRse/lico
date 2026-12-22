//! Schema migrations: numbered SQL files applied in order, version kept in `PRAGMA user_version`.
//! Before upgrading an existing database, a copy is written next to it (`lico.db.v<old>.bak`).
//! Must not contain repository code. To change the schema: add `NNNN_name.sql` + list it below.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::error::{StorageError, StorageResult};

/// Migrations in order; index + 1 = schema version reached after applying it.
const MIGRATIONS: &[&str] = &[
    include_str!("migrations/0001_initial.sql"),
    include_str!("migrations/0002_smart_filters.sql"),
    include_str!("migrations/0003_manifest_saves.sql"),
    include_str!("migrations/0004_save_versions.sql"),
    include_str!("migrations/0005_nas_sync.sql"),
];

/// Schema version of this build.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

/// Current schema version of the database.
pub fn schema_version(conn: &Connection) -> StorageResult<u32> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Brings the schema up to date. `db_file` (None for in-memory) is backed up first when an
/// existing database is upgraded. Returns the version found before migrating.
pub fn migrate(conn: &mut Connection, db_file: Option<&Path>) -> StorageResult<u32> {
    migrate_with(conn, db_file, MIGRATIONS)
}

fn migrate_with(
    conn: &mut Connection,
    db_file: Option<&Path>,
    migrations: &[&str],
) -> StorageResult<u32> {
    let found = schema_version(conn)?;
    let latest = migrations.len() as u32;
    if found > latest {
        return Err(StorageError::NewerSchema {
            found,
            supported: latest,
        });
    }
    if found == latest {
        return Ok(found);
    }
    if let (Some(file), true) = (db_file, found > 0) {
        backup(conn, &backup_path(file, found))?;
    }
    for (index, sql) in migrations.iter().enumerate().skip(found as usize) {
        let version = index as u32 + 1;
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
        tracing::info!(version, "database migrated");
    }
    Ok(found)
}

/// Backup file name for a database at schema `version`.
pub fn backup_path(db_file: &Path, version: u32) -> PathBuf {
    let mut name = db_file.as_os_str().to_owned();
    name.push(format!(".v{version}.bak"));
    PathBuf::from(name)
}

/// Writes a consistent copy of the database (one file, WAL content included).
fn backup(conn: &Connection, target: &Path) -> StorageResult<()> {
    if target.exists() {
        std::fs::remove_file(target)
            .map_err(|e| StorageError::io("cannot replace backup", target, e))?;
    }
    conn.execute("VACUUM INTO ?1", [target.to_string_lossy()])?;
    tracing::info!(backup = %target.display(), "database backed up before migration");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_database_reaches_latest_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(migrate(&mut conn, None).unwrap(), 0);
        assert_eq!(schema_version(&conn).unwrap(), SCHEMA_VERSION);
        // Running again is a no-op.
        assert_eq!(migrate(&mut conn, None).unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn newer_schema_is_refused() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        assert!(matches!(
            migrate(&mut conn, None),
            Err(StorageError::NewerSchema { .. })
        ));
    }

    #[test]
    fn every_migration_is_valid_sql() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in MIGRATIONS {
            conn.execute_batch(sql).unwrap();
        }
    }

    #[test]
    fn upgrade_backs_up_then_applies_only_new_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("lico.db");
        let v1 = "CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);";
        let v2 = "INSERT INTO t VALUES (2);";
        let mut conn = Connection::open(&file).unwrap();
        assert_eq!(migrate_with(&mut conn, Some(&file), &[v1]).unwrap(), 0);
        assert!(!backup_path(&file, 0).exists(), "fresh database: no backup");

        assert_eq!(migrate_with(&mut conn, Some(&file), &[v1, v2]).unwrap(), 1);
        let count = |c: &Connection| -> i64 {
            c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count(&conn), 2);
        assert_eq!(schema_version(&conn).unwrap(), 2);

        let backup = Connection::open(backup_path(&file, 1)).unwrap();
        assert_eq!(count(&backup), 1);
        assert_eq!(schema_version(&backup).unwrap(), 1);
    }

    #[test]
    fn failed_migration_keeps_previous_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        let v1 = "CREATE TABLE t (x INTEGER);";
        migrate_with(&mut conn, None, &[v1]).unwrap();
        assert!(migrate_with(&mut conn, None, &[v1, "INSERT INTO t VALUES (1); BROKEN;"]).is_err());
        assert_eq!(schema_version(&conn).unwrap(), 1);
        let rows: i64 = conn
            .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0, "partial migration rolled back");
    }

    #[test]
    fn backup_name() {
        assert_eq!(
            backup_path(Path::new("/d/lico.db"), 3),
            PathBuf::from("/d/lico.db.v3.bak")
        );
    }
}
