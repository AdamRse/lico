//! Library refresh: merges the result of each `LibraryScanner` into the `GameRepository`.
//! Rules: the scanner owns title, install state, folder, attributes and automatic labels; the
//! user's labels (and removed automatic ones) and user attributes (chosen emulator, Proton build), metadata attributes and genre labels are kept; a game no longer found is marked not
//! installed (hidden in console) but kept with its play time, so a reinstall brings it back.

use std::collections::BTreeMap;

use tracing::{info, warn};

use crate::error::CoreResult;
use crate::model::{Game, GameId, LabelKind, SourceId, gamepad, media, proton};

use super::{GameRepository, LibraryScanner, Registry};

/// What a refresh changed for one source.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Installed games reported by the scanner.
    pub found: usize,
    /// Games new to the library.
    pub added: usize,
    /// Games that were installed and are no longer found.
    pub removed: usize,
}

/// Merges `scanned` (the full scan of `source`) into `repo`. Only changed games are written.
pub fn sync_source(
    repo: &dyn GameRepository,
    source: &SourceId,
    scanned: Vec<Game>,
) -> CoreResult<SyncReport> {
    let mut known: BTreeMap<GameId, Game> = repo
        .games()?
        .into_iter()
        .filter(|g| &g.source == source)
        .map(|g| (g.id.clone(), g))
        .collect();
    let mut report = SyncReport::default();
    for found in scanned.into_iter().filter(|g| &g.source == source) {
        report.found += 1;
        let merged = match known.remove(&found.id) {
            Some(old) => {
                let merged = merge(&old, found);
                if merged == old {
                    continue;
                }
                merged
            }
            None => {
                report.added += 1;
                found
            }
        };
        repo.upsert_game(&merged)?;
    }
    for mut gone in known.into_values().filter(|g| g.installed) {
        report.removed += 1;
        gone.installed = false;
        repo.upsert_game(&gone)?;
    }
    Ok(report)
}

/// Attributes set by the user or the metadata service (never by scanners): kept across rescans.
const KEPT_ATTRIBUTES: [&str; 9] = [
    crate::model::rom::attr::EMULATOR,
    media::attr::GENRES,
    media::attr::DESCRIPTION,
    media::attr::METADATA_FETCHED,
    gamepad::attr::DETECTED,
    gamepad::attr::CHECKED,
    gamepad::attr::CORRECTED,
    gamepad::attr::PLAY_WITH,
    proton::attr::BUILD,
];

/// `old` updated with the scanner's view `found`, user labels and attributes kept.
fn merge(old: &Game, mut found: Game) -> Game {
    for key in KEPT_ATTRIBUTES {
        if let Some(value) = old.attributes.get(key) {
            found.attributes.insert(key.to_owned(), value.clone());
        }
    }
    // Genre labels come from metadata, not from the scanner: keep them.
    let genres = media::genres(&found);
    let mut labels = old.labels.clone();
    labels.set_auto(
        found
            .labels
            .iter()
            .filter(|l| l.kind == LabelKind::Auto)
            .map(|l| l.name.as_str())
            .chain(genres),
    );
    Game {
        labels,
        added_at: old.added_at,
        ..found
    }
}

/// Scans every registered source and merges the results. A failing source is logged and
/// skipped (its games stay as they were) so one broken store never empties the others.
pub fn refresh_library(
    scanners: &Registry<dyn LibraryScanner>,
    repo: &dyn GameRepository,
) -> Vec<(SourceId, CoreResult<SyncReport>)> {
    scanners
        .iter()
        .map(|scanner| {
            let source = scanner.source();
            let result = scanner
                .scan()
                .and_then(|games| sync_source(repo, &source, games));
            match &result {
                Ok(r) => info!(%source, found = r.found, added = r.added, removed = r.removed, "library refreshed"),
                Err(err) => warn!(%source, %err, "library refresh failed"),
            }
            (source, result)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::testing::{MemoryRepos, StaticScanner};

    fn steam(id: &str, title: &str) -> Game {
        Game::new(SourceId::STEAM, id, title)
    }

    #[test]
    fn adds_updates_and_hides_games_keeping_user_labels() {
        let repo = MemoryRepos::default();
        let mut portal = steam("620", "Portal 2");
        portal.labels.set_auto(["Puzzle"]);
        portal.labels.add_manual("Favori");
        portal.attributes.insert("emulator".into(), "mine".into());
        gamepad::set_play_with(&mut portal, Some(crate::model::PlayWith::Keyboard));
        portal.attributes.insert("scanned".into(), "old".into());
        let genre = crate::model::Metadata {
            genres: vec!["RPG".into()],
            ..crate::model::Metadata::default()
        };
        crate::model::apply_metadata(&mut portal, &genre, std::time::UNIX_EPOCH);
        repo.upsert_game(&portal).unwrap();
        repo.upsert_game(&steam("400", "Portal")).unwrap();
        repo.upsert_game(&Game::new(SourceId::NATIVE, "x", "Mine"))
            .unwrap();

        let mut rescanned = steam("620", "Portal 2 (new name)");
        rescanned.labels.set_auto(["Coop"]);
        let report = sync_source(
            &repo,
            &SourceId::STEAM,
            vec![rescanned, steam("570", "Dota 2")],
        )
        .unwrap();
        assert_eq!(
            report,
            SyncReport {
                found: 2,
                added: 1,
                removed: 1
            }
        );

        let portal = repo.game(&portal.id).unwrap().unwrap();
        assert_eq!(portal.title, "Portal 2 (new name)");
        assert!(portal.labels.contains("Favori") && portal.labels.contains("Coop"));
        assert!(!portal.labels.contains("Puzzle"));
        assert!(
            portal.labels.contains("RPG"),
            "genre labels survive rescans"
        );
        assert_eq!(portal.attribute("emulator"), Some("mine"));
        assert!(!gamepad::shown_in_console(&portal));
        assert_eq!(portal.attribute("scanned"), None);
        let old = repo.game(&steam("400", "").id).unwrap().unwrap();
        assert!(!old.installed);
        assert!(repo.game(&steam("570", "").id).unwrap().is_some());
        // Other sources are untouched.
        let native = Game::new(SourceId::NATIVE, "x", "Mine");
        assert!(repo.game(&native.id).unwrap().unwrap().installed);

        // Reinstalled: visible again; a second identical sync changes nothing.
        let again = vec![steam("400", "Portal"), steam("570", "Dota 2")];
        let report = sync_source(&repo, &SourceId::STEAM, again.clone()).unwrap();
        assert_eq!((report.added, report.removed), (0, 1)); // 620 is gone this time
        assert!(repo.game(&old.id).unwrap().unwrap().installed);
        let report = sync_source(&repo, &SourceId::STEAM, again).unwrap();
        assert_eq!(
            report,
            SyncReport {
                found: 2,
                added: 0,
                removed: 0
            }
        );
    }

    #[test]
    fn refresh_runs_every_scanner() {
        let repo = MemoryRepos::default();
        let mut scanners: Registry<dyn LibraryScanner> = Registry::new();
        scanners
            .register(Arc::new(StaticScanner {
                source: SourceId::STEAM,
                games: vec![steam("620", "Portal 2")],
            }))
            .unwrap();
        let results = refresh_library(&scanners, &repo);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].1.as_ref().unwrap().added, 1);
        assert_eq!(repo.games().unwrap().len(), 1);
    }
}
