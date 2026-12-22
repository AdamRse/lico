//! Save versions of a game: `Versioner::snapshot` copies its save locations into a compressed
//! archive (skipped when nothing changed since the last version or when too big), keeps the
//! newest `keep` versions; `restore` first versions the current state, then puts an old one
//! back; `delete` removes one. Archives: `<versions dir>/<game folder>/<time>-<reason>.tar.gz`,
//! each with its description `<archive>.info` (see `info`, `import`: folders copied back from
//! the NAS are imported).

pub mod archive;
mod import;
pub mod info;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use lico_core::model::{Game, GameId, SaveVersion, VersionReason, text, to_prune};
use lico_core::services::{Clock, SaveVersions};

/// What `snapshot` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Snapshot {
    Created(SaveVersion),
    /// Same files as the newest version.
    Unchanged,
    /// No save location exists (game never saved, or unknown).
    NoSaves,
    /// Saves bigger than the limit (bytes found).
    TooBig(u64),
}

/// Failure of a version operation.
#[derive(Debug, thiserror::Error)]
pub enum VersionError {
    #[error("cannot read or write the save files: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Repository(#[from] lico_core::CoreError),
}

/// Makes, lists, restores and deletes save versions.
pub struct Versioner {
    pub repo: Arc<dyn SaveVersions>,
    /// Folder of every game's versions.
    pub dir: PathBuf,
    /// Versions kept per game.
    pub keep: usize,
    /// Saves bigger than this are not versioned.
    pub max_bytes: u64,
    pub clock: Arc<dyn Clock>,
}

impl Versioner {
    /// Folder of `game`'s archives (slug of the id, readable and stable).
    pub fn folder(&self, game: &GameId) -> PathBuf {
        let slug = text::slug(game.as_str());
        self.dir
            .join(if slug.is_empty() { "game".into() } else { slug })
    }

    /// Archive path of `version`.
    pub fn archive(&self, version: &SaveVersion) -> PathBuf {
        self.folder(&version.game).join(&version.file)
    }

    /// Versions of `game`, newest first.
    pub fn versions(&self, game: &GameId) -> Result<Vec<SaveVersion>, VersionError> {
        Ok(self.repo.versions(game)?)
    }

    /// Copies `locations` of `game` into a new version unless nothing changed.
    pub fn snapshot(
        &self,
        game: &Game,
        locations: &[PathBuf],
        reason: VersionReason,
    ) -> Result<Snapshot, VersionError> {
        let existing: Vec<PathBuf> = locations
            .iter()
            .filter(|l| std::fs::symlink_metadata(l).is_ok())
            .cloned()
            .collect();
        if existing.is_empty() {
            return Ok(Snapshot::NoSaves);
        }
        let fingerprint = archive::fingerprint(&existing);
        let versions = self.repo.versions(&game.id)?;
        if versions
            .first()
            .is_some_and(|v| v.fingerprint == fingerprint && v.locations == existing)
        {
            return Ok(Snapshot::Unchanged);
        }
        let size = archive::total_size(&existing);
        if size > self.max_bytes {
            return Ok(Snapshot::TooBig(size));
        }
        let now = self.clock.now();
        let millis = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let file = format!("{millis}-{}.tar.gz", reason.as_str());
        let dir = self.folder(&game.id);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(&file);
        archive::pack(&existing, &path)?;
        let mut version = SaveVersion {
            id: 0,
            game: game.id.clone(),
            created_at: now,
            reason,
            file,
            size: std::fs::metadata(&path).map_or(0, |m| m.len()),
            fingerprint,
            locations: existing,
        };
        version.id = match self.repo.add_version(&version) {
            Ok(id) => id,
            Err(err) => {
                let _ = std::fs::remove_file(&path);
                return Err(err.into());
            }
        };
        write_info(&path, &version);
        tracing::info!(game = %game.id, reason = reason.as_str(), size = version.size, "save version made");
        self.prune(&game.id);
        Ok(Snapshot::Created(version))
    }

    /// Puts `version` back after versioning the current state of `current` (the game's save
    /// locations now). Returns that safety version, if one was needed.
    pub fn restore(
        &self,
        game: &Game,
        version: &SaveVersion,
        current: &[PathBuf],
    ) -> Result<Snapshot, VersionError> {
        let archive = self.archive(version);
        if !archive.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("{} is missing", archive.display()),
            )
            .into());
        }
        // Save what is there now, so the restore can be undone; the limit does not apply.
        let mut all: Vec<PathBuf> = current.to_vec();
        for l in &version.locations {
            if !all.contains(l) {
                all.push(l.clone());
            }
        }
        let backup = Versioner {
            max_bytes: u64::MAX,
            keep: self.keep + 1,
            repo: Arc::clone(&self.repo),
            dir: self.dir.clone(),
            clock: Arc::clone(&self.clock),
        }
        .snapshot(game, &all, VersionReason::BeforeRestore)?;
        archive::unpack(&archive, &version.locations)?;
        tracing::info!(game = %game.id, version = version.id, "save version restored");
        Ok(backup)
    }

    /// Removes a version and its archive.
    pub fn delete(&self, version: &SaveVersion) -> Result<(), VersionError> {
        self.repo.delete_version(version.id)?;
        let archive = self.archive(version);
        remove_file(&archive);
        remove_file(&info::path_of(&archive));
        Ok(())
    }

    /// Deletes the versions beyond `keep` (oldest first).
    fn prune(&self, game: &GameId) {
        let versions = match self.repo.versions(game) {
            Ok(v) => v,
            Err(err) => {
                tracing::warn!(%err, "cannot list save versions to prune");
                return;
            }
        };
        for old in to_prune(&versions, self.keep) {
            if let Err(err) = self.delete(old) {
                tracing::warn!(%err, version = old.id, "cannot delete an old save version");
            }
        }
    }
}

/// Writes the description of an archive (a missing one only prevents importing it later).
fn write_info(archive: &Path, version: &SaveVersion) {
    let path = info::path_of(archive);
    if let Err(err) = std::fs::write(&path, info::render(version)) {
        tracing::warn!(%err, path = %path.display(), "cannot write a save version description");
    }
}

fn remove_file(path: &Path) {
    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%err, path = %path.display(), "cannot remove a save archive");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::SourceId;
    use lico_core::testing::{FixedClock, MemoryRepos};
    use std::fs;
    use std::time::Duration;

    struct Setup {
        _dir: tempfile::TempDir,
        save: PathBuf,
        clock: Arc<FixedClock>,
        versioner: Versioner,
        game: Game,
    }

    fn setup(keep: usize) -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("game/save.dat");
        fs::create_dir_all(save.parent().unwrap()).unwrap();
        fs::write(&save, "v1").unwrap();
        let clock = Arc::new(FixedClock::at(1000));
        let versioner = Versioner {
            repo: Arc::new(MemoryRepos::default()),
            dir: dir.path().join("versions"),
            keep,
            max_bytes: 1000,
            clock: clock.clone(),
        };
        Setup {
            save,
            clock,
            versioner,
            game: Game::new(SourceId::NATIVE, "my-game", "My Game"),
            _dir: dir,
        }
    }

    fn write(s: &Setup, text: &str) {
        fs::write(&s.save, text).unwrap();
        s.clock.advance(Duration::from_secs(60));
    }

    fn created(snapshot: Snapshot) -> SaveVersion {
        match snapshot {
            Snapshot::Created(v) => v,
            other => panic!("expected a version, got {other:?}"),
        }
    }

    #[test]
    fn snapshots_skip_unchanged_and_keep_the_newest() {
        let s = setup(2);
        let locations = [s.save.clone()];
        let v = &s.versioner;
        let first = created(
            v.snapshot(&s.game, &locations, VersionReason::BeforeGame)
                .unwrap(),
        );
        assert!(v.archive(&first).is_file());
        assert_eq!(
            v.snapshot(&s.game, &locations, VersionReason::AfterGame)
                .unwrap(),
            Snapshot::Unchanged
        );
        write(&s, "v2");
        created(
            v.snapshot(&s.game, &locations, VersionReason::AfterGame)
                .unwrap(),
        );
        write(&s, "v3");
        created(
            v.snapshot(&s.game, &locations, VersionReason::AfterGame)
                .unwrap(),
        );
        // Only 2 kept: the first one and its archive are gone.
        let all = v.versions(&s.game.id).unwrap();
        assert_eq!(all.len(), 2);
        assert!(!v.archive(&first).exists());
        assert!(all.iter().all(|x| v.archive(x).is_file()));
    }

    #[test]
    fn nothing_to_save_or_too_big() {
        let s = setup(5);
        let v = &s.versioner;
        let missing = [s.save.with_file_name("nope")];
        assert_eq!(
            v.snapshot(&s.game, &missing, VersionReason::Manual)
                .unwrap(),
            Snapshot::NoSaves
        );
        fs::write(&s.save, vec![b'x'; 2000]).unwrap();
        assert_eq!(
            v.snapshot(
                &s.game,
                std::slice::from_ref(&s.save),
                VersionReason::Manual
            )
            .unwrap(),
            Snapshot::TooBig(2000)
        );
    }

    #[test]
    fn restore_backs_up_the_current_state_first() {
        let s = setup(10);
        let locations = [s.save.clone()];
        let v = &s.versioner;
        let old = created(
            v.snapshot(&s.game, &locations, VersionReason::AfterGame)
                .unwrap(),
        );
        write(&s, "newer progress");
        let backup = created(v.restore(&s.game, &old, &locations).unwrap());
        assert_eq!(backup.reason, VersionReason::BeforeRestore);
        assert_eq!(fs::read_to_string(&s.save).unwrap(), "v1");
        // Undo: restoring the backup brings the newer progress back.
        s.clock.advance(Duration::from_secs(60));
        v.restore(&s.game, &backup, &locations).unwrap();
        assert_eq!(fs::read_to_string(&s.save).unwrap(), "newer progress");
        // A deleted version cannot be restored.
        v.delete(&old).unwrap();
        assert!(v.restore(&s.game, &old, &locations).is_err());
        assert_eq!(fs::read_to_string(&s.save).unwrap(), "newer progress");
    }
}
