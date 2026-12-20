//! `SaveRepository` on SQLite (user-defined save paths) and the matching `SaveLocator` ("manual").
//! Must not apply the "manual wins" rule: core's `resolve_save_locations` does.

use std::path::PathBuf;

use lico_core::CoreResult;
use lico_core::model::{Game, GameId, SaveLocation, SaveOrigin};
use lico_core::services::{SaveLocator, SaveRepository};
use rusqlite::params;

use super::Database;
use super::convert::db_err;

const MANUAL: &str = "manual";

impl SaveRepository for Database {
    fn manual_saves(&self, game: &GameId) -> CoreResult<Vec<PathBuf>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<Vec<PathBuf>> {
            let mut stmt = conn.prepare(
                "SELECT path FROM save_locations WHERE game_id = ?1 AND origin = ?2 ORDER BY position",
            )?;
            let rows = stmt.query_map(params![game.as_str(), MANUAL], |r| {
                r.get::<_, String>(0).map(PathBuf::from)
            })?;
            rows.collect()
        };
        read().map_err(db_err("cannot read save paths"))
    }

    fn set_manual_saves(&self, game: &GameId, paths: &[PathBuf]) -> CoreResult<()> {
        let mut conn = self.conn();
        let mut write = || -> rusqlite::Result<()> {
            let tx = conn.transaction()?;
            tx.execute(
                "DELETE FROM save_locations WHERE game_id = ?1 AND origin = ?2",
                params![game.as_str(), MANUAL],
            )?;
            {
                let mut insert = tx.prepare(
                    "INSERT INTO save_locations (game_id, position, path, origin) VALUES (?1, ?2, ?3, ?4)",
                )?;
                for (position, path) in paths.iter().enumerate() {
                    insert.execute(params![
                        game.as_str(),
                        position as i64,
                        path.to_string_lossy(),
                        MANUAL
                    ])?;
                }
            }
            tx.commit()
        };
        write().map_err(db_err("cannot save save paths"))
    }
}

impl SaveLocator for Database {
    fn name(&self) -> &str {
        MANUAL
    }

    fn locate(&self, game: &Game) -> CoreResult<Vec<SaveLocation>> {
        Ok(self
            .manual_saves(&game.id)?
            .into_iter()
            .map(|path| SaveLocation {
                path,
                origin: SaveOrigin::Manual,
            })
            .collect())
    }
}
