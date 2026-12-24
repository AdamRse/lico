//! `LibrarySync`: what is copied to/from lico's folder on the NAS on demand — store-less games
//! (`games/<id>/` + description in `games/.lico-info/`), archives of games (`games/*.7z`…, see
//! `archives`), GOG's installers (`installers/<game>/`, see `installers`), ROM folders (`roms/<console>/`), emulators (`emulators/apps/`, see `apps`),
//! emulator profiles and BIOS folders. `items` (own file) lists them, here and on the NAS;
//! `transfer` sends or fetches one (dry run for a preview).

mod apps;
mod archive_installer;
mod archives;
mod game_info;
mod installers;
mod items;
mod programs;
mod unpack;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lico_core::model::{
    DetectedRunner, Direction, EmulatorProfile, Game, InstalledGame, ItemKind, LibraryItem,
    NativeGame, text,
};
use lico_core::services::{
    EmulatorProfiles, GameRepository, RemoteError, RemoteProblem, RemoteResult, RemoteStorage,
    TransferOptions, TransferProgress, TransferReport,
};

use crate::runner::CommandRunner;
pub use apps::app_program;
pub use archive_installer::ArchiveInstaller;
pub use game_info::GameInfo;

pub(crate) const GAMES: &str = "games";
/// GOG's installers, one folder per game.
pub(crate) const INSTALLERS: &str = "installers";
const INFOS: &str = "games/.lico-info";
const ROMS: &str = "roms";
const EMULATORS: &str = "emulators";
const APPS: &str = "emulators/apps";
const PROFILES: &str = "emulators/profiles";
const BIOS: &str = "emulators/bios";

/// Tells whether the emulator of a profile is installed on this PC.
pub type IsInstalled = Arc<dyn Fn(&EmulatorProfile) -> bool + Send + Sync>;
/// What runs Windows games installed from an archive (`None` = nothing found).
pub type WindowsRunner = Arc<dyn Fn() -> Option<DetectedRunner> + Send + Sync>;

/// lico's folder on the NAS, saves apart.
pub struct LibrarySync {
    pub remote: Arc<dyn RemoteStorage>,
    /// lico's folder on the NAS.
    pub root: PathBuf,
    pub games: Arc<dyn GameRepository>,
    pub profiles: Arc<dyn EmulatorProfiles>,
    /// lico's emulator profiles folder.
    pub profiles_dir: PathBuf,
    /// Ready-made profiles: they name consoles no profile plays yet, and their ROM folder.
    pub templates: Vec<EmulatorProfile>,
    /// Where the emulators of the NAS are put.
    pub apps_dir: PathBuf,
    pub installed: IsInstalled,
    /// Where NAS games new to this PC are put.
    pub games_dir: PathBuf,
    pub windows_runner: WindowsRunner,
    /// Runs the programs unpacking archives.
    pub runner: Arc<dyn CommandRunner>,
    /// Scratch folder for game descriptions (cache).
    pub scratch: PathBuf,
    pub home: Option<PathBuf>,
}

fn local_err(path: &Path, err: impl std::fmt::Display) -> RemoteError {
    RemoteError::new(RemoteProblem::Local, format!("{}: {err}", path.display()))
}

/// Folder name of a key on the NAS (never empty, no `/`).
pub(crate) fn folder_name(key: &str) -> String {
    let slug = text::slug(key);
    if slug.is_empty() { "item".into() } else { slug }
}

/// The title of a game from its archive's name; `None` = not an archive.
pub(crate) fn archive_title(name: &str) -> Option<String> {
    unpack::title(name)
}

/// Last part of a path, as text.
fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What a transfer did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transferred {
    pub report: TransferReport,
    /// The game added or updated by the copy of an archive.
    pub installed: Option<InstalledGame>,
}

impl From<TransferReport> for Transferred {
    fn from(report: TransferReport) -> Self {
        Self {
            report,
            installed: None,
        }
    }
}

impl LibrarySync {
    fn expand(&self, path: &str) -> PathBuf {
        text::expand_home(path.trim(), self.home.as_deref())
    }

    /// Checks lico's folder can be written, and creates its folders so the user sees where to
    /// put games, ROMs and emulators.
    pub fn prepare(&self) -> RemoteResult<()> {
        self.remote.check(&self.root)?;
        let names = |dir: &Path| -> RemoteResult<Vec<String>> {
            let entries = self.remote.list(dir)?;
            Ok(entries.into_iter().map(|e| e.name).collect())
        };
        let mut found = names(&self.root)?;
        if found.iter().any(|n| n == EMULATORS) {
            let inside = names(&self.root.join(EMULATORS))?;
            found.extend(inside.iter().map(|n| format!("{EMULATORS}/{n}")));
        }
        for dir in [GAMES, INSTALLERS, ROMS, APPS, BIOS] {
            if !found.iter().any(|n| n == dir) {
                self.remote.check(&self.root.join(dir))?;
            }
        }
        Ok(())
    }

    /// Files folder of a store-less game: its working folder, else its executable's folder.
    fn game_folder(&self, game: &Game) -> Option<PathBuf> {
        let native = NativeGame::from_game(game);
        native
            .working_dir
            .filter(|d| !d.trim().is_empty())
            .map(|d| self.expand(&d))
            .or_else(|| game.install_dir.clone())
            .filter(|p| p.is_absolute())
    }

    /// Sends or fetches `item` (dry run = only what would be copied).
    pub fn transfer(
        &self,
        item: &LibraryItem,
        direction: Direction,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<Transferred> {
        match (direction, item.kind) {
            (Direction::Send, _) => self.send(item, options, progress).map(Into::into),
            (Direction::Fetch, ItemKind::Archive) => self.install(item, options, progress),
            (Direction::Fetch, ItemKind::App) => {
                self.fetch_app(item, options, progress).map(Into::into)
            }
            (Direction::Fetch, _) => self.fetch(item, options, progress).map(Into::into),
        }
    }

    fn send(
        &self,
        item: &LibraryItem,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        let local = item
            .local
            .as_deref()
            .filter(|_| item.can_send())
            .ok_or_else(|| {
                let detail = format!("{} cannot be sent from this PC", item.name);
                RemoteError::new(RemoteProblem::Local, detail)
            })?;
        let report = self.remote.push(local, &item.remote, options, progress)?;
        if item.kind == ItemKind::Game && !options.dry_run {
            self.send_description(item, local)?;
        }
        Ok(report)
    }

    fn fetch(
        &self,
        item: &LibraryItem,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        let target = match item.local.as_ref().or(item.target.as_ref()) {
            Some(dir) => dir.clone(),
            None => self.games_dir.join(name_of(&item.remote)),
        };
        let report = self.remote.pull(&item.remote, &target, options, progress)?;
        if item.kind == ItemKind::Game && item.local.is_none() && !options.dry_run {
            self.add_fetched_game(item, &target)?;
        }
        Ok(report)
    }

    fn send_description(&self, item: &LibraryItem, folder: &Path) -> RemoteResult<()> {
        let mut game = lico_core::model::GameId::parse(&item.key)
            .and_then(|id| self.games.game(&id).ok().flatten())
            .ok_or_else(|| {
                RemoteError::new(RemoteProblem::Local, format!("{} is unknown", item.key))
            })?;
        // `~/` paths are written out, so they can be moved to the new folder when fetched.
        for value in game.attributes.values_mut() {
            if value.starts_with("~/") {
                *value = self.expand(value).to_string_lossy().into_owned();
            }
        }
        let out = self.scratch.join("send-info");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).map_err(|e| local_err(&out, e))?;
        let file = out.join(format!("{}.info", name_of(&item.remote)));
        std::fs::write(&file, GameInfo::of(&game, folder).render())
            .map_err(|e| local_err(&file, e))?;
        self.remote.push(
            &out,
            &self.root.join(INFOS),
            TransferOptions::default(),
            &mut |_| {},
        )?;
        Ok(())
    }

    fn add_fetched_game(&self, item: &LibraryItem, folder: &Path) -> RemoteResult<()> {
        let info = self
            .remote_games()?
            .into_iter()
            .find(|i| i.id.as_str() == item.key)
            .ok_or_else(|| {
                RemoteError::new(
                    RemoteProblem::Failed,
                    format!("no description for {}", item.key),
                )
            })?;
        let game = info.game_in(folder);
        self.games
            .upsert_game(&game)
            .map_err(|e| local_err(folder, e))?;
        tracing::info!(game = %game.id, folder = %folder.display(), "store-less game fetched from the NAS");
        Ok(())
    }
}

#[cfg(test)]
mod tests;
