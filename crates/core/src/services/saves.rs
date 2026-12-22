//! `SaveLocator`: finds save locations of a game (manual paths, Ludusavi manifest, emulator
//! profile); `locate_saves` combines all locators with the "manual wins" rule. `SaveManager`:
//! what the UIs do with saves (locations, manual paths, versions).

use tracing::warn;

use crate::error::CoreResult;
use std::path::PathBuf;

use crate::model::{
    Game, GameId, GamePlaces, SaveLocation, SaveVersion, SnapshotKind, resolve_save_locations,
};

/// One way of finding saves.
pub trait SaveLocator: Send + Sync {
    /// Short name for logs (e.g. `ludusavi`).
    fn name(&self) -> &str;
    /// Save locations this locator knows for `game` (may be empty).
    fn locate(&self, game: &Game) -> CoreResult<Vec<SaveLocation>>;
}

/// Tells where a game lives (install folder, store root, Wine prefix): implemented with the
/// knowledge of each store in `launchers`.
pub trait PlacesProvider: Send + Sync {
    /// Places of `game` (unknown parts are `None`).
    fn places(&self, game: &Game) -> GamePlaces;
}

/// Runs every locator and applies `resolve_save_locations`. Failing locators are logged and skipped.
pub fn locate_saves(locators: &[&dyn SaveLocator], game: &Game) -> Vec<SaveLocation> {
    let found = locators.iter().flat_map(|l| match l.locate(game) {
        Ok(locs) => locs,
        Err(err) => {
            warn!(locator = l.name(), game = %game.id, %err, "save locator failed");
            Vec::new()
        }
    });
    resolve_save_locations(found)
}

/// Save management offered to the UIs (implemented in `saves`).
pub trait SaveManager: Send + Sync {
    /// Where the game's saves are now (manual paths only if the user set any).
    fn locations(&self, game: &Game) -> Vec<SaveLocation>;
    /// Paths set by the user.
    fn manual_paths(&self, game: &GameId) -> CoreResult<Vec<PathBuf>>;
    /// Replaces the paths set by the user (empty = automatic again).
    fn set_manual_paths(&self, game: &GameId, paths: &[PathBuf]) -> CoreResult<()>;
    /// Versions of the game, newest first.
    fn versions(&self, game: &GameId) -> CoreResult<Vec<SaveVersion>>;
    /// Makes a version now.
    fn snapshot_now(&self, game: &Game) -> CoreResult<SnapshotKind>;
    /// Puts `version` back (the current state is versioned first).
    fn restore(&self, game: &Game, version: &SaveVersion) -> CoreResult<()>;
    /// Deletes a version.
    fn delete_version(&self, version: &SaveVersion) -> CoreResult<()>;
    /// Folder holding the game's version archives and their descriptions (copied to the NAS).
    fn versions_folder(&self, game: &GameId) -> PathBuf;
    /// Makes that folder self-describing (a description per archive) before it is copied.
    fn describe_versions(&self, game: &GameId) -> CoreResult<()>;
    /// Lists the archives copied back into that folder that are not known yet; returns how many.
    fn import_versions(&self, game: &Game) -> CoreResult<usize>;
}
