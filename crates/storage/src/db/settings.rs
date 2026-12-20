//! Storage-only tables without a core trait: key/value settings (UI state such as the last sort)
//! and per-source scan times. Hand-editable settings belong in `config.toml`, not here.

use std::time::SystemTime;

use lico_core::model::SourceId;
use rusqlite::{OptionalExtension, params};

use super::Database;
use super::convert::{from_millis, to_millis};
use crate::error::StorageResult;

impl Database {
    /// Value of an internal setting.
    pub fn setting(&self, key: &str) -> StorageResult<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Sets an internal setting.
    pub fn set_setting(&self, key: &str, value: &str) -> StorageResult<()> {
        self.conn().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// Records the end of a successful scan of `source`.
    pub fn record_scan(&self, source: &SourceId, at: SystemTime) -> StorageResult<()> {
        self.conn().execute(
            "INSERT INTO sources (id, last_scan_at) VALUES (?1, ?2)
             ON CONFLICT (id) DO UPDATE SET last_scan_at = excluded.last_scan_at",
            params![source.as_str(), to_millis(at)],
        )?;
        Ok(())
    }

    /// End of the last successful scan of `source`.
    pub fn last_scan(&self, source: &SourceId) -> StorageResult<Option<SystemTime>> {
        let ms: Option<Option<i64>> = self
            .conn()
            .query_row(
                "SELECT last_scan_at FROM sources WHERE id = ?1",
                [source.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(ms.flatten().map(from_millis))
    }

    /// Deletes labels no game uses anymore (call after a full rescan). Returns how many.
    pub fn prune_labels(&self) -> StorageResult<usize> {
        Ok(self.conn().execute(
            "DELETE FROM labels WHERE id NOT IN (SELECT label_id FROM game_labels)",
            [],
        )?)
    }
}
