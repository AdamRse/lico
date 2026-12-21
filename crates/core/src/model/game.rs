//! `Game`, its stable `GameId` and the open-ended `SourceId` (steam, epic, gog, amazon, emulator, native...).
//! New sources need no edit here: any string is a valid source id; constants are conveniences.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::time::SystemTime;

use super::LabelSet;

/// Identifier of a game source (store, emulator family...). Lowercase ASCII by convention.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceId(Cow<'static, str>);

impl SourceId {
    pub const STEAM: SourceId = SourceId(Cow::Borrowed("steam"));
    /// Epic Games Store, through Heroic.
    pub const EPIC: SourceId = SourceId(Cow::Borrowed("epic"));
    /// GOG, through Heroic.
    pub const GOG: SourceId = SourceId(Cow::Borrowed("gog"));
    /// Amazon (Prime Gaming), through Heroic.
    pub const AMAZON: SourceId = SourceId(Cow::Borrowed("amazon"));
    pub const EMULATOR: SourceId = SourceId(Cow::Borrowed("emulator"));
    pub const NATIVE: SourceId = SourceId(Cow::Borrowed("native"));

    /// Creates a source id (trimmed, lowercased so ids compare reliably).
    pub fn new(id: &str) -> Self {
        Self(Cow::Owned(id.trim().to_ascii_lowercase()))
    }

    /// The id as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Stable game identifier: `<source>:<external id>` (e.g. `steam:620`). Survives rescans.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameId(String);

impl GameId {
    /// Builds the id from the source and the source-specific id (Steam appid, Epic/GOG/Amazon app name, ROM path...).
    pub fn new(source: &SourceId, external_id: &str) -> Self {
        Self(format!("{source}:{external_id}"))
    }

    /// Rebuilds an id read back from storage. Returns `None` if it lacks the `source:` prefix.
    pub fn parse(raw: &str) -> Option<Self> {
        let (source, rest) = raw.split_once(':')?;
        (!source.is_empty() && !rest.is_empty()).then(|| Self(raw.to_owned()))
    }

    /// The source part of the id.
    pub fn source(&self) -> SourceId {
        // Invariant: every constructor guarantees a `:` separator.
        SourceId::new(self.0.split_once(':').map_or("", |(s, _)| s))
    }

    /// The id as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A game of the library, whatever its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub id: GameId,
    pub source: SourceId,
    /// Source-specific id (Steam appid, Epic/GOG/Amazon app name, ROM path...).
    pub external_id: String,
    pub title: String,
    pub installed: bool,
    pub install_dir: Option<PathBuf>,
    pub labels: LabelSet,
    /// Source-specific data the launcher needs (e.g. `runner`, `platform`, `emulator`).
    pub attributes: BTreeMap<String, String>,
    /// When lico first stored the game (set by the repository, `None` before).
    pub added_at: Option<SystemTime>,
}

impl Game {
    /// Creates an installed game with no labels nor attributes; the id is derived from source + external id.
    pub fn new(source: SourceId, external_id: impl Into<String>, title: impl Into<String>) -> Self {
        let external_id = external_id.into();
        Self {
            id: GameId::new(&source, &external_id),
            source,
            external_id,
            title: title.into(),
            installed: true,
            install_dir: None,
            labels: LabelSet::default(),
            attributes: BTreeMap::new(),
            added_at: None,
        }
    }

    /// Returns a source-specific attribute.
    pub fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes.get(key).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_id_combines_source_and_external_id() {
        let game = Game::new(SourceId::STEAM, "620", "Portal 2");
        assert_eq!(game.id.as_str(), "steam:620");
        assert_eq!(game.id.source(), SourceId::STEAM);
    }

    #[test]
    fn game_id_keeps_colons_in_external_id() {
        let id = GameId::new(&SourceId::EMULATOR, "/roms/a:b.sfc");
        assert_eq!(id.source(), SourceId::EMULATOR);
        assert_eq!(GameId::parse(id.as_str()), Some(id));
    }

    #[test]
    fn game_id_parse_rejects_malformed() {
        assert_eq!(GameId::parse("noseparator"), None);
        assert_eq!(GameId::parse(":620"), None);
        assert_eq!(GameId::parse("steam:"), None);
    }

    #[test]
    fn source_id_is_normalized() {
        assert_eq!(SourceId::new(" Steam "), SourceId::STEAM);
        assert_eq!(SourceId::new("Lutris").as_str(), "lutris");
    }
}
