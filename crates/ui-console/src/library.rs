//! Library view model of the console: games with their play stats, source filters, the
//! "recently played" row and the games visible with the active filter.
//! Pure data and rules (no Slint, no I/O); the shell feeds it from the repositories.

use lico_core::model::{Game, GameId, PlayStats, SourceId};

/// How many games the "recently played" row shows (one grid line).
pub const RECENT_COUNT: usize = 6;

/// Display order of known sources in the filter row; other sources follow alphabetically.
const SOURCE_ORDER: [SourceId; 6] = [
    SourceId::STEAM,
    SourceId::EPIC,
    SourceId::GOG,
    SourceId::AMAZON,
    SourceId::EMULATOR,
    SourceId::NATIVE,
];

/// A game and its play totals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub game: Game,
    pub stats: PlayStats,
}

/// A filter chip of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    All,
    Source(SourceId),
}

/// Games, filters and derived lists. Indexes in `visible`/`recents` point into `entries`.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub entries: Vec<Entry>,
    pub filters: Vec<Filter>,
    pub active_filter: usize,
    pub visible: Vec<usize>,
    pub recents: Vec<usize>,
}

impl Library {
    /// Builds the library from installed games (sorted by title by the repository).
    pub fn new(entries: Vec<Entry>) -> Self {
        let mut lib = Self {
            entries,
            ..Self::default()
        };
        lib.filters = filters_of(&lib.entries);
        lib.recents = recents_of(&lib.entries);
        lib.apply_filter();
        lib
    }

    /// Replaces the games, keeping the active filter when it still exists.
    pub fn reload(&mut self, entries: Vec<Entry>) {
        let active = self.filters.get(self.active_filter).cloned();
        *self = Self::new(entries);
        if let Some(pos) = active.and_then(|f| self.filters.iter().position(|x| *x == f)) {
            self.set_filter(pos);
        }
    }

    /// Activates filter `index` (clamped).
    pub fn set_filter(&mut self, index: usize) {
        self.active_filter = index.min(self.filters.len().saturating_sub(1));
        self.apply_filter();
    }

    /// Index in `entries` of a game id.
    pub fn position(&self, id: &GameId) -> Option<usize> {
        self.entries.iter().position(|e| e.game.id == *id)
    }

    fn apply_filter(&mut self) {
        let filter = self.filters.get(self.active_filter).unwrap_or(&Filter::All);
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| match filter {
                Filter::All => true,
                Filter::Source(s) => e.game.source == *s,
            })
            .map(|(i, _)| i)
            .collect();
    }
}

/// "All" then one chip per source present, known sources first.
fn filters_of(entries: &[Entry]) -> Vec<Filter> {
    let mut sources: Vec<SourceId> = entries.iter().map(|e| e.game.source.clone()).collect();
    sources.sort_by_key(|s| {
        let rank = SOURCE_ORDER.iter().position(|k| k == s);
        (rank.unwrap_or(SOURCE_ORDER.len()), s.as_str().to_owned())
    });
    sources.dedup();
    std::iter::once(Filter::All)
        .chain(sources.into_iter().map(Filter::Source))
        .collect()
}

/// Games played at least once, most recent first, at most `RECENT_COUNT`.
fn recents_of(entries: &[Entry]) -> Vec<usize> {
    let mut played: Vec<(usize, std::time::SystemTime)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.stats.last_played.map(|t| (i, t)))
        .collect();
    played.sort_by_key(|a| std::cmp::Reverse(a.1));
    played
        .into_iter()
        .take(RECENT_COUNT)
        .map(|(i, _)| i)
        .collect()
}

/// Initials shown on a card without artwork: first letter of the first two words ("HL").
pub fn monogram(title: &str) -> String {
    title
        .split(|c: char| c.is_whitespace() || c == '-' || c == ':')
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn entry(source: SourceId, id: &str, last: Option<u64>) -> Entry {
        Entry {
            game: Game::new(source, id, format!("Game {id}")),
            stats: PlayStats {
                sessions: u32::from(last.is_some()),
                total: Duration::ZERO,
                last_played: last.map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s)),
            },
        }
    }

    fn sample() -> Library {
        Library::new(vec![
            entry(SourceId::NATIVE, "a", Some(10)),
            entry(SourceId::new("lutris"), "b", None),
            entry(SourceId::STEAM, "c", Some(30)),
            entry(SourceId::STEAM, "d", None),
        ])
    }

    #[test]
    fn filters_list_known_sources_first() {
        let lib = sample();
        assert_eq!(
            lib.filters,
            vec![
                Filter::All,
                Filter::Source(SourceId::STEAM),
                Filter::Source(SourceId::NATIVE),
                Filter::Source(SourceId::new("lutris")),
            ]
        );
        assert_eq!(lib.visible, vec![0, 1, 2, 3]);
    }

    #[test]
    fn filter_keeps_matching_games() {
        let mut lib = sample();
        lib.set_filter(1);
        assert_eq!(lib.visible, vec![2, 3]);
        lib.set_filter(99);
        assert_eq!(lib.active_filter, 3);
        assert_eq!(lib.visible, vec![1]);
    }

    #[test]
    fn recents_most_recent_first_and_capped() {
        assert_eq!(sample().recents, vec![2, 0]);
        let many = (0..10)
            .map(|i| entry(SourceId::STEAM, &i.to_string(), Some(i)))
            .collect();
        let lib = Library::new(many);
        assert_eq!(lib.recents.len(), RECENT_COUNT);
        assert_eq!(lib.recents[0], 9);
    }

    #[test]
    fn reload_keeps_active_filter() {
        let mut lib = sample();
        lib.set_filter(2); // native
        lib.reload(vec![
            entry(SourceId::STEAM, "c", None),
            entry(SourceId::NATIVE, "a", None),
        ]);
        assert_eq!(
            lib.filters[lib.active_filter],
            Filter::Source(SourceId::NATIVE)
        );
        assert_eq!(lib.visible, vec![1]);
    }

    #[test]
    fn monogram_takes_two_initials() {
        assert_eq!(monogram("Hollow Lantern"), "HL");
        assert_eq!(monogram("portal"), "P");
        assert_eq!(monogram("Half-Life: Alyx"), "HL");
        assert_eq!(monogram("  "), "");
    }
}
