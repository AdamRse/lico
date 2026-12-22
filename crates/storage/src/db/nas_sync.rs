//! `SyncRepository` on SQLite: the NAS state of each game's saves (table `nas_sync`).

use lico_core::CoreResult;
use lico_core::model::{GameId, GameSync, SyncState};
use lico_core::services::SyncRepository;
use rusqlite::{Row, params};

use super::Database;
use super::convert::{db_err, from_millis, to_millis};

const COLUMNS: &str = "game_id, state, synced_at, acknowledged, detail";

fn row(r: &Row<'_>) -> rusqlite::Result<Option<GameSync>> {
    let id: String = r.get(0)?;
    // Ids are checked on insert; a broken one is skipped rather than failing the whole list.
    let Some(game) = GameId::parse(&id) else {
        return Ok(None);
    };
    Ok(Some(GameSync {
        game,
        state: SyncState::parse(&r.get::<_, String>(1)?),
        synced_at: r.get::<_, Option<i64>>(2)?.map(from_millis),
        acknowledged: r.get(3)?,
        detail: r.get(4)?,
    }))
}

impl SyncRepository for Database {
    fn sync_states(&self) -> CoreResult<Vec<GameSync>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<Vec<GameSync>> {
            let mut stmt =
                conn.prepare(&format!("SELECT {COLUMNS} FROM nas_sync ORDER BY game_id"))?;
            let rows = stmt.query_map([], row)?;
            rows.filter_map(|r| r.transpose()).collect()
        };
        read().map_err(db_err("cannot read the NAS states"))
    }

    fn sync_state(&self, game: &GameId) -> CoreResult<Option<GameSync>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<Option<GameSync>> {
            let mut stmt = conn.prepare(&format!(
                "SELECT {COLUMNS} FROM nas_sync WHERE game_id = ?1"
            ))?;
            let mut rows = stmt.query_map(params![game.as_str()], row)?;
            Ok(rows.next().transpose()?.flatten())
        };
        read().map_err(db_err("cannot read the NAS state"))
    }

    fn set_sync_state(&self, s: &GameSync) -> CoreResult<()> {
        self.conn()
            .execute(
                &format!("INSERT OR REPLACE INTO nas_sync ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5)"),
                params![
                    s.game.as_str(),
                    s.state.as_str(),
                    s.synced_at.map(to_millis),
                    s.acknowledged,
                    s.detail,
                ],
            )
            .map(|_| ())
            .map_err(db_err("cannot save the NAS state"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::{Game, SourceId};
    use lico_core::services::GameRepository;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn states_round_trip_and_follow_the_game() {
        let db = Database::open_in_memory().unwrap();
        let game = Game::new(SourceId::NATIVE, "g", "G");
        db.upsert_game(&game).unwrap();
        assert_eq!(db.sync_state(&game.id).unwrap(), None);
        let mut state = GameSync::pending(game.id.clone());
        db.set_sync_state(&state).unwrap();
        state.state = SyncState::Conflict;
        state.synced_at = Some(UNIX_EPOCH + Duration::from_millis(1234));
        state.acknowledged = "1-a.tar.gz".into();
        state.detail = "2-b.tar.gz".into();
        db.set_sync_state(&state).unwrap();
        assert_eq!(db.sync_state(&game.id).unwrap(), Some(state.clone()));
        assert_eq!(db.sync_states().unwrap(), vec![state]);
        db.delete_game(&game.id).unwrap();
        assert!(db.sync_states().unwrap().is_empty());
    }
}
