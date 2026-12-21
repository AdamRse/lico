//! The Ludusavi manifest in memory (`Manifest`: entries with save rules, looked up by Steam id,
//! GOG id or normalised title, aliases resolved) and how a library game is matched to an entry.
//! Built only while matching (after a download or when new games appear), then dropped.

pub mod parse;

use std::collections::HashMap;

use lico_core::model::{Game, SaveRule, SourceId};

pub use parse::{ManifestEntry, ParseError};

/// Entries with save rules and their lookup tables.
#[derive(Debug, Default)]
pub struct Manifest {
    entries: Vec<ManifestEntry>,
    by_steam: HashMap<u64, usize>,
    by_gog: HashMap<u64, usize>,
    by_title: HashMap<String, usize>,
}

/// Title key: lowercase letters and digits only (`Clair Obscur: Expedition 33` →
/// `clairobscurexpedition33`), so punctuation and ™/® differences do not matter.
pub fn title_key(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

impl Manifest {
    /// Reads the manifest text.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut entries = Vec::new();
        let mut aliases = Vec::new();
        parse::parse(text, |entry| match entry.alias.clone() {
            Some(target) if entry.rules.is_empty() => aliases.push((entry.name, target)),
            _ => entries.push(entry),
        })?;
        Ok(Self::from_entries(entries, aliases))
    }

    /// Builds the lookup tables; `aliases` = (alias name, target name).
    pub fn from_entries(entries: Vec<ManifestEntry>, aliases: Vec<(String, String)>) -> Self {
        let mut manifest = Self::default();
        for (i, entry) in entries.iter().enumerate() {
            for id in &entry.steam_ids {
                manifest.by_steam.entry(*id).or_insert(i);
            }
            for id in &entry.gog_ids {
                manifest.by_gog.entry(*id).or_insert(i);
            }
            manifest.by_title.entry(title_key(&entry.name)).or_insert(i);
        }
        for (alias, target) in aliases {
            if let Some(i) = manifest.by_title.get(&title_key(&target)).copied() {
                manifest.by_title.entry(title_key(&alias)).or_insert(i);
            }
        }
        manifest.entries = entries;
        manifest
    }

    /// Number of entries with save rules.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no entry was read.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entry of `game`: by Steam or GOG id for those stores, else by title.
    pub fn find(&self, game: &Game) -> Option<&ManifestEntry> {
        let id = game.external_id.parse::<u64>().ok();
        let by_id = match (&game.source, id) {
            (s, Some(id)) if *s == SourceId::STEAM => self.by_steam.get(&id),
            (s, Some(id)) if *s == SourceId::GOG => self.by_gog.get(&id),
            _ => None,
        };
        by_id
            .or_else(|| self.by_title.get(&title_key(&game.title)))
            .map(|i| &self.entries[*i])
    }

    /// Rules of `game` (empty when the manifest does not know it).
    pub fn rules(&self, game: &Game) -> Vec<SaveRule> {
        self.find(game).map(|e| e.rules.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, steam: &[u64], gog: &[u64]) -> ManifestEntry {
        ManifestEntry {
            name: name.into(),
            steam_ids: steam.to_vec(),
            gog_ids: gog.to_vec(),
            alias: None,
            rules: vec![SaveRule {
                path: format!("<base>/{name}"),
                ..Default::default()
            }],
        }
    }

    fn manifest() -> Manifest {
        Manifest::from_entries(
            vec![
                entry("Celeste", &[504230], &[]),
                entry("IXION", &[], &[2014295976]),
                entry("Clair Obscur: Expedition 33", &[1903340], &[]),
            ],
            vec![("Celeste Classic".into(), "Celeste".into())],
        )
    }

    #[test]
    fn finds_by_store_id_then_title() {
        let m = manifest();
        let found = |game: &Game| m.find(game).map(|e| e.name.clone());
        assert_eq!(
            found(&Game::new(SourceId::STEAM, "504230", "Whatever")).as_deref(),
            Some("Celeste")
        );
        assert_eq!(
            found(&Game::new(SourceId::GOG, "2014295976", "Ixion")).as_deref(),
            Some("IXION")
        );
        // Epic and store-less games: by title, punctuation and case ignored.
        assert_eq!(
            found(&Game::new(
                SourceId::EPIC,
                "abc",
                "Clair Obscur Expedition 33™"
            ))
            .as_deref(),
            Some("Clair Obscur: Expedition 33")
        );
        assert_eq!(
            found(&Game::new(SourceId::NATIVE, "x", "celeste classic")).as_deref(),
            Some("Celeste")
        );
        assert!(found(&Game::new(SourceId::NATIVE, "y", "Unknown")).is_none());
        // A Steam id unknown to the manifest still falls back to the title.
        assert_eq!(
            found(&Game::new(SourceId::STEAM, "1", "IXION")).as_deref(),
            Some("IXION")
        );
    }

    #[test]
    fn parse_keeps_aliases_out_of_the_entries() {
        let text = "Celeste:\n  files:\n    <base>/s: {}\nOld Celeste:\n  alias: Celeste\n";
        let m = Manifest::parse(text).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(
            m.rules(&Game::new(SourceId::NATIVE, "x", "Old Celeste"))[0].path,
            "<base>/s"
        );
    }
}
