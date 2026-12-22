//! Repository traits: persistence of the library, play history, smart filters and sort order,
//! manual save paths, manifest save rules, save versions, their NAS state and user artwork.
//! Implemented by `storage` (SQLite); in-memory versions live in `testing`.
//! Must not expose SQL or any storage detail: only domain types.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::error::CoreResult;
use crate::model::{
    Artwork, ArtworkKind, Game, GameId, GameSync, PlaySession, PlayStats, SaveRule, SaveVersion,
    SmartFilter, SortOrder,
};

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
    /// Totals of every game played at least once, read at once (whole library views).
    fn all_play_stats(&self) -> CoreResult<BTreeMap<GameId, PlayStats>>;
}

/// Stores how the user views the library: smart filters and the chosen sort order.
pub trait FilterRepository: Send + Sync {
    /// Smart filters, in display order.
    fn smart_filters(&self) -> CoreResult<Vec<SmartFilter>>;
    /// Replaces every smart filter (the list is small and edited as a whole).
    fn set_smart_filters(&self, filters: &[SmartFilter]) -> CoreResult<()>;
    /// Last sort order chosen in the console (default: by name).
    fn sort_order(&self) -> CoreResult<SortOrder>;
    /// Remembers the sort order.
    fn set_sort_order(&self, order: SortOrder) -> CoreResult<()>;
}

/// Stores save paths defined by the user (they win over automatic locators).
pub trait SaveRepository: Send + Sync {
    /// User-defined save paths of a game, in the order given.
    fn manual_saves(&self, game: &GameId) -> CoreResult<Vec<PathBuf>>;
    /// Replaces the user-defined save paths of a game (empty = back to automatic).
    fn set_manual_saves(&self, game: &GameId, paths: &[PathBuf]) -> CoreResult<()>;
    /// Manifest rules matched for a game (empty when the manifest does not know it).
    fn manifest_rules(&self, game: &GameId) -> CoreResult<Vec<SaveRule>>;
    /// Stores the rules matched for a game with the manifest version they come from.
    fn set_manifest_rules(
        &self,
        game: &GameId,
        version: &str,
        rules: &[SaveRule],
    ) -> CoreResult<()>;
    /// Manifest version each game was matched against (games never matched are absent).
    fn manifest_versions(&self) -> CoreResult<BTreeMap<GameId, String>>;
}

/// Stores the list of save versions (the archives themselves are files, see `saves`).
pub trait SaveVersions: Send + Sync {
    /// Stores a new version; returns its id.
    fn add_version(&self, version: &SaveVersion) -> CoreResult<i64>;
    /// Versions of a game, newest first.
    fn versions(&self, game: &GameId) -> CoreResult<Vec<SaveVersion>>;
    /// Forgets a version (its archive is removed by the caller).
    fn delete_version(&self, id: i64) -> CoreResult<()>;
}

/// Stores artwork chosen by the user (always first in the metadata chain) and artwork found by
/// online sources (remembered so they are not asked again at every start).
pub trait ArtworkRepository: Send + Sync {
    /// User artwork of a game, sorted by kind.
    fn artwork_overrides(&self, game: &GameId) -> CoreResult<Vec<Artwork>>;
    /// Sets the user artwork of `artwork.kind`, replacing any previous one.
    fn set_artwork_override(&self, game: &GameId, artwork: &Artwork) -> CoreResult<()>;
    /// Removes the user artwork of `kind`. Returns `false` if there was none.
    fn clear_artwork_override(&self, game: &GameId, kind: ArtworkKind) -> CoreResult<bool>;
    /// Artwork found by online sources for a game, sorted by kind.
    fn fetched_artwork(&self, game: &GameId) -> CoreResult<Vec<Artwork>>;
    /// Replaces the artwork found by online sources for a game.
    fn set_fetched_artwork(&self, game: &GameId, artwork: &[Artwork]) -> CoreResult<()>;
}

/// Stores the NAS state of each game's saves.
pub trait SyncRepository: Send + Sync {
    /// Every game with a NAS record.
    fn sync_states(&self) -> CoreResult<Vec<GameSync>>;
    /// The record of one game.
    fn sync_state(&self, game: &GameId) -> CoreResult<Option<GameSync>>;
    /// Creates or replaces a record.
    fn set_sync_state(&self, state: &GameSync) -> CoreResult<()>;
}
