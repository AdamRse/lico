//! Is a game already there? `known` finds the store-less game a download belongs to (it is then
//! reinstalled, never added twice), `in_store` the same game installed by Steam or Heroic,
//! `own_folder` the folder lico may replace. Pure, no I/O.

use std::path::{Path, PathBuf};

use super::native::attr;
use super::programs::letters;
use super::{Game, SourceId};

/// Ends of titles that do not make another game.
const EDITIONS: [&str; 7] = [
    "gameoftheyearedition",
    "gotyedition",
    "goty",
    "deluxeedition",
    "digitaledition",
    "standardedition",
    "completeedition",
];

/// A title without case, accents, punctuation nor signs.
fn key(title: &str) -> String {
    let plain = letters(&title.replace(['™', '®', '©'], ""));
    if !plain.is_empty() {
        return plain;
    }
    // Other alphabets.
    let kept = title.chars().filter(|c| c.is_alphanumeric());
    kept.flat_map(char::to_lowercase).collect()
}

fn without_edition(title: &str) -> String {
    let key = key(title);
    let short = EDITIONS.iter().find_map(|end| key.strip_suffix(end));
    match short.map(|s| s.strip_suffix("digital").unwrap_or(s)) {
        Some(short) if !short.is_empty() => short.to_owned(),
        _ => key,
    }
}

/// Whether two titles name the same game.
pub fn same_title(a: &str, b: &str) -> bool {
    let a = key(a);
    !a.is_empty() && a == key(b)
}

/// The folder lico made for `game`: it may be replaced by a new installation.
pub fn own_folder(game: &Game) -> Option<PathBuf> {
    if game.source != SourceId::NATIVE || game.attribute(attr::IN_PLACE).is_some() {
        return None;
    }
    let unpacked = game.attribute(attr::NAS_FOLDER).map(PathBuf::from);
    let gog = || {
        game.attribute(attr::GOG_ID)
            .and(game.install_dir.as_ref())
            .cloned()
    };
    unpacked.or_else(gog)
}

/// What is about to be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Newcomer<'a> {
    pub title: &'a str,
    /// Where it goes, or where it is.
    pub dir: &'a Path,
    /// The file chosen: an installer, an archive or the game's program.
    pub file: &'a Path,
}

/// The store-less game that `new` is, the surest match first.
pub fn known<'a>(games: &'a [Game], new: &Newcomer) -> Option<&'a Game> {
    let name = new.file.file_name().and_then(|n| n.to_str());
    let rank = |game: &Game| {
        let is = |value: &Path, attribute| game.attribute(attribute).map(Path::new) == Some(value);
        if is(new.file, attr::COMMAND) {
            Some(0)
        } else if own_folder(game).as_deref() == Some(new.dir) {
            Some(1)
        } else if name.is_some() && game.attribute(attr::NAS_ARCHIVE) == name {
            Some(2)
        } else if same_title(&game.title, new.title) {
            // One that lico installed rather than an entry made by hand.
            Some(if own_folder(game).is_some() { 3 } else { 4 })
        } else {
            None
        }
    };
    let native = games.iter().filter(|g| g.source == SourceId::NATIVE);
    let found = native.filter_map(|g| Some((rank(g).filter(|_| g.installed)?, g)));
    found.min_by_key(|(rank, _)| *rank).map(|(_, game)| game)
}

/// The game `title` installed by a store (Steam, or Epic, GOG, Amazon through Heroic).
pub fn in_store<'a>(games: &'a [Game], title: &str) -> Option<&'a Game> {
    let wanted = without_edition(title);
    let elsewhere = [SourceId::NATIVE, SourceId::EMULATOR];
    games.iter().find(|g| {
        g.installed
            && !elsewhere.contains(&g.source)
            && !wanted.is_empty()
            && without_edition(&g.title) == wanted
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str, title: &str, attributes: &[(&str, &str)]) -> Game {
        let mut game = Game::new(SourceId::NATIVE, id, title);
        for (key, value) in attributes {
            game.attributes.insert((*key).into(), (*value).into());
        }
        game
    }

    fn find<'a>(games: &'a [Game], title: &str, dir: &str, file: &str) -> Option<&'a str> {
        let new = Newcomer {
            title,
            dir: Path::new(dir),
            file: Path::new(file),
        };
        known(games, &new).map(|g| g.external_id.as_str())
    }

    #[test]
    fn a_game_is_known_by_its_place_its_archive_or_its_title() {
        let mut gog = game("gog", "Reanimal", &[(attr::GOG_ID, "1")]);
        gog.install_dir = Some("/g/REANIMAL".into());
        let games = [
            game("hand", "REANIMAL", &[(attr::COMMAND, "/dl/setup.exe")]),
            gog,
            game(
                "zip",
                "Renamed",
                &[(attr::NAS_FOLDER, "/g/Alba"), (attr::NAS_ARCHIVE, "a.zip")],
            ),
        ];
        assert_eq!(find(&games, "Reanimal™", "/x", "/dl/s.exe"), Some("gog"));
        assert_eq!(find(&games, "New", "/x", "/dl/setup.exe"), Some("hand"));
        assert_eq!(find(&games, "New", "/g/Alba", "/dl/b.zip"), Some("zip"));
        assert_eq!(find(&games, "New", "/x", "/dl/a.zip"), Some("zip"));
        assert_eq!(find(&games, "Reanimal 2", "/x", "/dl/s.exe"), None);
        assert_eq!(find(&games, "?", "/x", "/dl/s.exe"), None);
    }

    #[test]
    fn only_folders_made_by_lico_are_its_own() {
        let mut g = game("g", "G", &[(attr::GOG_ID, "1")]);
        g.install_dir = Some("/g/G".into());
        assert_eq!(own_folder(&g), Some("/g/G".into()));
        g.attributes.insert(attr::IN_PLACE.into(), "1".into());
        assert_eq!(own_folder(&g), None);
        let mut hand = game("h", "H", &[]);
        hand.install_dir = Some("/home/me".into());
        assert_eq!(own_folder(&hand), None);
    }

    #[test]
    fn games_of_the_stores() {
        let mut gone = Game::new(SourceId::EPIC, "2", "Alba");
        gone.installed = false;
        let games = [
            Game::new(SourceId::STEAM, "1", "Quest™: Game of the Year Edition"),
            gone,
            Game::new(SourceId::EMULATOR, "3", "Zelda"),
            game("n", "Mine", &[]),
        ];
        let id = |title| in_store(&games, title).map(|g| g.external_id.as_str());
        assert_eq!(id("QUEST"), Some("1"));
        assert_eq!(id("Quest Digital Deluxe Edition"), Some("1"));
        for other in ["Quest 2", "Alba", "Zelda", "Mine", "", "GOTY"] {
            assert_eq!(id(other), None, "{other}");
        }
    }
}
