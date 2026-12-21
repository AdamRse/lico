//! Emulators: `EmulatorScanner` walks the ROM folder of every enabled profile and turns the files
//! into games (rules in core `model::rom`); `EmulatorLauncher` starts a ROM with the first
//! enabled profile able to run it (command from the profile, read fresh at each launch);
//! `detect_install` tells whether a profile's emulator is installed (program or Flatpak).
//! Must not know any emulator: everything comes from the profiles.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lico_core::model::rom::{self, FoundRom, attr};
use lico_core::model::text::expand_home;
use lico_core::model::{EmulatorProfile, Game, Installed, SourceId};
use lico_core::services::{
    EmulatorProfiles, Launcher, LibraryScanner, ProcessRunner, RunningProcess, Sourced,
};
use lico_core::{CoreError, CoreResult};

/// How deep sub-folders of a ROM folder are scanned (`<root>/<platform>/<game>/<disc>` fits).
const MAX_DEPTH: usize = 4;

/// Lists the ROMs of the enabled profiles.
pub struct EmulatorScanner {
    pub profiles: Arc<dyn EmulatorProfiles>,
    /// Home folder, for ROM folders written `~/...`.
    pub home: Option<PathBuf>,
}

impl Sourced for EmulatorScanner {
    fn source(&self) -> SourceId {
        SourceId::EMULATOR
    }
}

impl LibraryScanner for EmulatorScanner {
    fn scan(&self) -> CoreResult<Vec<Game>> {
        let profiles: Vec<EmulatorProfile> = self
            .profiles
            .load()?
            .profiles
            .into_iter()
            .filter(|p| p.enabled)
            .collect();
        let mut found = Vec::new();
        for profile in &profiles {
            let Some(dir) = &profile.roms_dir else {
                continue;
            };
            let root = expand_home(dir, self.home.as_deref());
            if !root.is_dir() {
                tracing::warn!(profile = profile.id, root = %root.display(), "ROM folder not found");
                continue;
            }
            found.extend(scan_folder(profile, &root));
        }
        Ok(rom::rom_games(&profiles, &found))
    }
}

/// The ROMs of `profile` under `root`; files listed by a `.m3u` playlist are left out (the
/// playlist is the game).
pub fn scan_folder(profile: &EmulatorProfile, root: &Path) -> Vec<FoundRom> {
    let mut files = Vec::new();
    walk(root, 0, &mut files);
    files.retain(|f| {
        f.file_name()
            .is_some_and(|n| profile.handles(&n.to_string_lossy()))
    });
    let listed: BTreeSet<PathBuf> = files
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u")))
        .filter_map(|f| {
            let text = std::fs::read_to_string(f).ok()?;
            Some(rom::m3u_entries(&text, f.parent()?))
        })
        .flatten()
        .collect();
    files.sort();
    files
        .into_iter()
        .filter(|f| !listed.contains(f))
        .filter_map(|path| {
            let relative = path.strip_prefix(root).ok()?.to_string_lossy().into_owned();
            Some(FoundRom {
                profile: profile.id.clone(),
                relative,
                path,
            })
        })
        .collect()
}

/// Every non-hidden file under `dir`, down to `MAX_DEPTH` folders.
fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        tracing::debug!(dir = %dir.display(), "cannot list a ROM folder");
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            if depth < MAX_DEPTH {
                walk(&path, depth + 1, out);
            }
        } else if path.is_file() {
            out.push(path);
        }
    }
}

/// How `profile`'s emulator is installed: its program in `path_var` (or an executable path),
/// else its Flatpak app in the user or system installation.
pub fn detect_install(
    profile: &EmulatorProfile,
    path_var: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
) -> Installed {
    let program = profile.command.program.trim();
    let system = !program.is_empty()
        && if program.contains('/') {
            expand_home(program, home).is_file()
        } else {
            path_var
                .and_then(|p| crate::runners::find_in_path(p, program))
                .is_some()
        };
    if system {
        return Installed::System;
    }
    let Some(app) = profile.flatpak() else {
        return Installed::Missing;
    };
    let user = home.map(|h| h.join(".local/share/flatpak/app"));
    let dirs = user
        .into_iter()
        .chain([PathBuf::from("/var/lib/flatpak/app")]);
    for dir in dirs {
        if dir.join(app).is_dir() {
            return Installed::Flatpak;
        }
    }
    Installed::Missing
}

/// Starts ROMs with their emulator.
pub struct EmulatorLauncher {
    pub runner: Arc<dyn ProcessRunner>,
    pub profiles: Arc<dyn EmulatorProfiles>,
    pub home: Option<PathBuf>,
}

impl Sourced for EmulatorLauncher {
    fn source(&self) -> SourceId {
        SourceId::EMULATOR
    }
}

impl Launcher for EmulatorLauncher {
    fn launch(&self, game: &Game) -> CoreResult<Box<dyn RunningProcess>> {
        let unsupported = |reason: &str| CoreError::Unsupported {
            game: game.id.to_string(),
            reason: reason.to_owned(),
        };
        let rom = game
            .attribute(attr::ROM)
            .map(PathBuf::from)
            .ok_or_else(|| unsupported("no ROM file"))?;
        if !rom.is_file() {
            return Err(unsupported("the ROM file is missing"));
        }
        let list = self.profiles.load()?;
        let profile = rom::emulators_of(game)
            .into_iter()
            .filter_map(|id| list.get(id))
            .find(|p| p.enabled)
            .ok_or_else(|| unsupported("no enabled emulator can run this ROM"))?;
        let root = profile
            .roms_dir
            .as_deref()
            .map(|d| expand_home(d, self.home.as_deref()));
        let spec = profile.launch_spec(&rom, root.as_deref())?;
        tracing::info!(game = %game.id, profile = profile.id, "starting a ROM");
        self.runner.spawn(&spec)
    }
}
