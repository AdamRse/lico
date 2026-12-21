//! `SaveVersions` on SQLite: the list of save versions per game (archives live in files).

use std::path::PathBuf;

use lico_core::CoreResult;
use lico_core::model::{GameId, SaveVersion, VersionReason};
use lico_core::services::SaveVersions;
use rusqlite::params;

use super::Database;
use super::convert::{db_err, from_millis, to_millis};

impl SaveVersions for Database {
    fn add_version(&self, v: &SaveVersion) -> CoreResult<i64> {
        let locations: Vec<String> = v
            .locations
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let conn = self.conn();
        conn.execute(
            "INSERT INTO save_versions (game_id, created_at, reason, file, size, fingerprint, locations)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                v.game.as_str(),
                to_millis(v.created_at),
                v.reason.as_str(),
                v.file,
                i64::try_from(v.size).unwrap_or(i64::MAX),
                v.fingerprint,
                locations.join("\n"),
            ],
        )
        .map_err(db_err("cannot save the save version"))?;
        Ok(conn.last_insert_rowid())
    }

    fn versions(&self, game: &GameId) -> CoreResult<Vec<SaveVersion>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<Vec<SaveVersion>> {
            let mut stmt = conn.prepare(
                "SELECT id, created_at, reason, file, size, fingerprint, locations
                 FROM save_versions WHERE game_id = ?1 ORDER BY created_at DESC, id DESC",
            )?;
            let rows = stmt.query_map(params![game.as_str()], |r| {
                let locations: String = r.get(6)?;
                Ok(SaveVersion {
                    id: r.get(0)?,
                    game: game.clone(),
                    created_at: from_millis(r.get(1)?),
                    reason: VersionReason::parse(&r.get::<_, String>(2)?),
                    file: r.get(3)?,
                    size: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(0),
                    fingerprint: r.get(5)?,
                    locations: locations
                        .lines()
                        .filter(|l| !l.is_empty())
                        .map(PathBuf::from)
                        .collect(),
                })
            })?;
            rows.collect()
        };
        read().map_err(db_err("cannot read save versions"))
    }

    fn delete_version(&self, id: i64) -> CoreResult<()> {
        self.conn()
            .execute("DELETE FROM save_versions WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(db_err("cannot delete the save version"))
    }
}
