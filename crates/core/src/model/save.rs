//! Save locations of a game and the rule combining locators: manual paths win.
//! If the user defined any path for a game, automatic guesses are ignored for that game.

use std::path::PathBuf;

/// Who found a save location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SaveOrigin {
    /// Defined or corrected by the user.
    Manual,
    /// From an emulator profile.
    EmulatorProfile,
    /// From the Ludusavi manifest.
    Manifest,
}

/// A directory or file holding saves of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLocation {
    pub path: PathBuf,
    pub origin: SaveOrigin,
}

/// Combines the results of all locators: only manual locations if there are any, otherwise all
/// automatic ones. Duplicated paths are removed (first kept), order is preserved.
pub fn resolve_save_locations(found: impl IntoIterator<Item = SaveLocation>) -> Vec<SaveLocation> {
    let mut all: Vec<SaveLocation> = Vec::new();
    for loc in found {
        if !all.iter().any(|l| l.path == loc.path) {
            all.push(loc);
        }
    }
    if all.iter().any(|l| l.origin == SaveOrigin::Manual) {
        all.retain(|l| l.origin == SaveOrigin::Manual);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loc(path: &str, origin: SaveOrigin) -> SaveLocation {
        SaveLocation {
            path: path.into(),
            origin,
        }
    }

    #[test]
    fn manual_locations_replace_automatic_ones() {
        let res = resolve_save_locations([
            loc("/auto", SaveOrigin::Manifest),
            loc("/mine", SaveOrigin::Manual),
        ]);
        assert_eq!(res, vec![loc("/mine", SaveOrigin::Manual)]);
    }

    #[test]
    fn automatic_locations_are_kept_and_deduplicated() {
        let res = resolve_save_locations([
            loc("/a", SaveOrigin::Manifest),
            loc("/b", SaveOrigin::EmulatorProfile),
            loc("/a", SaveOrigin::EmulatorProfile),
        ]);
        assert_eq!(
            res,
            vec![
                loc("/a", SaveOrigin::Manifest),
                loc("/b", SaveOrigin::EmulatorProfile)
            ]
        );
    }
}
