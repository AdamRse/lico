//! What can be copied (`LibrarySync::items`): the things of this PC, those of the NAS, and how
//! both copies compare (dates and sizes of their files). The user may also put files on the NAS
//! by hand: ROM folders are recognised by the name of the console or of the usual folder.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lico_core::model::{
    Comparison, EmulatorProfile, FileStamp, Game, ItemKind, LibraryItem, SourceId,
};
use lico_core::services::{RemoteResult, TransferOptions};

use super::{
    APPS, BIOS, GAMES, GameInfo, INFOS, LibrarySync, PROFILES, ROMS, folder_name, local_err,
    name_of,
};
use crate::local::stamps;

/// Files of the sub-folders of a NAS folder, by sub-folder.
type Folders = BTreeMap<String, Vec<FileStamp>>;

/// Splits the files of a folder by first sub-folder (files outside of any are left out).
pub(super) fn by_folder(files: Vec<FileStamp>) -> Folders {
    let mut folders = Folders::new();
    for file in files {
        let mut parts = file.path.components();
        let Some(first) = parts.next() else { continue };
        let rest = parts.as_path().to_owned();
        if rest.as_os_str().is_empty() {
            continue;
        }
        let name = first.as_os_str().to_string_lossy().into_owned();
        folders
            .entry(name)
            .or_default()
            .push(FileStamp { path: rest, ..file });
    }
    folders
}

/// A setting naming a folder, if set.
fn folder(setting: &Option<String>) -> Option<&str> {
    setting.as_deref().map(str::trim).filter(|d| !d.is_empty())
}

impl LibrarySync {
    /// Everything that can be copied, here and on the NAS (sorted by kind, then name).
    pub fn items(&self) -> RemoteResult<Vec<LibraryItem>> {
        let mut items = self.game_items()?;
        items.extend(self.installer_items()?);
        items.extend(self.app_items()?);
        items.extend(self.emulator_items()?);
        items.sort_by_key(|a| (a.kind, a.name.to_lowercase()));
        Ok(items)
    }

    /// An item whose copies are folders; `None` when neither side has any file.
    pub(super) fn folder_item(
        &self,
        kind: ItemKind,
        (key, name): (&str, &str),
        local: Option<PathBuf>,
        remote: PathBuf,
        there: &[FileStamp],
    ) -> RemoteResult<Option<LibraryItem>> {
        let here = match &local {
            Some(dir) => stamps(dir).map_err(|e| local_err(dir, e))?,
            None => Vec::new(),
        };
        if here.is_empty() && there.is_empty() {
            return Ok(None);
        }
        Ok(Some(LibraryItem {
            kind,
            key: key.to_owned(),
            name: name.to_owned(),
            local: local.clone().filter(|_| !here.is_empty()),
            target: local,
            remote: self.root.join(remote),
            on_nas: !there.is_empty(),
            changes: Comparison::of(&here, there),
            no_emulator: false,
        }))
    }

    /// Store-less games of this PC and of the NAS, then the archives.
    fn game_items(&self) -> RemoteResult<Vec<LibraryItem>> {
        let entries = self.remote.list(&self.root.join(GAMES))?;
        let folders: BTreeSet<&str> = entries
            .iter()
            .filter(|e| e.is_dir)
            .map(|e| e.name.as_str())
            .collect();
        let games: Vec<Game> = self
            .games
            .games()
            .map_err(|e| local_err(Path::new("library"), e))?
            .into_iter()
            .filter(|g| g.source == SourceId::NATIVE)
            .collect();
        let mut items = self.archive_items(&entries, &games);
        for game in &games {
            let name = folder_name(&game.external_id);
            let remote = Path::new(GAMES).join(&name);
            let on_nas = folders.contains(name.as_str());
            // Installed from an archive the NAS still has: already listed.
            if !on_nas && items.iter().any(|i| i.key == game.id.as_str()) {
                continue;
            }
            // Only the games on both sides are compared file by file.
            let there = if on_nas {
                self.remote.tree(&self.root.join(&remote))?
            } else {
                Vec::new()
            };
            let local = self.game_folder(game);
            let key = (game.id.as_str(), game.title.as_str());
            items.extend(self.folder_item(ItemKind::Game, key, local, remote, &there)?);
        }
        if folders.is_empty() {
            return Ok(items);
        }
        for info in self.remote_games()? {
            let external = info.id.as_str().split_once(':').map_or("", |(_, e)| e);
            let name = folder_name(external);
            if folders.contains(name.as_str()) && !games.iter().any(|g| g.id == info.id) {
                items.push(LibraryItem {
                    kind: ItemKind::Game,
                    key: info.id.to_string(),
                    name: info.title.clone(),
                    local: None,
                    target: None,
                    on_nas: true,
                    remote: self.root.join(GAMES).join(name),
                    changes: Comparison::default(),
                    no_emulator: false,
                });
            }
        }
        Ok(items)
    }

    /// Descriptions of the NAS games, read from a fresh copy in the scratch folder.
    pub(super) fn remote_games(&self) -> RemoteResult<Vec<GameInfo>> {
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

    /// Emulators of the NAS.
    fn app_items(&self) -> RemoteResult<Vec<LibraryItem>> {
        let entries = self.remote.list(&self.root.join(APPS))?;
        let mut items = Vec::new();
        for entry in entries {
            items.extend(self.app_item(&entry)?);
        }
        Ok(items)
    }

    /// ROM and BIOS folders, and the profiles.
    fn emulator_items(&self) -> RemoteResult<Vec<LibraryItem>> {
        let mut roms = by_folder(self.remote.tree(&self.root.join(ROMS))?);
        let mut bios = by_folder(self.remote.tree(&self.root.join(BIOS))?);
        let own = self.remote.tree(&self.root.join(PROFILES))?;
        let profiles = self
            .profiles
            .load()
            .map_err(|e| local_err(&self.profiles_dir, e))?
            .profiles;
        let mut items = Vec::new();
        let mut rom_dirs: Vec<PathBuf> = Vec::new();
        for p in &profiles {
            if let Some(dir) = folder(&p.roms_dir).map(|d| self.expand(d))
                && !rom_dirs.contains(&dir)
            {
                rom_dirs.push(dir.clone());
                let name = self.roms_name(p, &roms, &items);
                let there = roms.remove(&name).unwrap_or_default();
                let remote = Path::new(ROMS).join(&name);
                let key = (name.as_str(), p.platform_name());
                items.extend(self.folder_item(ItemKind::Roms, key, Some(dir), remote, &there)?);
            }
            if let Some(dir) = folder(&p.bios_dir) {
                let name = folder_name(&p.id);
                let there = bios.remove(&name).unwrap_or_default();
                let (key, remote) = (
                    (p.id.as_str(), p.name.as_str()),
                    Path::new(BIOS).join(&name),
                );
                let dir = Some(self.expand(dir));
                items.extend(self.folder_item(ItemKind::Bios, key, dir, remote, &there)?);
            }
        }
        // Consoles and emulators this PC does not have yet.
        for (name, there) in roms {
            let console = self.templates.iter().find(|t| t.is_roms_folder(&name));
            let title = console.map_or(name.as_str(), |t| t.platform_name());
            let remote = Path::new(ROMS).join(&name);
            // May have been fetched before any profile plays them.
            let dir = self.new_roms_folder(&name);
            let item =
                self.folder_item(ItemKind::Roms, (&name, title), Some(dir), remote, &there)?;
            items.extend(item.map(|mut item| {
                item.no_emulator = !profiles.iter().any(|p| p.is_roms_folder(&name));
                item
            }));
        }
        for (name, there) in bios {
            let dir = self.expand("~/Roms/bios").join(folder_name(&name));
            let remote = Path::new(BIOS).join(&name);
            items.extend(self.folder_item(
                ItemKind::Bios,
                (&name, &name),
                Some(dir),
                remote,
                &there,
            )?);
        }
        let dir = Some(self.profiles_dir.clone());
        items.extend(self.folder_item(ItemKind::Profiles, ("", ""), dir, PROFILES.into(), &own)?);
        Ok(items)
    }

    /// Folder of a profile's ROMs on the NAS: one put there by hand under a usual name, else
    /// the console's name (with the profile's, if another profile has it already).
    fn roms_name(&self, p: &EmulatorProfile, there: &Folders, items: &[LibraryItem]) -> String {
        if let Some(name) = there.keys().find(|name| p.is_roms_folder(name)) {
            return name.clone();
        }
        let name = folder_name(&p.platform_key());
        let taken = |i: &LibraryItem| i.kind == ItemKind::Roms && name_of(&i.remote) == name;
        if items.iter().any(taken) {
            folder_name(&format!("{name}-{}", p.id))
        } else {
            name
        }
    }

    /// Where ROMs of a console without profile go: the folder its template looks in, so adding
    /// the emulator later finds them.
    fn new_roms_folder(&self, name: &str) -> PathBuf {
        let template = self.templates.iter().find(|t| t.is_roms_folder(name));
        match template.and_then(|t| folder(&t.roms_dir)) {
            Some(dir) => self.expand(dir),
            None => self.expand("~/Roms").join(name),
        }
    }
}
