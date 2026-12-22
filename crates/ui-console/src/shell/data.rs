//! What the console reads from the repositories: games with their play stats, views (smart
//! filters, sort order), NAS states. Errors are logged and give empty data.

use std::collections::BTreeMap;
use std::time::Duration;

use lico_core::model::{GameId, SyncState, TagContext};

use super::ConsoleServices;
use crate::library::{Entry, Views};

/// NAS states known at start (`None` when the NAS thread does not run).
pub(super) fn nas_states(services: &ConsoleServices) -> Option<BTreeMap<GameId, SyncState>> {
    services.nas.as_ref()?;
    let states = services.nas_states.sync_states().unwrap_or_else(|err| {
        tracing::warn!(%err, "cannot read the NAS states");
        Vec::new()
    });
    Some(states.into_iter().map(|s| (s.game, s.state)).collect())
}

/// Smart filters, sort order (only read at start: then the console keeps its own) and tag time.
pub(super) fn views(services: &ConsoleServices, recent: Duration, with_sort: bool) -> Views {
    let smart = services.filters.smart_filters().unwrap_or_else(|err| {
        tracing::warn!(%err, "cannot read smart filters");
        Vec::new()
    });
    let sort = if with_sort {
        services.filters.sort_order().unwrap_or_else(|err| {
            tracing::warn!(%err, "cannot read the sort order");
            Default::default()
        })
    } else {
        Default::default()
    };
    Views {
        smart,
        sort,
        tags: TagContext {
            now: services.clock.now(),
            recent,
        },
    }
}

/// Reads installed games and their play stats (one query). Errors leave an empty library
/// (logged).
pub(super) fn load_entries(services: &ConsoleServices) -> Vec<Entry> {
    let games = services.games.games().unwrap_or_else(|err| {
        tracing::error!(%err, "cannot read the library");
        Vec::new()
    });
    let mut stats = services.history.all_play_stats().unwrap_or_else(|err| {
        tracing::warn!(%err, "cannot read play stats");
        Default::default()
    });
    games
        .into_iter()
        .filter(|g| g.installed)
        .map(|game| {
            let stats = stats.remove(&game.id).unwrap_or_default();
            Entry { game, stats }
        })
        .collect()
}
