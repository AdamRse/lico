//! Library views: sort orders and the user's smart filters ("has all of these tags, none of
//! those", plus an optional sort). Rules are pure and work on any list item that gives a game
//! and its play totals.

use std::cmp::{Ordering, Reverse};
use std::fmt;

use super::{Game, PlayStats, Tag, TagContext, has_tag};

/// Order of the library grid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SortOrder {
    /// Title A → Z.
    #[default]
    Name,
    /// Most recently played first; never played last.
    LastPlayed,
    /// Most played first.
    PlayTime,
    /// Newest in the library first.
    Added,
}

impl SortOrder {
    /// Every order, in menu order.
    pub const ALL: [SortOrder; 4] = [Self::Name, Self::LastPlayed, Self::PlayTime, Self::Added];

    /// Reads back a value written by `Display`.
    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|o| o.to_string() == raw)
    }

    /// Compares two games for this order; ties fall back to the title, then the id.
    pub fn compare(self, a: (&Game, &PlayStats), b: (&Game, &PlayStats)) -> Ordering {
        let first = match self {
            Self::Name => Ordering::Equal,
            // `Reverse(None)` sorts after any `Reverse(Some)`: never played go last.
            Self::LastPlayed => Reverse(a.1.last_played).cmp(&Reverse(b.1.last_played)),
            Self::PlayTime => b.1.total.cmp(&a.1.total),
            Self::Added => Reverse(a.0.added_at).cmp(&Reverse(b.0.added_at)),
        };
        first
            .then_with(|| a.0.title.to_lowercase().cmp(&b.0.title.to_lowercase()))
            .then_with(|| a.0.id.cmp(&b.0.id))
    }

    /// Sorts `items` in this order; `parts` gives each item's game and play totals.
    pub fn sort<T>(self, items: &mut [T], parts: impl Fn(&T) -> (&Game, &PlayStats)) {
        items.sort_by(|a, b| self.compare(parts(a), parts(b)));
    }
}

impl fmt::Display for SortOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Name => "name",
            Self::LastPlayed => "last-played",
            Self::PlayTime => "play-time",
            Self::Added => "added",
        })
    }
}

/// A filter saved by the user, shown as a chip in the console.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SmartFilter {
    pub name: String,
    /// The game must have every one of these.
    pub include: Vec<Tag>,
    /// The game must have none of these.
    pub exclude: Vec<Tag>,
    /// Order applied when the filter is picked (`None` keeps the current one).
    pub sort: Option<SortOrder>,
}

impl SmartFilter {
    /// Whether the game passes the filter.
    pub fn matches(&self, game: &Game, stats: &PlayStats, ctx: &TagContext) -> bool {
        self.include.iter().all(|t| has_tag(game, stats, t, ctx))
            && !self.exclude.iter().any(|t| has_tag(game, stats, t, ctx))
    }

    /// Replaces tag `old` by `new` (a renamed label); a tag present twice is kept once.
    pub fn rename_tag(&mut self, old: &Tag, new: &Tag) {
        for list in [&mut self.include, &mut self.exclude] {
            for tag in list.iter_mut().filter(|t| *t == old) {
                *tag = new.clone();
            }
            let mut seen = Vec::with_capacity(list.len());
            list.retain(|t| {
                let fresh = !seen.contains(t);
                seen.push(t.clone());
                fresh
            });
        }
    }

    /// Removes tag `tag` (a deleted label). Returns `true` when the filter used it.
    pub fn remove_tag(&mut self, tag: &Tag) -> bool {
        let before = self.include.len() + self.exclude.len();
        self.include.retain(|t| t != tag);
        self.exclude.retain(|t| t != tag);
        before != self.include.len() + self.exclude.len()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::model::SourceId;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn item(title: &str, last: Option<u64>, minutes: u64, added: u64) -> (Game, PlayStats) {
        let mut game = Game::new(SourceId::STEAM, title, title);
        game.added_at = Some(at(added));
        let stats = PlayStats {
            sessions: u32::from(last.is_some()),
            total: Duration::from_secs(minutes * 60),
            last_played: last.map(at),
        };
        (game, stats)
    }

    fn sorted(order: SortOrder) -> Vec<String> {
        let mut items = vec![
            item("b", Some(10), 5, 3),
            item("A", None, 0, 1),
            item("c", Some(30), 5, 2),
            item("d", None, 0, 4),
        ];
        order.sort(&mut items, |(g, s)| (g, s));
        items.into_iter().map(|(g, _)| g.title).collect()
    }

    #[test]
    fn sort_orders() {
        assert_eq!(sorted(SortOrder::Name), ["A", "b", "c", "d"]);
        assert_eq!(sorted(SortOrder::LastPlayed), ["c", "b", "A", "d"]);
        assert_eq!(sorted(SortOrder::PlayTime), ["b", "c", "A", "d"]);
        assert_eq!(sorted(SortOrder::Added), ["d", "b", "c", "A"]);
    }

    #[test]
    fn sort_order_text_round_trip() {
        for order in SortOrder::ALL {
            assert_eq!(SortOrder::parse(&order.to_string()), Some(order));
        }
        assert_eq!(SortOrder::parse("title"), None);
    }

    #[test]
    fn smart_filter_needs_all_included_and_no_excluded() {
        let ctx = TagContext {
            now: at(100),
            recent: Duration::from_secs(50),
        };
        let filter = SmartFilter {
            name: "Coop à finir".into(),
            include: vec![Tag::label("coop"), Tag::Source(SourceId::STEAM)],
            exclude: vec![Tag::label("Terminé")],
            sort: None,
        };
        let (mut game, stats) = item("x", None, 0, 0);
        assert!(!filter.matches(&game, &stats, &ctx));
        game.labels.add_manual("Coop");
        assert!(filter.matches(&game, &stats, &ctx));
        game.labels.add_manual("terminé");
        assert!(!filter.matches(&game, &stats, &ctx));
        assert!(SmartFilter::default().matches(&game, &stats, &ctx));
    }

    #[test]
    fn renaming_and_removing_tags() {
        let mut filter = SmartFilter {
            include: vec![Tag::label("rpg"), Tag::label("jrpg")],
            exclude: vec![Tag::label("rpg")],
            ..SmartFilter::default()
        };
        filter.rename_tag(&Tag::label("rpg"), &Tag::label("JRPG"));
        assert_eq!(filter.include, [Tag::label("jrpg")]);
        assert_eq!(filter.exclude, [Tag::label("jrpg")]);
        assert!(filter.remove_tag(&Tag::label("jrpg")));
        assert!(!filter.remove_tag(&Tag::label("jrpg")));
        assert!(filter.include.is_empty() && filter.exclude.is_empty());
    }
}
