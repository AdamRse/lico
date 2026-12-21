//! Tags: everything a filter can test on a game. A tag is a stored label (auto or manual), the
//! game's source, or a play state computed when asked ("never played", "recently played"), so
//! time-based tags never go stale in the database. Pure: the caller gives the clock time.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, SystemTime};

use super::{Game, LabelKind, PlayStats, SourceId, label_key};

/// Something a game can have, as tested by filters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tag {
    /// A label, by comparison key (see `label_key`).
    Label(String),
    Source(SourceId),
    NeverPlayed,
    /// Played within `TagContext::recent`.
    RecentlyPlayed,
}

impl Tag {
    /// Tag of a label name (stored by key, so case and spaces do not matter).
    pub fn label(name: &str) -> Self {
        Self::Label(label_key(name))
    }

    /// Reads back a tag written by `Display` (`label:<key>`, `source:<id>`, `never-played`,
    /// `recent`). Returns `None` for anything else.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "never-played" => return Some(Self::NeverPlayed),
            "recent" => return Some(Self::RecentlyPlayed),
            _ => {}
        }
        let (kind, value) = raw.split_once(':')?;
        if value.trim().is_empty() {
            return None;
        }
        match kind {
            "label" => Some(Self::label(value)),
            "source" => Some(Self::Source(SourceId::new(value))),
            _ => None,
        }
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Label(key) => write!(f, "label:{key}"),
            Self::Source(id) => write!(f, "source:{id}"),
            Self::NeverPlayed => f.write_str("never-played"),
            Self::RecentlyPlayed => f.write_str("recent"),
        }
    }
}

/// What computed tags depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagContext {
    pub now: SystemTime,
    /// How far back "recently played" goes.
    pub recent: Duration,
}

impl Default for TagContext {
    /// The Unix epoch with no "recent" window (tests, empty views).
    fn default() -> Self {
        Self {
            now: SystemTime::UNIX_EPOCH,
            recent: Duration::ZERO,
        }
    }
}

/// Whether `game` (with its play totals) has `tag`.
pub fn has_tag(game: &Game, stats: &PlayStats, tag: &Tag, ctx: &TagContext) -> bool {
    match tag {
        Tag::Label(key) => game.labels.contains(key),
        Tag::Source(source) => game.source == *source,
        Tag::NeverPlayed => stats.sessions == 0,
        Tag::RecentlyPlayed => stats
            .last_played
            .is_some_and(|t| ctx.now.duration_since(t).unwrap_or_default() <= ctx.recent),
    }
}

/// A label used in the library: display name, how many games carry it, and whether at least
/// one game got it from the user (only those can be set from the console).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelUse {
    pub name: String,
    pub games: usize,
    pub manual: bool,
}

impl LabelUse {
    /// Tag matching this label.
    pub fn tag(&self) -> Tag {
        Tag::label(&self.name)
    }
}

/// Every label of `games`, sorted by name (case-insensitive). The display name is the first
/// manual spelling met, else the first one.
pub fn label_uses<'a>(games: impl IntoIterator<Item = &'a Game>) -> Vec<LabelUse> {
    let mut uses: BTreeMap<String, LabelUse> = BTreeMap::new();
    for label in games.into_iter().flat_map(|g| g.labels.iter()) {
        let manual = label.kind == LabelKind::Manual;
        let entry = uses.entry(label.key()).or_insert_with(|| LabelUse {
            name: label.name.clone(),
            games: 0,
            manual: false,
        });
        if manual && !entry.manual {
            entry.name = label.name.clone();
        }
        entry.games += 1;
        entry.manual |= manual;
    }
    uses.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(now: u64) -> TagContext {
        TagContext {
            now: SystemTime::UNIX_EPOCH + Duration::from_secs(now),
            recent: Duration::from_secs(100),
        }
    }

    fn played(last: Option<u64>) -> PlayStats {
        PlayStats {
            sessions: u32::from(last.is_some()),
            total: Duration::ZERO,
            last_played: last.map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s)),
        }
    }

    #[test]
    fn tags_round_trip_through_text() {
        for tag in [
            Tag::label("  Rogue  Like "),
            Tag::Source(SourceId::GOG),
            Tag::NeverPlayed,
            Tag::RecentlyPlayed,
        ] {
            assert_eq!(Tag::parse(&tag.to_string()), Some(tag));
        }
        assert_eq!(Tag::label("Rogue Like").to_string(), "label:rogue like");
        for bad in ["", "label:", "label: ", "x:y", "recently"] {
            assert_eq!(Tag::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn computed_tags_follow_play_stats_and_time() {
        let mut game = Game::new(SourceId::STEAM, "1", "A");
        game.labels.add_manual("Coop");
        let never = played(None);
        let at_900 = played(Some(900));
        assert!(has_tag(&game, &never, &Tag::NeverPlayed, &ctx(1000)));
        assert!(!has_tag(&game, &at_900, &Tag::NeverPlayed, &ctx(1000)));
        assert!(has_tag(&game, &at_900, &Tag::RecentlyPlayed, &ctx(1000)));
        assert!(!has_tag(&game, &at_900, &Tag::RecentlyPlayed, &ctx(1001)));
        assert!(!has_tag(&game, &never, &Tag::RecentlyPlayed, &ctx(0)));
        assert!(has_tag(&game, &never, &Tag::label("COOP"), &ctx(0)));
        assert!(has_tag(
            &game,
            &never,
            &Tag::Source(SourceId::STEAM),
            &ctx(0)
        ));
        assert!(!has_tag(
            &game,
            &never,
            &Tag::Source(SourceId::GOG),
            &ctx(0)
        ));
    }

    #[test]
    fn label_uses_count_games_and_prefer_manual_names() {
        let mut a = Game::new(SourceId::STEAM, "1", "A");
        a.labels.set_auto(["rpg", "SNES"]);
        let mut b = Game::new(SourceId::STEAM, "2", "B");
        b.labels.add_manual("RPG");
        let uses = label_uses([&a, &b]);
        assert_eq!(
            uses,
            vec![
                LabelUse {
                    name: "RPG".into(),
                    games: 2,
                    manual: true
                },
                LabelUse {
                    name: "SNES".into(),
                    games: 1,
                    manual: false
                },
            ]
        );
        assert_eq!(uses[0].tag(), Tag::label("rpg"));
    }
}
