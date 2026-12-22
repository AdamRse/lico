//! `SaveService`: the save features in one place for the UIs (`SaveManager`) and the game
//! supervisor (`GameHooks`: a version before each game and after it ended). Locators give the
//! locations ("manual wins"), `Versioner` the versions.

use std::path::PathBuf;
use std::sync::Arc;

use lico_core::model::{Game, GameId, SaveLocation, SaveVersion, SnapshotKind, VersionReason};
use lico_core::services::{GameHooks, SaveLocator, SaveManager, SaveRepository, locate_saves};
use lico_core::{CoreError, CoreResult};

use crate::versions::{Snapshot, VersionError, Versioner};

/// Locations, manual paths and versions of games' saves.
pub struct SaveService {
    pub locators: Vec<Arc<dyn SaveLocator>>,
    /// Manual paths.
    pub repo: Arc<dyn SaveRepository>,
    pub versioner: Versioner,
}

fn core_err(err: VersionError) -> CoreError {
    match err {
        VersionError::Repository(e) => e,
        VersionError::Io(e) => CoreError::backend("save files", e),
    }
}

impl SaveService {
    fn paths(&self, game: &Game) -> Vec<PathBuf> {
        self.locations(game).into_iter().map(|l| l.path).collect()
    }

    fn snapshot(&self, game: &Game, reason: VersionReason) -> CoreResult<SnapshotKind> {
        let made = self
            .versioner
            .snapshot(game, &self.paths(game), reason)
            .map_err(core_err)?;
        Ok(match made {
            Snapshot::Created(_) => SnapshotKind::Created,
            Snapshot::Unchanged => SnapshotKind::Unchanged,
            Snapshot::NoSaves => SnapshotKind::NoSaves,
            Snapshot::TooBig(size) => SnapshotKind::TooBig(size),
        })
    }

    /// Automatic version around a game session: failures and skips are only logged.
    fn auto_snapshot(&self, game: &Game, reason: VersionReason) {
        match self.snapshot(game, reason) {
            Ok(SnapshotKind::TooBig(size)) => tracing::warn!(
                game = %game.id,
                size,
                "saves too big for an automatic version (see [saves] max_version_mb)"
            ),
            Ok(kind) => {
                tracing::debug!(game = %game.id, ?kind, reason = reason.as_str(), "save version")
            }
            Err(err) => tracing::warn!(%err, game = %game.id, "cannot make a save version"),
        }
    }
}

impl SaveManager for SaveService {
    fn locations(&self, game: &Game) -> Vec<SaveLocation> {
        let refs: Vec<&dyn SaveLocator> = self.locators.iter().map(AsRef::as_ref).collect();
        locate_saves(&refs, game)
    }

    fn manual_paths(&self, game: &GameId) -> CoreResult<Vec<PathBuf>> {
        self.repo.manual_saves(game)
    }

    fn set_manual_paths(&self, game: &GameId, paths: &[PathBuf]) -> CoreResult<()> {
        self.repo.set_manual_saves(game, paths)
    }

    fn versions(&self, game: &GameId) -> CoreResult<Vec<SaveVersion>> {
        self.versioner.versions(game).map_err(core_err)
    }

    fn snapshot_now(&self, game: &Game) -> CoreResult<SnapshotKind> {
        self.snapshot(game, VersionReason::Manual)
    }

    fn restore(&self, game: &Game, version: &SaveVersion) -> CoreResult<()> {
        self.versioner
            .restore(game, version, &self.paths(game))
            .map(|_| ())
            .map_err(core_err)
    }

    fn delete_version(&self, version: &SaveVersion) -> CoreResult<()> {
        self.versioner.delete(version).map_err(core_err)
    }

    fn versions_folder(&self, game: &GameId) -> PathBuf {
        self.versioner.folder(game)
    }

    fn describe_versions(&self, game: &GameId) -> CoreResult<()> {
        self.versioner.describe(game).map_err(core_err)
    }

    fn import_versions(&self, game: &Game) -> CoreResult<usize> {
        self.versioner.import(game).map_err(core_err)
    }
}

impl GameHooks for SaveService {
    fn before_launch(&self, game: &Game) {
        self.auto_snapshot(game, VersionReason::BeforeGame);
    }

    fn after_end(&self, game: &Game) {
        self.auto_snapshot(game, VersionReason::AfterGame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::{SaveOrigin, SourceId};
    use lico_core::testing::{FixedClock, MemoryRepos, StaticSaveLocator};
    use std::fs;
    use std::time::Duration;

    #[test]
    fn manual_paths_feed_hooks_versions_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("save.dat");
        fs::write(&save, "start").unwrap();
        let repos = Arc::new(MemoryRepos::default());
        let clock = Arc::new(FixedClock::at(100));
        let service = SaveService {
            // The in-memory repository has no manual locator: the test plays one.
            locators: vec![Arc::new(StaticSaveLocator {
                name: "manual".into(),
                locations: vec![SaveLocation {
                    path: save.clone(),
                    origin: SaveOrigin::Manual,
                }],
                fail: false,
            })],
            repo: repos.clone(),
            versioner: Versioner {
                repo: repos.clone(),
                dir: dir.path().join("versions"),
                keep: 10,
                max_bytes: 1 << 20,
                clock: clock.clone(),
            },
        };
        let game = Game::new(SourceId::NATIVE, "g", "G");
        service
            .set_manual_paths(&game.id, std::slice::from_ref(&save))
            .unwrap();
        assert_eq!(
            service.manual_paths(&game.id).unwrap(),
            std::slice::from_ref(&save)
        );
        assert_eq!(service.locations(&game)[0].path, save);

        service.before_launch(&game);
        fs::write(&save, "after playing").unwrap();
        clock.advance(Duration::from_secs(60));
        service.after_end(&game);
        let versions = service.versions(&game.id).unwrap();
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].reason, VersionReason::AfterGame);
        assert_eq!(
            service.snapshot_now(&game).unwrap(),
            SnapshotKind::Unchanged
        );

        clock.advance(Duration::from_secs(60));
        service.restore(&game, &versions[1]).unwrap();
        assert_eq!(fs::read_to_string(&save).unwrap(), "start");
        service.delete_version(&versions[1]).unwrap();
        assert_eq!(service.versions(&game.id).unwrap().len(), 1);
    }
}
