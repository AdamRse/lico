//! `ArchiveInstaller` (implements `ArchiveTools`): how archives of games are opened with the
//! programs of this PC, and how their unpacked files become a store-less game, or update it.
//! The game remembers the name, size and date of its archive, so that the same file on the NAS
//! is known to be this game. Used for the archives of the NAS and for those of this PC.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use lico_core::model::native::attr;
use lico_core::model::programs::start_with;
use lico_core::model::{Game, InstalledGame, NativeGame, SourceId, text};
use lico_core::services::{
    ArchiveGame, ArchiveTools, GameRepository, RemoteError, RemoteProblem, RemoteResult,
};

use super::{folder_name, local_err, name_of, programs, unpack};
use crate::runner::CommandRunner;

/// Opens archives and adds their games to the library.
pub struct ArchiveInstaller {
    pub games: Arc<dyn GameRepository>,
    /// Looks for the programs unpacking archives.
    pub runner: Arc<dyn CommandRunner>,
}

fn secs(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl ArchiveTools for ArchiveInstaller {
    fn title(&self, name: &str) -> Option<String> {
        unpack::title(name)
    }

    fn command(&self, archive: &Path, dir: &Path) -> RemoteResult<(String, Vec<String>)> {
        unpack::command(self.runner.as_ref(), archive, dir)
    }

    fn content(&self, dir: &Path) -> RemoteResult<PathBuf> {
        unpack::checked_content(dir)
    }

    fn add(&self, new: &ArchiveGame) -> RemoteResult<InstalledGame> {
        let (archive, folder) = (new.archive, new.folder);
        let name = name_of(archive);
        let name = name.as_str();
        let games = self
            .games
            .games()
            .map_err(|e| local_err(Path::new("library"), e))?;
        // An archive with another name may be a newer version of the game in this folder.
        let place = folder.to_string_lossy();
        let is = |key, value: &str| games.iter().find(|g| g.attribute(key) == Some(value));
        let known = match new.game {
            Some(id) => games.iter().find(|g| g.id == *id),
            None => is(attr::NAS_ARCHIVE, name).or_else(|| is(attr::NAS_FOLDER, &place)),
        };
        let meta = std::fs::metadata(archive).map_err(|e| local_err(archive, e))?;
        let date = meta.modified().map_err(|e| local_err(archive, e))?;
        unpack::merge(new.content, folder).map_err(|e| local_err(folder, e))?;

        let programs = programs::find(folder, new.title).map_err(|e| local_err(folder, e))?;
        let mut game = known.cloned().unwrap_or_else(|| {
            let id = text::unique_id(&folder_name(new.title), |id| {
                !games
                    .iter()
                    .any(|g| g.source == SourceId::NATIVE && g.external_id == id)
            });
            Game::new(SourceId::NATIVE, &id, new.title)
        });
        // An update keeps what the user chose, while it is still there.
        let current = NativeGame::from_game(&game).command;
        let kept = programs
            .iter()
            .position(|p| folder.join(p) == Path::new(&current));
        let chosen = kept.unwrap_or(0);
        let Some(program) = programs.get(chosen) else {
            let detail = folder.display().to_string();
            return Err(RemoteError::new(RemoteProblem::NoProgram, detail));
        };
        let path = folder.join(program);
        programs::allow_run(&path).map_err(|e| local_err(&path, e))?;
        if kept.is_none() {
            start_with(&mut game, folder, program, new.runner);
        }
        game.installed = true;
        game.install_dir = Some(folder.to_owned());
        for (key, value) in [
            (attr::NAS_ARCHIVE, name.to_owned()),
            (attr::NAS_SIZE, meta.len().to_string()),
            (attr::NAS_DATE, secs(date).to_string()),
            (attr::NAS_FOLDER, folder.to_string_lossy().into_owned()),
        ] {
            game.attributes.insert(key.to_owned(), value);
        }
        self.games
            .upsert_game(&game)
            .map_err(|e| local_err(folder, e))?;
        tracing::info!(game = %game.id, folder = %folder.display(), "game installed from an archive");
        Ok(InstalledGame {
            game: game.id,
            programs,
            chosen,
        })
    }

    fn programs(&self, folder: &Path, title: &str) -> Vec<PathBuf> {
        programs::find(folder, title).unwrap_or_else(|err| {
            tracing::warn!(folder = %folder.display(), %err, "cannot look for programs");
            Vec::new()
        })
    }
}
