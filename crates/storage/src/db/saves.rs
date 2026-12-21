//! `SaveRepository` on SQLite (user-defined save paths, manifest rules per game) and the matching
//! `SaveLocator` ("manual").
//! Must not apply the "manual wins" rule: core's `resolve_save_locations` does.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lico_core::CoreResult;
use lico_core::model::{Game, GameId, SaveLocation, SaveOrigin, SaveRule};
use lico_core::services::{SaveLocator, SaveRepository};
use rusqlite::{OptionalExtension, params};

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

    fn manifest_rules(&self, game: &GameId) -> CoreResult<Vec<SaveRule>> {
        let text: Option<String> = self
            .conn()
            .query_row(
                "SELECT rules FROM manifest_saves WHERE game_id = ?1",
                params![game.as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err("cannot read manifest save rules"))?;
        Ok(text
            .unwrap_or_default()
            .lines()
            .filter_map(SaveRule::from_line)
            .collect())
    }

    fn set_manifest_rules(
        &self,
        game: &GameId,
        version: &str,
        rules: &[SaveRule],
    ) -> CoreResult<()> {
        let text: Vec<String> = rules.iter().map(SaveRule::to_line).collect();
        self.conn()
            .execute(
                "INSERT INTO manifest_saves (game_id, version, rules) VALUES (?1, ?2, ?3)
                 ON CONFLICT (game_id) DO UPDATE SET version = excluded.version, rules = excluded.rules",
                params![game.as_str(), version, text.join("\n")],
            )
            .map(|_| ())
            .map_err(db_err("cannot save manifest save rules"))
    }

    fn manifest_versions(&self) -> CoreResult<BTreeMap<GameId, String>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<BTreeMap<GameId, String>> {
            let mut stmt = conn.prepare("SELECT game_id, version FROM manifest_saves")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut all = BTreeMap::new();
            for row in rows {
                let (id, version) = row?;
                if let Some(id) = GameId::parse(&id) {
                    all.insert(id, version);
                }
            }
            Ok(all)
        };
        read().map_err(db_err("cannot read manifest versions"))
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
