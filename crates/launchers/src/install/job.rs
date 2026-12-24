//! One installation (`Job`): checks, then the game's installer and its add-ons' run silently
//! through Wine or Proton in the game's own prefix, then the game is added to the library. On
//! failure or cancellation everything written is removed, except for a game that was already
//! installed. The installers are Inno Setup programs: their options are documented there.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use lico_core::CoreError;
use lico_core::model::native::{attr, join_args};
use lico_core::model::{Game, GameId, NativeGame, RunnerKind, SourceId, text};
use lico_core::services::{Addon, ExitStatus, InstallProblem, InstallRequest, InstallState};

use super::InstallerParts;
use super::files::{FORBIDDEN, check_parts};
use super::info::{self, Installed};
use super::watch::{LogReader, Meter};
use crate::builds::tree;
use crate::native::launch_spec;

/// No window, no question, no restart.
const SILENT: [&str; 5] = [
    "/VERYSILENT",
    "/SP-",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/NOCANCEL",
];
/// Marks a folder being filled, so that one left by a crash can be used again.
const MARKER: &str = ".lico-installing";
/// Delay between two looks at the folders, only while an installer runs.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Room needed per 10 bytes of installers: in the game's folder, and for temporary files
/// (measured with REANIMAL: 11.3 and 7.4).
const ROOM: (u64, u64) = (12, 8);

/// What wakes the installation thread.
pub enum Signal {
    Cancel,
    /// The installer ended.
    Ended(Result<ExitStatus, CoreError>),
}

/// Why an installation did not reach its end.
#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    Problem(InstallProblem),
}

impl From<InstallProblem> for Stop {
    fn from(problem: InstallProblem) -> Self {
        Self::Problem(problem)
    }
}

impl From<CoreError> for Stop {
    fn from(err: CoreError) -> Self {
        let cause = std::error::Error::source(&err).map(|s| format!(" ({s})"));
        InstallProblem::Failed(format!("{err}{}", cause.unwrap_or_default())).into()
    }
}

/// An installation to do.
pub struct Job<'a> {
    pub parts: &'a InstallerParts,
    pub request: &'a InstallRequest,
    pub signals: (Sender<Signal>, Receiver<Signal>),
    pub report: &'a dyn Fn(InstallState),
}

/// Something to run, and its size.
struct Step<'a> {
    title: &'a str,
    installer: &'a Path,
    bytes: u64,
}

impl Job<'_> {
    /// Installs everything; `Ok` is `InstallState::Done`.
    pub fn run(&self) -> Result<InstallState, Stop> {
        let dir = &self.request.dir;
        check_folder(dir)?;
        let steps = self.steps()?;
        let known = self.parts.games.games()?;
        let old = known
            .iter()
            .find(|g| g.installed && g.source == SourceId::NATIVE && is_in(g, dir))
            .cloned();
        if old.is_none() && !is_free(dir) {
            return Err(InstallProblem::FolderInUse.into());
        }
        // The game as the launcher sees it: same runner and same prefix for the installers.
        let game = old
            .clone()
            .unwrap_or_else(|| self.new_game(known.iter().map(|g| &g.id)));
        let prefix = NativeGame::from_game(&game).prefix.map_or_else(
            || self.parts.prefixes.join(&game.external_id),
            PathBuf::from,
        );
        self.check_room(&prefix, steps.iter().map(|s| s.bytes).sum())?;

        let new_prefix = !prefix.exists();
        if old.is_none() {
            // Left by an installation cut short.
            let cleared = tree::remove(dir).and_then(|()| fs::create_dir_all(dir));
            cleared
                .and_then(|()| fs::write(dir.join(MARKER), ""))
                .map_err(|e| InstallProblem::BadFolder(e.to_string()))?;
        }
        tracing::info!(game = %game.id, dir = %dir.display(), update = old.is_some(), "installing");
        let result = self.install(&steps, &game, &prefix);
        let keep = old.is_some()
            || matches!(
                result,
                Ok(_) | Err(Stop::Problem(InstallProblem::NoExecutable(_)))
            );
        let remove = |path: &Path| {
            if let Err(err) = tree::remove(path) {
                tracing::warn!(path = %path.display(), %err, "not removed");
            }
        };
        if keep {
            remove(&dir.join(MARKER));
        } else {
            remove(dir);
            if new_prefix {
                remove(&prefix);
            }
        }
        result
    }

    fn steps(&self) -> Result<Vec<Step<'_>>, InstallProblem> {
        let game = (self.request.title.as_str(), &self.request.installer);
        let addons = self.request.addons.iter();
        std::iter::once(game)
            .chain(addons.map(|Addon { title, installer }| (title.as_str(), installer)))
            .map(|(title, installer)| {
                Ok(Step {
                    title,
                    installer,
                    bytes: check_parts(installer)?,
                })
            })
            .collect()
    }

    fn new_game<'g>(&self, taken: impl Iterator<Item = &'g GameId>) -> Game {
        let taken: Vec<&GameId> = taken.collect();
        let slug = text::slug(&self.request.title);
        let base = if slug.is_empty() { "game" } else { &slug };
        let id = text::unique_id(base, |id| {
            !taken.contains(&&GameId::new(&SourceId::NATIVE, id))
        });
        let mut game = Game::new(SourceId::NATIVE, id, self.request.title.as_str());
        let runner = &self.request.runner;
        NativeGame {
            runner: runner.kind,
            runner_path: Some(runner.path.to_string_lossy().into_owned()),
            ..NativeGame::default()
        }
        .apply_to(&mut game);
        game
    }

    fn check_room(&self, prefix: &Path, bytes: u64) -> Result<(), InstallProblem> {
        let dir = &self.request.dir;
        let (installed, temporary) = (bytes / 10 * ROOM.0, bytes / 10 * ROOM.1);
        let needs = if disk(dir) == disk(prefix) {
            vec![(dir.as_path(), installed + temporary)]
        } else {
            vec![(dir.as_path(), installed), (prefix, temporary)]
        };
        for (path, need) in needs {
            match tree::free_space(path) {
                Ok(free) if free < need => return Err(InstallProblem::NoSpace(need, free)),
                Ok(_) => {}
                Err(err) => tracing::warn!(%err, "free space unknown"),
            }
        }
        Ok(())
    }

    fn install(&self, steps: &[Step], game: &Game, prefix: &Path) -> Result<InstallState, Stop> {
        let total: u64 = steps.iter().map(|s| s.bytes).sum();
        let mut before = 0;
        let mut failed = Vec::new();
        let mut found = Installed::Unknown;
        for (i, step) in steps.iter().enumerate() {
            let progress = |fraction: f64| {
                let done = before as f64 + step.bytes as f64 * fraction;
                (self.report)(InstallState::Running {
                    title: step.title.to_owned(),
                    step: i + 1,
                    steps: steps.len(),
                    percent: (done / total.max(1) as f64 * 100.0).clamp(0.0, 99.0) as u8,
                });
            };
            progress(0.0);
            let result = self.run_installer(step, i + 1, game, prefix, &progress);
            match result {
                Err(Stop::Problem(problem)) if i > 0 => {
                    tracing::warn!(?problem, title = step.title, "add-on not installed");
                    failed.push(step.title.to_owned());
                }
                other => other?,
            }
            before += step.bytes;
            if i == 0 {
                found = info::installed(&self.request.dir);
                if found == Installed::AddonOnly {
                    return Err(InstallProblem::AddonOnly.into());
                }
            }
        }
        // Asked during the last instants.
        if self
            .signals
            .1
            .try_iter()
            .any(|s| matches!(s, Signal::Cancel))
        {
            return Err(Stop::Cancelled);
        }
        let title = self.add_to_library(game, found)?;
        Ok(InstallState::Done { title, failed })
    }

    /// Runs one installer to its end.
    fn run_installer(
        &self,
        step: &Step,
        number: usize,
        game: &Game,
        prefix: &Path,
        progress: &dyn Fn(f64),
    ) -> Result<(), Stop> {
        let dir = &self.request.dir;
        let log = self.parts.logs.join(format!("install-{number}.log"));
        for folder in [prefix, &self.parts.logs] {
            fs::create_dir_all(folder).map_err(|e| {
                CoreError::backend(format!("cannot create {}", folder.display()), e)
            })?;
        }
        // The last installation's log must not be read as this one's.
        let _ = fs::remove_file(&log);
        let mut args = SILENT.map(str::to_owned).to_vec();
        args.push(format!("/LOG={}", windows_path(&log)));
        args.push(format!("/DIR={}", windows_path(dir)));
        let mut run = NativeGame::from_game(game);
        run.command = step.installer.to_string_lossy().into_owned();
        run.args = join_args(&args);
        run.working_dir = Some(prefix.to_string_lossy().into_owned());
        // What the user set for the game is not for its installer.
        run.env = String::new();
        let kind = run.runner;
        let mut installer = game.clone();
        run.apply_to(&mut installer);
        let steam_root = self.parts.steam_root.as_deref();
        let mut spec = launch_spec(&installer, &self.parts.prefixes, steam_root)?;
        let drive = if kind == RunnerKind::Wine {
            // Wine would add the game to the desktop's menu (Proton does not).
            let key = "WINEDLLOVERRIDES".to_owned();
            spec.env.insert(key, "winemenubuilder.exe=d".into());
            prefix.join("drive_c")
        } else {
            prefix.join("pfx/drive_c")
        };

        let mut meter = Meter::new(dir.clone(), drive.join("users"), step.bytes);
        let mut messages = LogReader::new(log);
        let mut process = self.parts.runner.spawn(&spec)?;
        let control = process.control();
        let ended = self.signals.0.clone();
        std::thread::Builder::new()
            .name("lico-install-wait".into())
            .spawn(move || {
                let _ = ended.send(Signal::Ended(process.wait()));
            })
            .map_err(|e| CoreError::backend("cannot follow the installer", e))?;
        let mut stop = None;
        let status = loop {
            match self.signals.1.recv_timeout(LOOK_EVERY) {
                Ok(Signal::Ended(status)) => break status,
                Ok(Signal::Cancel) => stop = Some(Stop::Cancelled),
                // This thread holds a sender: the channel is never closed.
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    progress(meter.fraction());
                    messages.update();
                    if let Some(file) = messages.wanted.take() {
                        stop.get_or_insert(InstallProblem::MissingPart(file).into());
                    }
                }
            }
            // Again at each turn: the first one may come before the program is really there.
            if stop.is_some()
                && let Err(err) = control.kill()
            {
                tracing::warn!(%err, "cannot stop the installer");
            }
        };
        if let Some(stop) = stop {
            return Err(stop);
        }
        let status = status?;
        if !status.success() {
            messages.update();
            if messages.refused && number == 1 {
                return Err(InstallProblem::AddonOnly.into());
            }
            let code = status.code.map_or("-".to_owned(), |c| c.to_string());
            let message = messages.message.unwrap_or_default();
            return Err(
                InstallProblem::Failed(format!("{message} (code {code})").trim().into()).into(),
            );
        }
        Ok(())
    }

    /// Stores the game with what starts it; returns its title.
    fn add_to_library(&self, game: &Game, found: Installed) -> Result<String, Stop> {
        let dir = &self.request.dir;
        // Its settings may have been edited meanwhile.
        let mut game = self.parts.games.game(&game.id)?.unwrap_or(game.clone());
        let mut native = NativeGame::from_game(&game);
        let Installed::Game { id, start } = found else {
            return Err(InstallProblem::NoExecutable(dir.clone()).into());
        };
        // An updated game keeps the user's settings as long as they work.
        if !Path::new(&native.command).is_file() {
            let start = start.ok_or_else(|| InstallProblem::NoExecutable(dir.clone()))?;
            native.command = start.program.to_string_lossy().into_owned();
            native.args = start.args;
            native.working_dir = start.working_dir.map(|d| d.to_string_lossy().into_owned());
            native.apply_to(&mut game);
        }
        game.attributes.insert(attr::GOG_ID.into(), id);
        game.install_dir = Some(dir.clone());
        game.installed = true;
        self.parts.games.upsert_game(&game)?;
        tracing::info!(game = %game.id, "GOG game installed");
        Ok(game.title)
    }
}

/// Whether `dir` is the folder of `game`.
fn is_in(game: &Game, dir: &Path) -> bool {
    game.install_dir.as_deref() == Some(dir) && game.attribute(attr::GOG_ID).is_some()
}

/// Whether nothing would be lost in `dir`.
fn is_free(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none() || dir.join(MARKER).is_file(),
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Refuses folders the installer could not write to by their Windows name.
fn check_folder(dir: &Path) -> Result<(), InstallProblem> {
    let plain = dir
        .components()
        .all(|c| matches!(c, Component::RootDir | Component::Normal(_)));
    let text = dir.to_str().unwrap_or("?");
    if !dir.is_absolute() || !plain || dir.parent().is_none() || text.contains(FORBIDDEN) {
        return Err(InstallProblem::BadFolder(
            dir.to_string_lossy().into_owned(),
        ));
    }
    Ok(())
}

/// The disk `path` is or will be on.
fn disk(path: &Path) -> Option<u64> {
    path.ancestors()
        .find_map(|p| fs::metadata(p).ok())
        .map(|m| m.dev())
}

/// Wine shows the PC's files as drive `Z:`.
fn windows_path(path: &Path) -> String {
    format!("Z:{}", path.to_string_lossy().replace('/', "\\"))
}
