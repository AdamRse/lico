//! Games kept on the NAS as archives (`games/*.7z`, `.zip`, `.tar.*`): downloaded next to the
//! games (resumed if interrupted), unpacked, and added to the library as store-less games. The
//! game remembers the size and date of its archive, which tells when the NAS has a newer one;
//! updating then replaces its files, but not the ones changed since (saves, settings).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use lico_core::model::native::attr;
use lico_core::model::programs::start_with;
use lico_core::model::{
    Age, Comparison, Game, InstalledGame, ItemKind, LibraryItem, NativeGame, SourceId, age, text,
};
use lico_core::services::{
    RemoteEntry, RemoteError, RemoteProblem, RemoteResult, TransferOptions, TransferProgress,
};

use super::{GAMES, LibrarySync, Transferred, folder_name, local_err, name_of, programs, unpack};

/// Folder (in the games folder, so on the same disk) of downloads and unpacked files.
const WORK: &str = ".lico-download";

fn secs(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Size and date of the archive `game` was installed from.
fn installed_stamp(game: &Game) -> Option<(u64, SystemTime)> {
    let number = |key| game.attribute(key)?.parse::<u64>().ok();
    let date = SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(number(attr::NAS_DATE)?))?;
    Some((number(attr::NAS_SIZE)?, date))
}

impl LibrarySync {
    /// Archives among the `entries` of the NAS games folder.
    pub(super) fn archive_items(
        &self,
        entries: &[RemoteEntry],
        games: &[Game],
    ) -> Vec<LibraryItem> {
        let archives = entries.iter().filter(|e| !e.is_dir);
        archives
            .filter_map(|entry| {
                let title = unpack::title(&entry.name)?;
                let game = games
                    .iter()
                    .find(|g| g.attribute(attr::NAS_ARCHIVE) == Some(&entry.name));
                let local = game
                    .and_then(|g| g.attribute(attr::NAS_FOLDER))
                    .map(PathBuf::from)
                    .filter(|dir| dir.is_dir());
                let mut changes = Comparison::default();
                let known = game.and_then(installed_stamp);
                if known.is_none_or(|k| age((entry.size, entry.modified), k) == Age::Newer) {
                    changes.nas_newer = 1;
                }
                Some(LibraryItem {
                    kind: ItemKind::Archive,
                    // The game's, once installed: it is not listed twice.
                    key: game.map_or_else(|| entry.name.clone(), |g| g.id.to_string()),
                    name: game.map_or(title, |g| g.title.clone()),
                    local,
                    target: None,
                    remote: self.root.join(GAMES).join(&entry.name),
                    on_nas: true,
                    changes,
                    no_emulator: false,
                })
            })
            .collect()
    }

    /// Downloads and installs the archive of `item`, or updates the game made from it.
    pub(super) fn install(
        &self,
        item: &LibraryItem,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<Transferred> {
        let work = self.games_dir.join(WORK);
        let name = name_of(&item.remote);
        let archive = work.join(&name);
        let known = self.fetch_one(item, &archive, TransferOptions { dry_run: true }, progress)?;
        if options.dry_run || known.files == 0 {
            return Ok(known.into());
        }
        // Known before a long download.
        unpack::check_program(self.runner.as_ref(), &name)?;
        // The archive and its content are both on the disk for a while.
        self.check_space(known.bytes.saturating_mul(2))?;
        let report = self.fetch_one(item, &archive, options, progress)?;
        let result = self.install_archive(item, &name, &archive);
        // A broken download must not be kept for the next try.
        let _ = std::fs::remove_dir_all(&work);
        Ok(Transferred {
            report,
            installed: Some(result?),
        })
    }

    fn check_space(&self, needed: u64) -> RemoteResult<()> {
        let dir = &self.games_dir;
        std::fs::create_dir_all(dir).map_err(|e| local_err(dir, e))?;
        // Not knowing is no reason to refuse.
        let Ok(disk) = rustix::fs::statvfs(dir) else {
            return Ok(());
        };
        if disk.f_bavail.saturating_mul(disk.f_frsize) < needed {
            return Err(RemoteError::new(
                RemoteProblem::NoSpace,
                dir.display().to_string(),
            ));
        }
        Ok(())
    }

    fn install_archive(
        &self,
        item: &LibraryItem,
        name: &str,
        archive: &Path,
    ) -> RemoteResult<InstalledGame> {
        let meta = std::fs::metadata(archive).map_err(|e| local_err(archive, e))?;
        let date = meta.modified().map_err(|e| local_err(archive, e))?;
        let games = self
            .games
            .games()
            .map_err(|e| local_err(Path::new("library"), e))?;
        let known = games
            .iter()
            .find(|g| g.attribute(attr::NAS_ARCHIVE) == Some(name));
        let content = unpack::unpack(
            self.runner.as_ref(),
            archive,
            &self.games_dir.join(WORK).join("unpacked"),
        )?;
        let folder = item
            .local
            .clone()
            .unwrap_or_else(|| self.free_folder(&item.name));
        unpack::merge(&content, &folder).map_err(|e| local_err(&folder, e))?;

        let programs = programs::find(&folder, &item.name).map_err(|e| local_err(&folder, e))?;
        let mut game = known.cloned().unwrap_or_else(|| {
            let id = text::unique_id(&folder_name(&item.name), |id| {
                !games
                    .iter()
                    .any(|g| g.source == SourceId::NATIVE && g.external_id == id)
            });
            Game::new(SourceId::NATIVE, &id, &item.name)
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
            start_with(
                &mut game,
                &folder,
                program,
                (self.windows_runner)().as_ref(),
            );
        }
        game.installed = true;
        game.install_dir = Some(folder.clone());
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
            .map_err(|e| local_err(&folder, e))?;
        tracing::info!(game = %game.id, folder = %folder.display(), "game installed from the NAS");
        Ok(InstalledGame {
            game: game.id,
            programs,
            chosen,
        })
    }

    /// A new folder for the game `title`.
    fn free_folder(&self, title: &str) -> PathBuf {
        let name = text::unique_id(&folder_name(title), |name| {
            !self.games_dir.join(name).exists()
        });
        self.games_dir.join(name)
    }
}
