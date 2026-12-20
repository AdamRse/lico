//! Repository traits: persistence of the library, play history, manual save paths and user artwork.
//! Implemented by `storage` (SQLite); in-memory versions live in `testing`.
//! Must not expose SQL or any storage detail: only domain types.

use std::path::PathBuf;

use crate::error::CoreResult;
use crate::model::{Artwork, ArtworkKind, Game, GameId, PlaySession, PlayStats};

/// Stores the games of the library with their labels and attributes.
pub trait GameRepository: Send + Sync {
    /// Inserts or fully replaces the game (labels, label suppressions, attributes included).
    fn upsert_game(&self, game: &Game) -> CoreResult<()>;
    /// The game with this id, if stored.
    fn game(&self, id: &GameId) -> CoreResult<Option<Game>>;
    /// All games, sorted by title (case-insensitive).
    fn games(&self) -> CoreResult<Vec<Game>>;
    /// Removes the game and everything attached to it. Returns `false` if it did not exist.
    fn delete_game(&self, id: &GameId) -> CoreResult<bool>;
}

/// Stores play sessions (one per game run) for play time and "recently played".
pub trait PlayHistory: Send + Sync {
    /// Saves a session; recording the same `(game, started_at)` again updates its end time.
    fn record_session(&self, session: &PlaySession) -> CoreResult<()>;
    /// Sessions of a game, oldest first.
    fn sessions(&self, game: &GameId) -> CoreResult<Vec<PlaySession>>;
    /// Totals of a game (running sessions are counted but add no time).
    fn play_stats(&self, game: &GameId) -> CoreResult<PlayStats>;
}

/// Stores save paths defined by the user (they win over automatic locators).
pub trait SaveRepository: Send + Sync {
    /// User-defined save paths of a game, in the order given.
    fn manual_saves(&self, game: &GameId) -> CoreResult<Vec<PathBuf>>;
    /// Replaces the user-defined save paths of a game (empty = back to automatic).
    fn set_manual_saves(&self, game: &GameId, paths: &[PathBuf]) -> CoreResult<()>;
}

/// Stores artwork chosen by the user (always first in the metadata chain).
pub trait ArtworkRepository: Send + Sync {
    /// User artwork of a game, sorted by kind.
    fn artwork_overrides(&self, game: &GameId) -> CoreResult<Vec<Artwork>>;
    /// Sets the user artwork of `artwork.kind`, replacing any previous one.
    fn set_artwork_override(&self, game: &GameId, artwork: &Artwork) -> CoreResult<()>;
    /// Removes the user artwork of `kind`. Returns `false` if there was none.
    fn clear_artwork_override(&self, game: &GameId, kind: ArtworkKind) -> CoreResult<bool>;
}
