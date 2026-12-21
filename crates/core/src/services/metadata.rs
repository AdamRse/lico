//! `MetadataSource`: one provider of titles, genres and artwork; `fetch_metadata` runs the
//! priority chain (user override → local caches → SteamGridDB → IGDB, ordered at wiring time).

use tracing::warn;

use crate::error::CoreResult;
use crate::model::{Game, Metadata};

/// One metadata provider.
pub trait MetadataSource: Send + Sync {
    /// Short name for logs and settings (e.g. `steamgriddb`).
    fn name(&self) -> &str;
    /// Metadata for `game`, `None` if the source knows nothing about it.
    fn fetch(&self, game: &Game) -> CoreResult<Option<Metadata>>;
}

/// Queries `chain` in priority order and merges results (first source providing a field wins).
/// A failing source is logged and skipped so one broken provider never blocks the others.
pub fn fetch_metadata(chain: &[&dyn MetadataSource], game: &Game) -> Metadata {
    fetch_metadata_report(chain, game).0
}

/// Like `fetch_metadata`, also returning how many sources failed (network down, bad key...),
/// so callers can retry later instead of remembering "nothing found".
pub fn fetch_metadata_report(chain: &[&dyn MetadataSource], game: &Game) -> (Metadata, usize) {
    let mut merged = Metadata::default();
    let mut failed = 0;
    for source in chain {
        match source.fetch(game) {
            Ok(Some(found)) => merged.fill_from(found),
            Ok(None) => {}
            Err(err) => {
                failed += 1;
                warn!(source = source.name(), game = %game.id, %err, "metadata source failed")
            }
        }
    }
    (merged, failed)
}
