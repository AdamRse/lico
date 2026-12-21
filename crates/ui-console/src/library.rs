//! Library view model of the console: games with their play stats, filter chips (all, smart
//! filters, sources), tags ticked in the "sort and filter" panel, sort order, the "recently
//! played" row and the games visible with all that applied.
//! Pure data and rules (no Slint, no I/O); the shell feeds it from the repositories.

use lico_core::model::{
    Game, GameId, LabelUse, PlayStats, SmartFilter, SortOrder, SourceId, Tag, TagContext, has_tag,
    label_uses,
};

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
    /// Index in `Library::smart`.
    Smart(usize),
    Source(SourceId),
}

/// How the user views the library (kept across reloads).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Views {
    pub smart: Vec<SmartFilter>,
    pub sort: SortOrder,
    pub tags: TagContext,
}

/// Games, filters and derived lists. Indexes in `visible`/`recents` point into `entries`.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub entries: Vec<Entry>,
    pub smart: Vec<SmartFilter>,
    pub filters: Vec<Filter>,
    pub active_filter: usize,
    pub sort: SortOrder,
    /// Tags ticked in the panel: a game must have all of them (on top of the chip).
    pub selected: Vec<Tag>,
    /// Labels of the library (panel lists).
    pub labels: Vec<LabelUse>,
    pub visible: Vec<usize>,
    pub recents: Vec<usize>,
    tags: TagContext,
}

impl Library {
    /// Builds the library from installed games with default views (sorted by name).
    pub fn new(entries: Vec<Entry>) -> Self {
        Self::with_views(entries, Views::default())
    }

    /// Builds the library from installed games and the user's views.
    pub fn with_views(entries: Vec<Entry>, views: Views) -> Self {
        let mut lib = Self {
            labels: label_uses(entries.iter().map(|e| &e.game)),
            entries,
            smart: views.smart,
            sort: views.sort,
            tags: views.tags,
            ..Self::default()
        };
        lib.filters = filters_of(&lib.entries, lib.smart.len());
        lib.recents = recents_of(&lib.entries);
        lib.apply();
        lib
    }

    /// Replaces the games and views, keeping the active chip (when it still exists) and the
    /// ticked tags. `views.sort` is ignored: the current sort stays.
    pub fn reload(&mut self, entries: Vec<Entry>, views: Views) {
        let active = self.active_filter_key();
        let selected = std::mem::take(&mut self.selected);
        let sort = self.sort;
        *self = Self::with_views(entries, Views { sort, ..views });
        self.selected = selected;
        let found = active.and_then(|key| {
            (0..self.filters.len()).find(|i| self.filter_key(*i).as_ref() == Some(&key))
        });
        self.active_filter = found.unwrap_or(0);
        self.apply();
    }

    /// Activates chip `index` (clamped). A smart filter with its own order applies it; returns
    /// that order when it changed.
    pub fn set_filter(&mut self, index: usize) -> Option<SortOrder> {
        self.active_filter = index.min(self.filters.len().saturating_sub(1));
        let mut changed = None;
        if let Some(Filter::Smart(i)) = self.filters.get(self.active_filter)
            && let Some(sort) = self.smart.get(*i).and_then(|f| f.sort)
            && sort != self.sort
        {
            self.sort = sort;
            changed = Some(sort);
        }
        self.apply();
        changed
    }

    /// Changes the sort order of the grid.
    pub fn set_sort(&mut self, sort: SortOrder) {
        self.sort = sort;
        self.apply();
    }

    /// Ticks or unticks a panel tag.
    pub fn toggle_tag(&mut self, tag: &Tag) {
        if let Some(pos) = self.selected.iter().position(|t| t == tag) {
            self.selected.remove(pos);
        } else {
            self.selected.push(tag.clone());
        }
        self.apply();
    }

    /// Unticks every panel tag.
    pub fn clear_tags(&mut self) {
        self.selected.clear();
        self.apply();
    }

    /// Tags offered in the "sort and filter" panel: play states, then every label.
    pub fn panel_tags(&self) -> Vec<Tag> {
        [Tag::NeverPlayed, Tag::RecentlyPlayed]
            .into_iter()
            .chain(self.labels.iter().map(LabelUse::tag))
            .collect()
    }

    /// Index in `entries` of a game id.
    pub fn position(&self, id: &GameId) -> Option<usize> {
        self.entries.iter().position(|e| e.game.id == *id)
    }

    /// Identity of chip `i` that survives reloads (smart filters by name).
    fn filter_key(&self, i: usize) -> Option<String> {
        Some(match self.filters.get(i)? {
            Filter::All => String::new(),
            Filter::Smart(s) => format!("smart:{}", self.smart.get(*s)?.name),
            Filter::Source(s) => format!("source:{s}"),
        })
    }

    fn active_filter_key(&self) -> Option<String> {
        self.filter_key(self.active_filter)
    }

    fn apply(&mut self) {
        let filter = self.filters.get(self.active_filter).unwrap_or(&Filter::All);
        let smart = match filter {
            Filter::Smart(i) => self.smart.get(*i),
            _ => None,
        };
        let mut visible: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| match filter {
                Filter::All => true,
                Filter::Smart(_) => smart.is_none_or(|f| f.matches(&e.game, &e.stats, &self.tags)),
                Filter::Source(s) => e.game.source == *s,
            })
            .filter(|(_, e)| {
                self.selected
                    .iter()
                    .all(|t| has_tag(&e.game, &e.stats, t, &self.tags))
            })
            .map(|(i, _)| i)
            .collect();
        let parts = |i: usize| (&self.entries[i].game, &self.entries[i].stats);
        visible.sort_by(|a, b| self.sort.compare(parts(*a), parts(*b)));
        self.visible = visible;
    }
}

/// "All", the smart filters, then one chip per source present, known sources first.
fn filters_of(entries: &[Entry], smart: usize) -> Vec<Filter> {
    let mut sources: Vec<SourceId> = entries.iter().map(|e| e.game.source.clone()).collect();
    sources.sort_by_key(|s| {
        let rank = SOURCE_ORDER.iter().position(|k| k == s);
        (rank.unwrap_or(SOURCE_ORDER.len()), s.as_str().to_owned())
    });
    sources.dedup();
    std::iter::once(Filter::All)
        .chain((0..smart).map(Filter::Smart))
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
#[path = "library_tests.rs"]
mod tests;
