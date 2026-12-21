//! `Resolver`: for one game, runs the metadata chain and returns display-ready artwork files.
//! Order: local sources (user override, Steam/Heroic caches) → online results remembered in the
//! DB → online sources (SteamGridDB, IGDB), asked only for what is still missing, at most once
//! per `retry_after` per game. Online results are saved (artwork URLs, genres, description).
//! Must not touch the UI; called from the metadata worker thread.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use lico_core::model::media::{self, fetched_recently};
use lico_core::model::{ArtworkKind, Game, GameId, Metadata, apply_metadata};
use lico_core::services::{
    ArtworkRepository, Clock, GameRepository, MetadataSource, fetch_metadata, fetch_metadata_report,
};
use tracing::{debug, info, warn};

use crate::cache::{ImageCache, is_remote};

/// Artwork kinds the UIs show.
pub const SHOWN: [ArtworkKind; 2] = [ArtworkKind::Cover, ArtworkKind::Hero];

/// Display-ready artwork of a game (cached, resized files).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameArt {
    pub game: GameId,
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    /// Genres/description were saved on the game: the UI should reload it.
    pub game_changed: bool,
}

/// What an online source can bring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Provides {
    pub artwork: bool,
    pub info: bool,
}

/// An online source and what it provides (it is skipped when that is already known).
pub struct OnlineSource {
    pub source: Arc<dyn MetadataSource>,
    pub provides: Provides,
}

/// Runs the chain for one game.
pub struct Resolver {
    /// User override first, then local caches.
    pub local: Vec<Arc<dyn MetadataSource>>,
    /// Online sources in priority order (empty without API keys).
    pub online: Vec<OnlineSource>,
    pub games: Arc<dyn GameRepository>,
    pub artwork: Arc<dyn ArtworkRepository>,
    pub cache: ImageCache,
    pub clock: Arc<dyn Clock>,
    /// Delay before a game is looked up online again.
    pub retry_after: Duration,
}

impl Resolver {
    /// Local sources + remembered online artwork. Without `network`, URLs not yet downloaded are
    /// skipped; the second value tells whether something was skipped.
    pub fn known(&self, game: &Game, network: bool) -> (GameArt, bool) {
        let meta = self.known_metadata(game);
        let mut skipped = false;
        let mut art = GameArt {
            game: game.id.clone(),
            cover: None,
            hero: None,
            game_changed: false,
        };
        for kind in SHOWN {
            let Some(location) = meta.artwork(kind) else {
                continue;
            };
            if !network && is_remote(location) && self.cache.cached(kind, location).is_none() {
                skipped = true;
                continue;
            }
            let file = match self.cache.get(kind, location) {
                Ok(file) => Some(file),
                Err(err) => {
                    warn!(game = %game.id, %err, "artwork unavailable");
                    None
                }
            };
            match kind {
                ArtworkKind::Cover => art.cover = file,
                _ => art.hero = file,
            }
        }
        (art, skipped)
    }

    fn known_metadata(&self, game: &Game) -> Metadata {
        let chain: Vec<&dyn MetadataSource> = self.local.iter().map(|s| s.as_ref()).collect();
        let mut meta = fetch_metadata(&chain, game);
        match self.artwork.fetched_artwork(&game.id) {
            Ok(artwork) => meta.fill_from(Metadata {
                artwork,
                ..Metadata::default()
            }),
            Err(err) => warn!(game = %game.id, %err, "cannot read remembered artwork"),
        }
        meta
    }

    /// Online sources worth asking for `game` now (missing data, not asked recently).
    fn wanted(&self, game: &Game) -> Vec<&dyn MetadataSource> {
        if self.online.is_empty() || fetched_recently(game, self.clock.now(), self.retry_after) {
            return Vec::new();
        }
        let meta = self.known_metadata(game);
        let need_art = SHOWN.iter().any(|k| meta.artwork(*k).is_none());
        let need_info = media::genres(game).is_empty();
        self.online
            .iter()
            .filter(|o| (need_art && o.provides.artwork) || (need_info && o.provides.info))
            .map(|o| o.source.as_ref())
            .collect()
    }

    /// Whether `lookup` would ask online sources for this game.
    pub fn needs_lookup(&self, game: &Game) -> bool {
        !self.wanted(game).is_empty()
    }

    /// Asks online sources (if worth it), saves what they found, then returns the artwork.
    pub fn lookup(&self, game: &Game) -> GameArt {
        let wanted = self.wanted(game);
        let mut changed = false;
        if !wanted.is_empty() {
            let (found, failed) = fetch_metadata_report(&wanted, game);
            debug!(game = %game.id, failed, art = found.artwork.len(), genres = found.genres.len(), "online lookup");
            changed = self.save(game, found, failed == 0);
        }
        let (mut art, _) = self.known(game, true);
        art.game_changed = changed;
        art
    }

    /// Saves online results; `complete` (no source failed) marks the game as looked up.
    /// Returns whether the game itself changed.
    fn save(&self, game: &Game, found: Metadata, complete: bool) -> bool {
        if !found.artwork.is_empty() {
            let mut artwork = found.artwork.clone();
            if let Ok(old) = self.artwork.fetched_artwork(&game.id) {
                artwork.extend(
                    old.into_iter()
                        .filter(|o| !found.artwork.iter().any(|a| a.kind == o.kind)),
                );
            }
            if let Err(err) = self.artwork.set_fetched_artwork(&game.id, &artwork) {
                warn!(game = %game.id, %err, "cannot remember artwork");
            }
        }
        if !complete && found.genres.is_empty() && found.description.is_none() {
            return false;
        }
        // Re-read the game: the user may have edited it while the sources answered.
        let Ok(Some(mut fresh)) = self.games.game(&game.id) else {
            return false;
        };
        let before = fresh.clone();
        apply_metadata(&mut fresh, &found, self.clock.now());
        if !complete {
            fresh.attributes.remove(media::attr::METADATA_FETCHED);
            if let Some(v) = before.attribute(media::attr::METADATA_FETCHED) {
                fresh
                    .attributes
                    .insert(media::attr::METADATA_FETCHED.into(), v.into());
            }
        }
        if let Err(err) = self.games.upsert_game(&fresh) {
            warn!(game = %game.id, %err, "cannot save metadata");
            return false;
        }
        if !found.genres.is_empty() {
            info!(game = %game.id, genres = ?found.genres, "genres found");
        }
        fresh.labels != before.labels
            || fresh.attribute(media::attr::DESCRIPTION)
                != before.attribute(media::attr::DESCRIPTION)
    }
}

#[cfg(test)]
#[path = "resolver_tests.rs"]
mod tests;
