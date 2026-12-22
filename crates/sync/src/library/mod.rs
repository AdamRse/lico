//! `LibrarySync`: what is copied to/from the NAS's shared folder on demand — store-less games
//! (`games/<id>/` + description in `games/.lico-info/`), ROM folders of the emulator profiles
//! (`roms/<platform>/`), lico's emulator profiles (`emulators/profiles/`) and BIOS folders
//! (`emulators/bios/<profile>/`). `items` lists them (here and on the NAS), `transfer` sends or
//! fetches one (dry run for a preview). A store-less game fetched from the NAS is added back.

mod game_info;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lico_core::model::{Game, NativeGame, SourceId, text};
use lico_core::services::{
    EmulatorProfiles, GameRepository, RemoteError, RemoteProblem, RemoteResult, RemoteStorage,
    TransferOptions, TransferProgress, TransferReport,
};

pub use game_info::GameInfo;

const GAMES: &str = "games";
const INFOS: &str = "games/.lico-info";
const ROMS: &str = "roms";
const PROFILES: &str = "emulators/profiles";
const BIOS: &str = "emulators/bios";

/// What kind of thing an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemKind {
    Game,
    Roms,
    Profiles,
    Bios,
}

/// Something that can be copied to/from the NAS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryItem {
    pub kind: ItemKind,
    /// Game id, profile id, platform key, or empty for the profiles folder.
    pub key: String,
    /// Shown name (game title, platform, emulator).
    pub name: String,
    /// Folder on this PC; `None` = a NAS game not on this PC yet.
    pub local: Option<PathBuf>,
    /// Folder on the NAS.
    pub remote: PathBuf,
    /// The NAS already has this folder.
    pub on_nas: bool,
}

/// Copy direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// This PC → NAS.
    Send,
    /// NAS → this PC.
    Fetch,
}

/// The NAS shared folder.
pub struct LibrarySync {
    pub remote: Arc<dyn RemoteStorage>,
    /// Shared folder on the NAS.
    pub root: PathBuf,
    pub games: Arc<dyn GameRepository>,
    pub profiles: Arc<dyn EmulatorProfiles>,
    /// lico's emulator profiles folder.
    pub profiles_dir: PathBuf,
    /// Where NAS games new to this PC are put.
    pub games_dir: PathBuf,
    /// Scratch folder for game descriptions (cache).
    pub scratch: PathBuf,
    pub home: Option<PathBuf>,
}

fn local_err(path: &Path, err: impl std::fmt::Display) -> RemoteError {
    RemoteError::new(RemoteProblem::Local, format!("{}: {err}", path.display()))
}

/// Folder name of a key on the NAS (never empty, no `/`).
fn folder_name(key: &str) -> String {
    let slug = text::slug(key);
    if slug.is_empty() { "item".into() } else { slug }
}

impl LibrarySync {
    fn expand(&self, path: &str) -> PathBuf {
        text::expand_home(path.trim(), self.home.as_deref())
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

    /// NAS folder names under `dir` (missing = none).
    fn remote_names(&self, dir: &str) -> RemoteResult<BTreeSet<String>> {
        Ok(self
            .remote
            .list(&self.root.join(dir))?
            .into_iter()
            .filter(|e| e.is_dir)
            .map(|e| e.name)
            .collect())
    }

    /// Descriptions of the NAS games, read from a fresh copy in the scratch folder.
    fn remote_games(&self) -> RemoteResult<Vec<GameInfo>> {
        let dir = self.scratch.join("game-info");
        let _ = std::fs::remove_dir_all(&dir);
        self.remote.pull(
            &self.root.join(INFOS),
            &dir,
            TransferOptions::default(),
            &mut |_| {},
        )?;
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        Ok(entries
            .flatten()
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|t| GameInfo::parse(&t))
            .collect())
    }

    /// Everything that can be copied, here and on the NAS (sorted by kind, then name).
    pub fn items(&self) -> RemoteResult<Vec<LibraryItem>> {
        let games_on_nas = self.remote_names(GAMES)?;
        let roms_on_nas = self.remote_names(ROMS)?;
        let bios_on_nas = self.remote_names(BIOS)?;
        let profiles_on_nas = !self.remote.list(&self.root.join(PROFILES))?.is_empty();
        let mut items = Vec::new();
        let local_games: Vec<Game> = self
            .games
            .games()
            .map_err(|e| local_err(Path::new("library"), e))?
            .into_iter()
            .filter(|g| g.source == SourceId::NATIVE)
            .collect();
        for game in &local_games {
            let name = folder_name(&game.external_id);
            items.push(LibraryItem {
                kind: ItemKind::Game,
                key: game.id.to_string(),
                name: game.title.clone(),
                local: self.game_folder(game),
                on_nas: games_on_nas.contains(&name),
                remote: self.root.join(GAMES).join(name),
            });
        }
        for info in self.remote_games()? {
            if local_games.iter().any(|g| g.id == info.id) {
                continue;
            }
            let external = info.id.as_str().split_once(':').map_or("", |(_, e)| e);
            let name = folder_name(external);
            if games_on_nas.contains(&name) {
                items.push(LibraryItem {
                    kind: ItemKind::Game,
                    key: info.id.to_string(),
                    name: info.title.clone(),
                    local: None,
                    on_nas: true,
                    remote: self.root.join(GAMES).join(name),
                });
            }
        }
        let profiles = self
            .profiles
            .load()
            .map_err(|e| local_err(&self.profiles_dir, e))?
            .profiles;
        let mut rom_dirs: Vec<PathBuf> = Vec::new();
        for p in &profiles {
            if let Some(dir) = p.roms_dir.as_deref().filter(|d| !d.trim().is_empty()) {
                let dir = self.expand(dir);
                if !rom_dirs.contains(&dir) {
                    rom_dirs.push(dir.clone());
                    let mut key = p.platform_key();
                    if items
                        .iter()
                        .any(|i| i.kind == ItemKind::Roms && i.key == key)
                    {
                        key = format!("{key}-{}", p.id);
                    }
                    let name = folder_name(&key);
                    items.push(LibraryItem {
                        kind: ItemKind::Roms,
                        name: p.platform_name().to_owned(),
                        local: Some(dir),
                        on_nas: roms_on_nas.contains(&name),
                        remote: self.root.join(ROMS).join(name),
                        key,
                    });
                }
            }
            if let Some(dir) = p.bios_dir.as_deref().filter(|d| !d.trim().is_empty()) {
                let name = folder_name(&p.id);
                items.push(LibraryItem {
                    kind: ItemKind::Bios,
                    key: p.id.clone(),
                    name: p.name.clone(),
                    local: Some(self.expand(dir)),
                    on_nas: bios_on_nas.contains(&name),
                    remote: self.root.join(BIOS).join(name),
                });
            }
        }
        items.push(LibraryItem {
            kind: ItemKind::Profiles,
            key: String::new(),
            name: String::new(),
            local: Some(self.profiles_dir.clone()),
            remote: self.root.join(PROFILES),
            on_nas: profiles_on_nas,
        });
        items.sort_by_key(|a| (a.kind, a.name.to_lowercase()));
        Ok(items)
    }

    /// Sends or fetches `item` (dry run = only what would be copied).
    pub fn transfer(
        &self,
        item: &LibraryItem,
        direction: Direction,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        match direction {
            Direction::Send => {
                let local = item.local.as_deref().ok_or_else(|| {
                    RemoteError::new(
                        RemoteProblem::Local,
                        format!("{} is not on this PC", item.name),
                    )
                })?;
                let report = self.remote.push(local, &item.remote, options, progress)?;
                if item.kind == ItemKind::Game && !options.dry_run {
                    self.send_description(item, local)?;
                }
                Ok(report)
            }
            Direction::Fetch => {
                let target = match &item.local {
                    Some(dir) => dir.clone(),
                    None => self.games_dir.join(
                        item.remote
                            .file_name()
                            .map(PathBuf::from)
                            .unwrap_or_default(),
                    ),
                };
                let report = self.remote.pull(&item.remote, &target, options, progress)?;
                if item.kind == ItemKind::Game && item.local.is_none() && !options.dry_run {
                    self.add_fetched_game(item, &target)?;
                }
                Ok(report)
            }
        }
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
        let name = item
            .remote
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_default();
        let file = out.join(name).with_extension("info");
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
