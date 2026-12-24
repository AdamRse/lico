//! Games kept on the NAS as archives (`games/*.7z`, `.zip`, `.tar.*`): downloaded next to the
//! games (resumed if interrupted), unpacked, and added to the library (`ArchiveInstaller`). The
//! game remembers the size and date of its archive, which tells when the NAS has a newer one;
//! updating then replaces its files, but not the ones changed since (saves, settings).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use lico_core::model::native::attr;
use lico_core::model::{Age, Comparison, Game, InstalledGame, ItemKind, LibraryItem, age, text};
use lico_core::services::{
    ArchiveGame, ArchiveTools, RemoteEntry, RemoteError, RemoteProblem, RemoteResult,
    TransferOptions, TransferProgress,
};

use super::archive_installer::ArchiveInstaller;
use super::{GAMES, LibrarySync, Transferred, folder_name, local_err, name_of, unpack};

/// Folder (in the games folder, so on the same disk) of downloads and unpacked files.
const WORK: &str = ".lico-download";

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
        let result = self.install_archive(item, &archive);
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

    fn install_archive(&self, item: &LibraryItem, archive: &Path) -> RemoteResult<InstalledGame> {
        let content = unpack::unpack(
            self.runner.as_ref(),
            archive,
            &self.games_dir.join(WORK).join("unpacked"),
        )?;
        let folder = item
            .local
            .clone()
            .unwrap_or_else(|| self.free_folder(&item.name));
        let runner = (self.windows_runner)();
        let installer = ArchiveInstaller {
            games: self.games.clone(),
            runner: self.runner.clone(),
        };
        installer.add(&ArchiveGame {
            content: &content,
            archive,
            title: &item.name,
            folder: &folder,
            runner: runner.as_ref(),
            game: None,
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
