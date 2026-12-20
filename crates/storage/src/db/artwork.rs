//! `ArtworkRepository` on SQLite (artwork chosen by the user) and the matching `MetadataSource`
//! ("user"), meant to be first in the metadata chain. Cached artwork from online sources: step 16.

use lico_core::CoreResult;
use lico_core::model::{Artwork, ArtworkKind, Game, GameId, Metadata};
use lico_core::services::{ArtworkRepository, MetadataSource};
use rusqlite::params;

use super::Database;
use super::convert::{artwork_kind, artwork_kind_str, db_err};

impl ArtworkRepository for Database {
    fn artwork_overrides(&self, game: &GameId) -> CoreResult<Vec<Artwork>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<Vec<(String, String)>> {
            let mut stmt = conn.prepare(
                "SELECT kind, location FROM artworks WHERE game_id = ?1 AND user_override = 1",
            )?;
            let rows = stmt.query_map([game.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        };
        let rows = read().map_err(db_err("cannot read artwork"))?;
        let mut art: Vec<Artwork> = rows
            .into_iter()
            .filter_map(|(kind, location)| {
                Some(Artwork {
                    kind: artwork_kind(&kind)?,
                    location,
                })
            })
            .collect();
        art.sort_by_key(|a| a.kind);
        Ok(art)
    }

    fn set_artwork_override(&self, game: &GameId, artwork: &Artwork) -> CoreResult<()> {
        self.conn()
            .execute(
                "INSERT INTO artworks (game_id, kind, user_override, location) VALUES (?1, ?2, 1, ?3)
                 ON CONFLICT (game_id, kind, user_override) DO UPDATE SET location = excluded.location",
                params![game.as_str(), artwork_kind_str(artwork.kind), artwork.location],
            )
            .map_err(db_err("cannot save artwork"))?;
        Ok(())
    }

    fn clear_artwork_override(&self, game: &GameId, kind: ArtworkKind) -> CoreResult<bool> {
        let deleted = self
            .conn()
            .execute(
                "DELETE FROM artworks WHERE game_id = ?1 AND kind = ?2 AND user_override = 1",
                params![game.as_str(), artwork_kind_str(kind)],
            )
            .map_err(db_err("cannot delete artwork"))?;
        Ok(deleted > 0)
    }
}

impl MetadataSource for Database {
    fn name(&self) -> &str {
        "user"
    }

    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>> {
        let artwork = self.artwork_overrides(&game.id)?;
        Ok((!artwork.is_empty()).then(|| Metadata {
            artwork,
            ..Metadata::default()
        }))
    }
}
