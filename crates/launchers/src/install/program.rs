//! What a program chosen by the user is (`find`): an installer (`Nature`, told by its content,
//! else by its name), or the game itself, already installed or portable. Adding the latter
//! (`Job::add_program`) moves nothing. Must not run anything.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use lico_core::model::native::{attr, join_args};
use lico_core::model::programs::{is_tool, is_windows, start_with};
use lico_core::model::title::{game_folder, guess_title};
use lico_core::model::twin::own_folder;
use lico_core::model::{Game, NativeGame};
use lico_core::services::{DownloadKind, Found, InstallProblem, InstallState, Package};

use super::files::{file_name, folder_name, product_name};
use super::follow::Stop;
use super::info::{self, Installed};
use super::job::Job;

/// What tells a program apart is near its start.
const LOOKED_AT: u64 = 2 * 1024 * 1024;

/// What a program is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nature {
    /// Inno Setup: takes the folder of the game as an option.
    Inno,
    /// NSIS: the same, written another way.
    Nsis,
    /// Windows Installer package (`.msi`).
    Msi,
    /// GOG's installer for Linux (MojoSetup), able to work without a window.
    Mojo,
    /// Installer of another kind, by its name.
    Unknown,
    /// Not an installer.
    Game,
}

fn contains(text: &[u8], words: &str) -> bool {
    text.windows(words.len()).any(|w| w == words.as_bytes())
}

/// Reads what `path` is; `None` = not a program.
pub fn nature(path: &Path) -> Option<Nature> {
    let mut head = Vec::new();
    let file = File::open(path).ok()?;
    file.take(LOOKED_AT).read_to_end(&mut head).ok()?;
    let name = file_name(path).to_lowercase();
    if name.ends_with(".msi") {
        return Some(Nature::Msi);
    }
    if is_windows(path) {
        if !head.starts_with(b"MZ") {
            return None;
        }
        let named = ["setup", "install"].iter().any(|w| name.contains(w));
        return Some(if name.starts_with("unins") {
            Nature::Game
        } else if contains(&head, "Inno Setup") || contains(&head, "JR.Inno.Setup") {
            Nature::Inno
        } else if contains(&head, "NullsoftInst") || contains(&head, "Nullsoft.NSIS") {
            Nature::Nsis
        } else if named {
            Nature::Unknown
        } else {
            Nature::Game
        });
    }
    let script = head.starts_with(b"#!") || name.ends_with(".sh");
    // Not `.so` libraries.
    let program = head.starts_with(b"\x7fELF") && !name.contains(".so");
    if script && contains(&head, "mojosetup") {
        Some(Nature::Mojo)
    } else {
        (script || program).then_some(Nature::Game)
    }
}

/// What `chosen` leads to when it is a program; `None` otherwise.
pub fn find(chosen: &Path, games_dir: &Path) -> Option<Found> {
    let nature = nature(chosen)?;
    if nature == Nature::Game && is_tool(Path::new(&file_name(chosen)), "") {
        // `UnityCrashHandler64.exe`, `unins000.exe`: the game is next to it.
        if let Some(program) = beside(chosen) {
            return Some(Found {
                packages: vec![ready(&program)],
                selected: 0,
                redirected: true,
            });
        }
    }
    let packages = match nature {
        Nature::Game if is_windows(chosen) => {
            vec![setup(chosen, games_dir), ready(chosen)]
        }
        Nature::Game => vec![ready(chosen)],
        Nature::Msi | Nature::Mojo => vec![setup(chosen, games_dir)],
        _ => vec![setup(chosen, games_dir), ready(chosen)],
    };
    Some(Found {
        selected: usize::from(nature == Nature::Game && packages.len() > 1),
        packages,
        redirected: false,
    })
}

/// The biggest program next to `tool` that is not a tool.
fn beside(tool: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(tool.parent()?).ok()?;
    let programs = entries.flatten().map(|e| e.path()).filter(|p| {
        is_windows(p) == is_windows(tool)
            && !is_tool(Path::new(&file_name(p)), "")
            && p.is_file()
            && nature(p) == Some(Nature::Game)
    });
    programs.max_by_key(|p| fs::metadata(p).map_or(0, |m| m.len()))
}

fn setup(installer: &Path, games_dir: &Path) -> Package {
    let title = guess_title(installer, product_name(installer).as_deref());
    Package {
        kind: DownloadKind::Setup,
        version: "?".into(),
        installer: installer.to_owned(),
        addons: Vec::new(),
        dir: games_dir.join(folder_name(&title)),
        files: Vec::new(),
        title,
    }
}

/// The folder of the game `program` is in, with what GOG says of it.
fn place(program: &Path) -> (PathBuf, Installed) {
    // GOG's file may be higher than the usual folders tell.
    let near = program.ancestors().skip(1).take(4);
    let gog = near.map(|dir| (dir.to_owned(), info::installed(dir)));
    gog.into_iter()
        .find(|(_, found)| matches!(found, Installed::Game { .. }))
        .unwrap_or_else(|| (game_folder(program), Installed::Unknown))
}

fn ready(program: &Path) -> Package {
    let (dir, found) = place(program);
    let title = match found {
        Installed::Game { title, .. } if !title.is_empty() => title,
        _ => guess_title(program, product_name(program).as_deref()),
    };
    Package {
        kind: DownloadKind::Program,
        title,
        version: "?".into(),
        installer: program.to_owned(),
        addons: Vec::new(),
        dir,
        files: Vec::new(),
    }
}

impl Job<'_> {
    /// Puts a game that is ready to be played in the library, or changes what starts `base`.
    pub(super) fn add_program(&self, base: Option<&Game>) -> Result<InstallState, Stop> {
        let program = &self.request.installer;
        if !is_windows(program) {
            allow_run(program)
                .map_err(|e| InstallProblem::Unreadable(format!("{}: {e}", program.display())))?;
        }
        let known = self.parts.games.games()?;
        let mut game = match base {
            Some(base) => base.clone(),
            None => self.new_game(known.iter().map(|g| &g.id)),
        };
        let (dir, found) = place(program);
        // The same folder as before may be lico's own. Asked before the game changes.
        let owned = base.and_then(own_folder).as_ref() == Some(&dir);
        let runner = Some(&self.request.runner);
        let file = PathBuf::from(file_name(program));
        start_with(&mut game, program.parent().unwrap_or(&dir), &file, runner);
        let mut native = NativeGame::from_game(&game);
        native.args = String::new();
        if let Installed::Game { id, start, .. } = found {
            game.attributes.insert(attr::GOG_ID.into(), id);
            if let Some(start) = start.filter(|s| s.program == *program) {
                native.args = start.args;
                native.working_dir = start
                    .working_dir
                    .map(|d| d.to_string_lossy().into_owned())
                    .or(native.working_dir);
            }
        }
        native.apply_to(&mut game);
        if !owned {
            game.attributes.insert(attr::IN_PLACE.into(), "1".into());
        }
        game.install_dir = Some(dir);
        game.installed = true;
        self.parts.games.upsert_game(&game)?;
        tracing::info!(game = %game.id, "game added where it is");
        Ok(InstallState::Done {
            game: game.id,
            title: game.title,
            failed: Vec::new(),
            programs: None,
        })
    }
}

/// Downloads often lose the right to be run.
fn allow_run(program: &Path) -> std::io::Result<()> {
    let mode = fs::metadata(program)?.permissions().mode();
    if mode & 0o100 != 0 {
        return Ok(());
    }
    fs::set_permissions(program, fs::Permissions::from_mode(mode | 0o755))
}

/// The options giving the folder `dir` (as Windows writes it) to an installer.
pub fn folder_options(nature: Nature, dir: &str) -> String {
    match nature {
        Nature::Inno => join_args(&[format!("/DIR={dir}")]),
        // Quotes would be part of the folder's name.
        Nature::Nsis if !dir.contains(' ') => join_args(&[format!("/D={dir}")]),
        _ => String::new(),
    }
}

#[cfg(test)]
#[path = "program_tests.rs"]
mod tests;
