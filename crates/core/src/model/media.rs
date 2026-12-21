//! Game metadata and artwork returned by `MetadataSource`s, the rule merging a priority chain,
//! and how fetched metadata is kept on a game (`attr`, `apply_metadata`).
//! Rule: for each field, the first source (highest priority) that provides it wins.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{Game, LabelKind};

/// Game attributes written by the metadata service (kept across rescans, see `sync_source`).
pub mod attr {
    /// Genres from online sources, one per line; they also become automatic labels.
    pub const GENRES: &str = "genres";
    /// Short description from online sources.
    pub const DESCRIPTION: &str = "description";
    /// Unix seconds of the last online lookup (found or not), so lookups are not repeated.
    pub const METADATA_FETCHED: &str = "metadata_fetched";
    /// Every metadata attribute.
    pub const ALL: [&str; 3] = [GENRES, DESCRIPTION, METADATA_FETCHED];
}

/// Genres stored on the game by `apply_metadata`.
pub fn genres(game: &Game) -> Vec<&str> {
    game.attribute(attr::GENRES)
        .map(|g| g.lines().filter(|l| !l.trim().is_empty()).collect())
        .unwrap_or_default()
}

/// Whether the last online lookup of `game` is younger than `retry_after`.
pub fn fetched_recently(game: &Game, now: SystemTime, retry_after: Duration) -> bool {
    let Some(secs) = game
        .attribute(attr::METADATA_FETCHED)
        .and_then(|s| s.parse::<u64>().ok())
    else {
        return false;
    };
    let at = UNIX_EPOCH + Duration::from_secs(secs);
    now.duration_since(at).is_ok_and(|age| age < retry_after)
}

/// Stores the result of an online lookup on `game`: genres (also as automatic labels, replacing
/// the previous genre labels), description and lookup time. Fields `found` lacks are kept.
pub fn apply_metadata(game: &mut Game, found: &Metadata, now: SystemTime) {
    if !found.genres.is_empty() {
        let old: Vec<String> = genres(game).iter().map(|g| super::label_key(g)).collect();
        let mut autos: Vec<String> = game
            .labels
            .iter()
            .filter(|l| l.kind == LabelKind::Auto && !old.contains(&l.key()))
            .map(|l| l.name.clone())
            .collect();
        autos.extend(found.genres.iter().cloned());
        game.labels.set_auto(autos.iter().map(String::as_str));
        game.attributes
            .insert(attr::GENRES.into(), found.genres.join("\n"));
    }
    if let Some(desc) = found
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        game.attributes
            .insert(attr::DESCRIPTION.into(), desc.to_owned());
    }
    let secs = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    game.attributes
        .insert(attr::METADATA_FETCHED.into(), secs.to_string());
}

/// Kind of artwork, matching the places the UI shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArtworkKind {
    /// Portrait cover (library grid).
    Cover,
    /// Wide background image (game page).
    Hero,
    /// Transparent title logo.
    Logo,
    Icon,
}

/// Where an artwork can be loaded from: local path or remote URL (cached by the metadata crate).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artwork {
    pub kind: ArtworkKind,
    pub location: String,
}

/// Display-ready artwork of a game (cached, resized local files), sent to the UIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameArt {
    pub game: super::GameId,
    pub cover: Option<std::path::PathBuf>,
    pub hero: Option<std::path::PathBuf>,
    /// Genres/description were saved on the game: the UI should reload it.
    pub game_changed: bool,
}

/// Metadata of a game; every field is optional because sources are partial.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub title: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub artwork: Vec<Artwork>,
}

impl Metadata {
    /// Fills the fields still missing in `self` from `lower` (a lower-priority source).
    /// Artwork is merged per kind.
    pub fn fill_from(&mut self, lower: Metadata) {
        if self.title.is_none() {
            self.title = lower.title;
        }
        if self.description.is_none() {
            self.description = lower.description;
        }
        if self.genres.is_empty() {
            self.genres = lower.genres;
        }
        for art in lower.artwork {
            if !self.artwork.iter().any(|a| a.kind == art.kind) {
                self.artwork.push(art);
            }
        }
    }

    /// Location of the artwork of this kind, if any.
    pub fn artwork(&self, kind: ArtworkKind) -> Option<&str> {
        self.artwork
            .iter()
            .find(|a| a.kind == kind)
            .map(|a| a.location.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceId;

    #[test]
    fn genres_become_labels_and_replace_old_ones() {
        let mut game = Game::new(SourceId::STEAM, "1", "x");
        game.labels.set_auto(["Steam Deck"]);
        game.labels.add_manual("Favori");
        let now = UNIX_EPOCH + Duration::from_secs(1_000);
        let found = Metadata {
            genres: vec!["RPG".into(), "Puzzle".into()],
            description: Some(" A game. ".into()),
            ..Metadata::default()
        };
        apply_metadata(&mut game, &found, now);
        assert_eq!(genres(&game), vec!["RPG", "Puzzle"]);
        assert!(game.labels.contains("rpg") && game.labels.contains("Steam Deck"));
        assert_eq!(game.attribute(attr::DESCRIPTION), Some("A game."));
        let found = Metadata {
            genres: vec!["Action".into()],
            ..Metadata::default()
        };
        apply_metadata(&mut game, &found, now);
        assert!(!game.labels.contains("rpg") && game.labels.contains("Action"));
        assert!(game.labels.contains("Favori") && game.labels.contains("Steam Deck"));
        assert_eq!(game.attribute(attr::DESCRIPTION), Some("A game."));
    }

    #[test]
    fn lookup_age() {
        let mut game = Game::new(SourceId::STEAM, "1", "x");
        let day = Duration::from_secs(86_400);
        let now = UNIX_EPOCH + day * 100;
        assert!(!fetched_recently(&game, now, day * 30));
        apply_metadata(&mut game, &Metadata::default(), now - day * 10);
        assert!(fetched_recently(&game, now, day * 30));
        assert!(!fetched_recently(&game, now, day * 5));
    }

    fn art(kind: ArtworkKind, location: &str) -> Artwork {
        Artwork {
            kind,
            location: location.into(),
        }
    }

    #[test]
    fn higher_priority_fields_win() {
        let mut top = Metadata {
            title: Some("Mine".into()),
            artwork: vec![art(ArtworkKind::Cover, "/my/cover.png")],
            ..Metadata::default()
        };
        top.fill_from(Metadata {
            title: Some("Theirs".into()),
            description: Some("desc".into()),
            genres: vec!["RPG".into()],
            artwork: vec![
                art(ArtworkKind::Cover, "https://x/cover.png"),
                art(ArtworkKind::Hero, "https://x/hero.png"),
            ],
        });
        assert_eq!(top.title.as_deref(), Some("Mine"));
        assert_eq!(top.description.as_deref(), Some("desc"));
        assert_eq!(top.genres, vec!["RPG"]);
        assert_eq!(top.artwork(ArtworkKind::Cover), Some("/my/cover.png"));
        assert_eq!(top.artwork(ArtworkKind::Hero), Some("https://x/hero.png"));
        assert_eq!(top.artwork(ArtworkKind::Logo), None);
    }
}
