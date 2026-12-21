//! `ArtStore`: artwork files known per game and the few decoded images currently shown.
//! Only cards near the focus get a decoded image (`window`), so memory stays small on big
//! libraries; images far from the focus are dropped (Slint's own cache is capped at 5 MB).
//! Files come from the metadata worker (already resized); decoding happens here, on demand.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use lico_core::model::{GameArt, GameId};
use slint::Image;

use crate::state::{GRID_COLUMNS, Screen, State, Zone};

/// Grid rows decoded above and below the focused row.
const ROWS_AROUND: usize = 2;
/// Extra rows kept decoded beyond `ROWS_AROUND`, so moving back and forth does not decode again.
pub const ROWS_KEPT: usize = 1;

/// Artwork of the library.
#[derive(Default)]
pub struct ArtStore {
    files: HashMap<GameId, GameArt>,
}

impl ArtStore {
    /// Records new files; returns whether a game already shown changed its files (models must
    /// be rebuilt) rather than only gaining some.
    pub fn update(&mut self, art: GameArt) -> bool {
        let replaced = self
            .files
            .get(&art.game)
            .is_some_and(|old| changed(&old.cover, &art.cover) || changed(&old.hero, &art.hero));
        self.files.insert(art.game.clone(), art);
        replaced
    }

    /// Decoded cover of `game` (empty image when none).
    pub fn cover(&self, game: &GameId) -> Image {
        load(self.files.get(game).and_then(|a| a.cover.as_deref()))
    }

    /// Decoded wide image of `game` (empty image when none).
    pub fn hero(&self, game: &GameId) -> Image {
        load(self.files.get(game).and_then(|a| a.hero.as_deref()))
    }

    /// Whether `game` has a cover file.
    pub fn has_cover(&self, game: &GameId) -> bool {
        self.files.get(game).is_some_and(|a| a.cover.is_some())
    }
}

/// An old file replaced by another one (a newly found file is not a replacement).
fn changed(old: &Option<PathBuf>, new: &Option<PathBuf>) -> bool {
    old.is_some() && old != new
}

fn load(path: Option<&Path>) -> Image {
    path.and_then(|p| match Image::load_from_path(p) {
        Ok(img) => Some(img),
        Err(_) => {
            tracing::debug!(path = %p.display(), "cannot load artwork");
            None
        }
    })
    .unwrap_or_default()
}

/// Grid positions (indexes in the visible list) whose covers should be decoded now.
pub fn window(state: &State, grid_len: usize) -> Range<usize> {
    let focus_row = match (state.screen(), state.zone) {
        (Screen::Library, Zone::Grid) => state.index / GRID_COLUMNS,
        _ => 0,
    };
    let first = focus_row.saturating_sub(ROWS_AROUND) * GRID_COLUMNS;
    let last = ((focus_row + ROWS_AROUND + 1) * GRID_COLUMNS).min(grid_len);
    first.min(last)..last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_files_are_not_replacements() {
        let id = GameId::parse("steam:1").unwrap();
        let art = |cover: Option<&str>| GameArt {
            game: id.clone(),
            cover: cover.map(PathBuf::from),
            hero: None,
            game_changed: false,
        };
        let mut store = ArtStore::default();
        assert!(!store.update(art(None)));
        assert!(!store.update(art(Some("/a.jpg"))));
        assert!(store.has_cover(&id));
        assert!(!store.update(art(Some("/a.jpg"))));
        assert!(store.update(art(Some("/b.jpg"))));
    }
}
