//! `PlayHistory` on SQLite: play sessions keyed by `(game, started_at)`.
//! Totals are computed by core's `PlayStats::from_sessions` so the rule lives in one place.

use lico_core::CoreResult;
use lico_core::model::{GameId, PlaySession, PlayStats};
use lico_core::services::PlayHistory;
use rusqlite::params;

use super::Database;
use super::convert::{db_err, from_millis, to_millis};

impl PlayHistory for Database {
    fn record_session(&self, session: &PlaySession) -> CoreResult<()> {
        self.conn()
            .execute(
                "INSERT INTO play_sessions (game_id, started_at, ended_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (game_id, started_at) DO UPDATE SET ended_at = excluded.ended_at",
                params![
                    session.game.as_str(),
                    to_millis(session.started_at),
                    session.ended_at.map(to_millis),
                ],
            )
            .map_err(db_err("cannot record play session"))?;
        Ok(())
    }

    fn sessions(&self, game: &GameId) -> CoreResult<Vec<PlaySession>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<Vec<PlaySession>> {
            let mut stmt = conn.prepare(
                "SELECT started_at, ended_at FROM play_sessions WHERE game_id = ?1 ORDER BY started_at",
            )?;
            let rows = stmt.query_map([game.as_str()], |r| {
                Ok(PlaySession {
                    game: game.clone(),
                    started_at: from_millis(r.get(0)?),
                    ended_at: r.get::<_, Option<i64>>(1)?.map(from_millis),
                })
            })?;
            rows.collect()
        };
        read().map_err(db_err("cannot read play sessions"))
    }

    fn play_stats(&self, game: &GameId) -> CoreResult<PlayStats> {
        Ok(PlayStats::from_sessions(&self.sessions(game)?))
    }
}
