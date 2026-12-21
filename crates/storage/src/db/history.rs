//! `PlayHistory` on SQLite: play sessions keyed by `(game, started_at)`.
//! Totals are computed by core's `PlayStats::from_sessions` so the rule lives in one place
//! (the whole library's totals come from one query).

use std::collections::BTreeMap;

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

    fn all_play_stats(&self) -> CoreResult<BTreeMap<GameId, PlayStats>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<BTreeMap<GameId, Vec<PlaySession>>> {
            let mut stmt = conn.prepare(
                "SELECT game_id, started_at, ended_at FROM play_sessions ORDER BY game_id",
            )?;
            let mut by_game: BTreeMap<GameId, Vec<PlaySession>> = BTreeMap::new();
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })?;
            for row in rows {
                let (id, start, end) = row?;
                let Some(game) = GameId::parse(&id) else {
                    continue;
                };
                by_game.entry(game.clone()).or_default().push(PlaySession {
                    game,
                    started_at: from_millis(start),
                    ended_at: end.map(from_millis),
                });
            }
            Ok(by_game)
        };
        let sessions = read().map_err(db_err("cannot read play sessions"))?;
        Ok(sessions
            .into_iter()
            .map(|(id, list)| (id, PlayStats::from_sessions(&list)))
            .collect())
    }
}
