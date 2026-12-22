//! Versions folder ↔ database: `describe` writes the description of every archive that lacks
//! one (versions made before descriptions existed) and removes orphan ones, so the folder sent
//! to the NAS is self-describing; `import` lists archives found in the folder (copied back from
//! the NAS) that the database does not know yet.

use std::collections::BTreeSet;

use lico_core::model::{Game, GameId};

use super::{VersionError, Versioner, info, remove_file, write_info};

impl Versioner {
    /// Makes the game's folder self-describing (descriptions written/removed as needed).
    pub fn describe(&self, game: &GameId) -> Result<(), VersionError> {
        let dir = self.folder(game);
        let versions = self.repo.versions(game)?;
        for v in &versions {
            let archive = dir.join(&v.file);
            if archive.is_file() && !info::path_of(&archive).is_file() {
                write_info(&archive, v);
            }
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(archive) = name.strip_suffix(info::SUFFIX)
                && !dir.join(archive).is_file()
            {
                remove_file(&entry.path());
            }
        }
        Ok(())
    }

    /// Adds the described archives of the game's folder the database does not list yet, then
    /// applies the retention. Returns how many were added.
    pub fn import(&self, game: &Game) -> Result<usize, VersionError> {
        let dir = self.folder(&game.id);
        let known: BTreeSet<String> = self
            .repo
            .versions(&game.id)?
            .into_iter()
            .map(|v| v.file)
            .collect();
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Ok(0);
        };
        let mut added = 0;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(info::SUFFIX) {
                continue;
            }
            let Some(version) = std::fs::read_to_string(entry.path())
                .ok()
                .and_then(|t| info::parse(&t))
            else {
                continue;
            };
            // Only this game's archives, present and unknown; never a path outside the folder.
            if version.game != game.id
                || known.contains(&version.file)
                || version.file.contains('/')
                || !dir.join(&version.file).is_file()
            {
                continue;
            }
            self.repo.add_version(&version)?;
            added += 1;
        }
        if added > 0 {
            tracing::info!(game = %game.id, added, "save versions imported");
            self.prune(&game.id);
        }
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::{SourceId, VersionReason};
    use lico_core::services::SaveVersions;
    use lico_core::testing::{FixedClock, MemoryRepos};
    use std::fs;
    use std::sync::Arc;
    use std::time::Duration;

    fn versioner(
        dir: &std::path::Path,
        repo: Arc<MemoryRepos>,
        clock: Arc<FixedClock>,
    ) -> Versioner {
        Versioner {
            repo,
            dir: dir.join("versions"),
            keep: 10,
            max_bytes: 1 << 20,
            clock,
        }
    }

    #[test]
    fn folders_copied_back_are_imported() {
        let tmp = tempfile::tempdir().unwrap();
        let save = tmp.path().join("save.dat");
        fs::write(&save, "one").unwrap();
        let game = Game::new(SourceId::NATIVE, "g", "G");
        let clock = Arc::new(FixedClock::at(100));
        let old_repo = Arc::new(MemoryRepos::default());
        let old = versioner(tmp.path(), old_repo.clone(), clock.clone());
        old.snapshot(&game, std::slice::from_ref(&save), VersionReason::AfterGame)
            .unwrap();
        clock.advance(Duration::from_secs(60));
        fs::write(&save, "two").unwrap();
        old.snapshot(&game, std::slice::from_ref(&save), VersionReason::AfterGame)
            .unwrap();
        let folder = old.folder(&game.id);
        let infos = fs::read_dir(&folder)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".info")
            })
            .count();
        assert_eq!(infos, 2);

        // A reinstalled PC: empty database, same folder copied back.
        let new_repo = Arc::new(MemoryRepos::default());
        let new = versioner(tmp.path(), new_repo.clone(), clock.clone());
        assert_eq!(new.import(&game).unwrap(), 2);
        assert_eq!(new.import(&game).unwrap(), 0, "known archives are skipped");
        let versions = new_repo.versions(&game.id).unwrap();
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].locations, std::slice::from_ref(&save));
        new.restore(&game, &versions[1], std::slice::from_ref(&save))
            .unwrap();
        assert_eq!(fs::read_to_string(&save).unwrap(), "one");
        let other = Game::new(SourceId::NATIVE, "other", "O");
        assert_eq!(new.import(&other).unwrap(), 0);
    }

    #[test]
    fn describe_fills_gaps_and_removes_orphans() {
        let tmp = tempfile::tempdir().unwrap();
        let save = tmp.path().join("save.dat");
        fs::write(&save, "one").unwrap();
        let game = Game::new(SourceId::NATIVE, "g", "G");
        let repo = Arc::new(MemoryRepos::default());
        let v = versioner(tmp.path(), repo.clone(), Arc::new(FixedClock::at(100)));
        v.snapshot(&game, std::slice::from_ref(&save), VersionReason::Manual)
            .unwrap();
        let version = repo.versions(&game.id).unwrap().remove(0);
        let archive = v.archive(&version);
        fs::remove_file(info::path_of(&archive)).unwrap();
        fs::write(v.folder(&game.id).join("9-gone.tar.gz.info"), "x").unwrap();
        v.describe(&game.id).unwrap();
        assert!(info::path_of(&archive).is_file());
        assert!(!v.folder(&game.id).join("9-gone.tar.gz.info").exists());
        v.delete(&version).unwrap();
        assert_eq!(fs::read_dir(v.folder(&game.id)).unwrap().count(), 0);
    }
}
