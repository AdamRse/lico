//! `GameRepository` on SQLite: games with attributes and labels (incl. user label suppressions).
//! Loading reads 3 queries for any number of games (no per-game query).
//! Must not merge labels: the `LabelSet` given by core is stored as is.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lico_core::CoreResult;
use lico_core::model::{Game, GameId, LabelKind, SourceId};
use lico_core::services::GameRepository;
use rusqlite::{Connection, Transaction, params};

use super::Database;
use super::convert::{db_err, from_millis, label_kind_str};

impl GameRepository for Database {
    fn upsert_game(&self, game: &Game) -> CoreResult<()> {
        let mut conn = self.conn();
        let tx = conn
            .transaction()
            .map_err(db_err("cannot start transaction"))?;
        write_game(&tx, game).map_err(db_err("cannot save game"))?;
        tx.commit().map_err(db_err("cannot save game"))
    }

    fn game(&self, id: &GameId) -> CoreResult<Option<Game>> {
        let conn = self.conn();
        let games = load_games(&conn, Some(id)).map_err(db_err("cannot read game"))?;
        Ok(games.into_iter().next())
    }

    fn games(&self) -> CoreResult<Vec<Game>> {
        load_games(&self.conn(), None).map_err(db_err("cannot read games"))
    }

    fn delete_game(&self, id: &GameId) -> CoreResult<bool> {
        let conn = self.conn();
        let deleted = conn
            .execute("DELETE FROM games WHERE id = ?1", [id.as_str()])
            .map_err(db_err("cannot delete game"))?;
        Ok(deleted > 0)
    }
}

fn write_game(tx: &Transaction<'_>, game: &Game) -> rusqlite::Result<()> {
    let id = game.id.as_str();
    tx.execute(
        "INSERT INTO sources (id) VALUES (?1) ON CONFLICT DO NOTHING",
        [game.source.as_str()],
    )?;
    tx.execute(
        "INSERT INTO games (id, source_id, external_id, title, sort_title, installed, install_dir)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (id) DO UPDATE SET
            title = excluded.title, sort_title = excluded.sort_title,
            installed = excluded.installed, install_dir = excluded.install_dir",
        params![
            id,
            game.source.as_str(),
            game.external_id,
            game.title,
            game.title.to_lowercase(),
            game.installed,
            game.install_dir.as_ref().map(|p| p.to_string_lossy()),
        ],
    )?;
    tx.execute("DELETE FROM game_attributes WHERE game_id = ?1", [id])?;
    let mut attr =
        tx.prepare("INSERT INTO game_attributes (game_id, key, value) VALUES (?1, ?2, ?3)")?;
    for (key, value) in &game.attributes {
        attr.execute(params![id, key, value])?;
    }
    tx.execute("DELETE FROM game_labels WHERE game_id = ?1", [id])?;
    // The no-op update makes RETURNING give the id of an existing label too.
    let mut label = tx.prepare(
        "INSERT INTO labels (key, name) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET name = CASE WHEN ?3 THEN excluded.name ELSE name END
         RETURNING id",
    )?;
    let mut link =
        tx.prepare("INSERT INTO game_labels (game_id, label_id, kind) VALUES (?1, ?2, ?3)")?;
    for l in game.labels.iter() {
        let label_id: i64 = label.query_row(params![l.key(), l.name, true], |r| r.get(0))?;
        link.execute(params![id, label_id, label_kind_str(l.kind)])?;
    }
    for key in game.labels.suppressed() {
        let label_id: i64 = label.query_row(params![key, key, false], |r| r.get(0))?;
        link.execute(params![id, label_id, "suppressed"])?;
    }
    Ok(())
}

/// Label names of one game as read from `game_labels`, grouped by kind.
#[derive(Default)]
struct StoredLabels {
    auto: Vec<String>,
    manual: Vec<String>,
    suppressed: Vec<String>,
}

/// Loads one game (`only`) or all of them, sorted by title.
fn load_games(conn: &Connection, only: Option<&GameId>) -> rusqlite::Result<Vec<Game>> {
    let filter = only.map(GameId::as_str);
    let mut games: Vec<Game> = conn
        .prepare(
            "SELECT id, source_id, external_id, title, installed, install_dir, added_at FROM games
             WHERE ?1 IS NULL OR id = ?1 ORDER BY sort_title, id",
        )?
        .query_map([filter], |r| {
            let mut game = Game::new(
                SourceId::new(&r.get::<_, String>(1)?),
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            );
            game.installed = r.get(4)?;
            game.install_dir = r.get::<_, Option<String>>(5)?.map(PathBuf::from);
            game.added_at = Some(from_millis(r.get(6)?));
            Ok(game)
        })?
        .collect::<rusqlite::Result<_>>()?;
    let index: BTreeMap<String, usize> = games
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str().to_owned(), i))
        .collect();

    let mut attrs = conn.prepare(
        "SELECT game_id, key, value FROM game_attributes WHERE ?1 IS NULL OR game_id = ?1",
    )?;
    let rows = attrs.query_map([filter], |r| {
        Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
    })?;
    for row in rows {
        let (game_id, key, value) = row?;
        if let Some(&i) = index.get(&game_id) {
            games[i].attributes.insert(key, value);
        }
    }

    // Per game: auto labels first (set_auto replaces autos), then manual, then suppressions.
    let mut labels: BTreeMap<usize, StoredLabels> = BTreeMap::new();
    let mut stmt = conn.prepare(
        "SELECT gl.game_id, gl.kind, l.name FROM game_labels gl JOIN labels l ON l.id = gl.label_id
         WHERE ?1 IS NULL OR gl.game_id = ?1",
    )?;
    let rows = stmt.query_map([filter], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (game_id, kind, name) = row?;
        let Some(&i) = index.get(&game_id) else {
            continue;
        };
        let entry = labels.entry(i).or_default();
        match kind.as_str() {
            k if k == label_kind_str(LabelKind::Auto) => entry.auto.push(name),
            k if k == label_kind_str(LabelKind::Manual) => entry.manual.push(name),
            _ => entry.suppressed.push(name),
        }
    }
    for (i, stored) in labels {
        let set = &mut games[i].labels;
        set.set_auto(stored.auto.iter().map(String::as_str));
        for name in &stored.manual {
            set.add_manual(name);
        }
        for name in &stored.suppressed {
            set.suppress(name);
        }
    }
    Ok(games)
}
