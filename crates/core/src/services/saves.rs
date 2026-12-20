//! `SaveLocator`: finds save locations of a game (manual paths, Ludusavi manifest, emulator
//! profile); `locate_saves` combines all locators with the "manual wins" rule.

use tracing::warn;

use crate::error::CoreResult;
use crate::model::{Game, SaveLocation, resolve_save_locations};

/// One way of finding saves.
pub trait SaveLocator: Send + Sync {
    /// Short name for logs (e.g. `ludusavi`).
    fn name(&self) -> &str;
    /// Save locations this locator knows for `game` (may be empty).
    fn locate(&self, game: &Game) -> CoreResult<Vec<SaveLocation>>;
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
