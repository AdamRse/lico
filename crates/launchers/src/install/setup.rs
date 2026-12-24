//! Installers other than GOG's for Windows (`Job::run_setup`): run in their own window, where the
//! user answers, then the game is looked for in the folder lico offered, else among the new
//! folders of the Windows files. GOG's installers for Linux need no window.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use lico_core::CoreError;
use lico_core::model::native::attr;
use lico_core::model::programs::start_with;
use lico_core::model::{Game, InstalledGame, LaunchSpec, NativeGame, RunnerKind};
use lico_core::services::{InstallProblem, InstallState, InstallWork};

use super::follow::Stop;
use super::info::{self, Installed};
use super::job::{Job, check_folder, is_free, windows_path};
use super::program::{Nature, folder_options, nature};
use crate::builds::tree;

/// Folders of the Windows files where installers put games.
const USUAL: [&str; 6] = [
    "",
    "Program Files",
    "Program Files (x86)",
    "Games",
    "GOG Games",
    "users/steamuser/AppData/Local/Programs",
];
/// Folders made by Wine, Proton and the libraries installed with games, in lower case.
const NOT_GAMES: [&str; 14] = [
    "program files",
    "program files (x86)",
    "programdata",
    "users",
    "windows",
    "common files",
    "internet explorer",
    "windows nt",
    "windows media player",
    "games",
    "gog games",
    "openal",
    "temp",
    "openxr",
];
/// Options of GOG's installers for Linux: no question.
const MOJO: [&str; 6] = [
    "--",
    "--i-agree-to-all-licenses",
    "--noreadme",
    "--nooptions",
    "--noprompt",
    "--destination",
];

impl Job<'_> {
    /// Runs `installer`; `base`: the game it installs again.
    pub(super) fn run_setup(
        &self,
        installer: &Path,
        base: Option<&Game>,
    ) -> Result<InstallState, Stop> {
        let dir = &self.request.dir;
        check_folder(dir)?;
        if !is_free(dir) {
            return Err(InstallProblem::FolderInUse.into());
        }
        let game = self.base_game(base)?;
        let prefix = self.prefix(&game);
        let new_prefix = !prefix.exists();
        // Not the folder itself: installers ask what to do with one that exists.
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent).map_err(|e| InstallProblem::BadFolder(e.to_string()))?;
        }
        let result = self.run_window(installer, game, &prefix, base);
        if result.is_err() {
            for (path, remove) in [(dir, true), (&prefix, new_prefix)] {
                if remove && let Err(err) = tree::remove(path) {
                    tracing::warn!(path = %path.display(), %err, "not removed");
                }
            }
        }
        result
    }

    fn run_window(
        &self,
        installer: &Path,
        mut game: Game,
        prefix: &Path,
        base: Option<&Game>,
    ) -> Result<InstallState, Stop> {
        let dir = &self.request.dir;
        let nature = nature(installer).unwrap_or(Nature::Unknown);
        let drive = drive_c(&game, prefix);
        let before = folders(&drive);
        let (spec, work) = if nature == Nature::Mojo {
            let mut spec = LaunchSpec::new("sh").arg(installer.to_string_lossy());
            spec.args.extend(MOJO.map(str::to_owned));
            spec.args.push(dir.to_string_lossy().into_owned());
            (spec, InstallWork::Installing)
        } else {
            fs::create_dir_all(prefix)
                .map_err(|e| CoreError::backend("cannot create the Windows files", e))?;
            let (command, args) = if nature == Nature::Msi {
                let file = windows_path(installer);
                (
                    "msiexec".into(),
                    lico_core::model::join_args(&["/i", &file]),
                )
            } else {
                let file = installer.to_string_lossy().into_owned();
                (file, folder_options(nature, &windows_path(dir)))
            };
            let mut spec = self.installer_spec(&game, prefix, command, args)?;
            // Many look for their files next to them.
            spec.working_dir = installer.parent().map(PathBuf::from);
            (spec, InstallWork::InWindow)
        };
        (self.report)(InstallState::Running {
            title: self.request.title.clone(),
            step: 1,
            steps: 1,
            percent: 0,
            work,
        });
        let status = self.follow(&spec, &mut || None)?;
        self.check_cancelled()?;
        tracing::info!(?nature, code = ?status.code, "installer closed");

        let old = base.and_then(|g| g.install_dir.clone());
        let Some((folder, programs)) = self.installed_in(dir, &drive, &before, old) else {
            return Err(InstallProblem::NothingInstalled.into());
        };
        let first = &programs[0];
        start_with(&mut game, &folder, first, Some(&self.request.runner));
        if let Installed::Game { id, start, .. } = info::installed(&folder) {
            game.attributes.insert(attr::GOG_ID.into(), id);
            if let Some(start) = start {
                let mut native = NativeGame::from_game(&game);
                native.command = start.program.to_string_lossy().into_owned();
                native.args = start.args;
                native.apply_to(&mut game);
            }
        }
        if folder == *dir {
            let own = folder.to_string_lossy().into_owned();
            game.attributes.insert(attr::NAS_FOLDER.into(), own);
            game.attributes.remove(attr::IN_PLACE);
        } else {
            // Among the Windows files: not a folder to replace alone.
            game.attributes.remove(attr::NAS_FOLDER);
            game.attributes.insert(attr::IN_PLACE.into(), "1".into());
        }
        game.install_dir = Some(folder.clone());
        game.installed = true;
        self.parts.games.upsert_game(&game)?;
        let command = NativeGame::from_game(&game).command;
        let is_chosen = |p: &PathBuf| folder.join(p) == Path::new(&command);
        Ok(InstallState::Done {
            game: game.id.clone(),
            title: game.title,
            failed: Vec::new(),
            programs: Some(InstalledGame {
                game: game.id,
                chosen: programs.iter().position(is_chosen).unwrap_or(0),
                programs,
            }),
        })
    }

    /// The folder of the game just installed, with its programs (never empty).
    fn installed_in(
        &self,
        dir: &Path,
        drive: &Path,
        before: &BTreeSet<PathBuf>,
        old: Option<PathBuf>,
    ) -> Option<(PathBuf, Vec<PathBuf>)> {
        let mut new: Vec<PathBuf> = folders(drive).difference(before).cloned().collect();
        // Several: the game is the biggest.
        new.sort_by_cached_key(|folder| std::cmp::Reverse(tree::size(folder)));
        let places = std::iter::once(dir.to_owned()).chain(new);
        places
            // Installed again at the same place among the Windows files.
            .chain(old.filter(|old| old.starts_with(drive)))
            .filter(|folder| folder.is_dir())
            .find_map(|folder| {
                let programs = self.parts.archives.programs(&folder, &self.request.title);
                (!programs.is_empty()).then_some((folder, programs))
            })
    }
}

/// Drive `C:` of the game's Windows files.
pub fn drive_c(game: &Game, prefix: &Path) -> PathBuf {
    if NativeGame::from_game(game).runner == RunnerKind::Proton {
        prefix.join("pfx/drive_c")
    } else {
        prefix.join("drive_c")
    }
}

/// Folders of `drive` that may hold a game.
fn folders(drive: &Path) -> BTreeSet<PathBuf> {
    let inside = |usual: &&str| fs::read_dir(drive.join(usual)).ok();
    let entries = USUAL.iter().filter_map(inside).flatten().flatten();
    entries
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            !NOT_GAMES.contains(&name.as_str()) && !name.starts_with("microsoft")
        })
        .map(|e| e.path())
        .collect()
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
