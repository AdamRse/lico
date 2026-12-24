//! One installation (`Job`), whatever the download (`archive`, `setup`, `program`) or the game it
//! takes the place of (`replace`); here GOG's installers: checks, then the game's and its add-ons'
//! run silently through Wine or Proton in the game's own prefix, then the game is added to the
//! library. On failure or cancellation everything written is removed. The installers are Inno Setup programs: their options are documented there.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

use lico_core::CoreError;
use lico_core::model::native::{attr, join_args};
use lico_core::model::twin::own_folder;
use lico_core::model::{
    Game, GameId, LaunchSpec, NativeGame, RunnerKind, SourceId, gamepad, media, text,
};
use lico_core::services::{
    Addon, DownloadKind, InstallProblem, InstallRequest, InstallState, InstallWork, edit_game,
};

use super::InstallerParts;
use super::files::{FORBIDDEN, check_parts};
use super::follow::{Signal, Stop};
use super::info::{self, Installed};
use super::replace::Aside;
use super::setup::drive_c;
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
/// Room needed per 10 bytes of installers: in the game's folder, and for temporary files
/// (measured with REANIMAL: 11.3 and 7.4).
const ROOM: (u64, u64) = (12, 8);

/// An installation to do.
pub struct Job<'a> {
    pub parts: &'a InstallerParts,
    pub request: &'a InstallRequest,
    pub signals: &'a (Sender<Signal>, Receiver<Signal>),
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
        let known = self.parts.games.games()?;
        let asked = self.request.replaces.as_ref();
        let old = match asked {
            Some(replaced) => known.iter().find(|g| g.id == replaced.game),
            // Never twice in the same folder.
            None => known
                .iter()
                .find(|g| g.installed && own_folder(g).as_ref() == Some(&self.request.dir)),
        };
        let Some(old) = old else {
            return self.settle(self.install_as(None)?, None);
        };
        if self.request.kind == DownloadKind::Program {
            // Its files are not touched.
            return self.settle(self.add_program(Some(old))?, Some(old));
        }
        if self.request.kind == DownloadKind::Installers {
            // Known before the old files are moved.
            self.steps()?;
        }
        tracing::info!(game = %old.id, "installing again");
        let aside = Aside::take(self.parts, old, asked.is_none_or(|r| r.keep_saves))?;
        let result = self.install_as(Some(old));
        let ended = result.and_then(|state| self.settle(state, Some(old)));
        let ended = ended.and_then(|state| {
            let InstallState::Done { game, .. } = &state else {
                return Ok(state);
            };
            let new = self.parts.games.game(game)?;
            aside.finish(new.and_then(|g| g.install_dir).as_deref())?;
            Ok(state)
        });
        if ended.is_err() {
            aside.put_back();
        }
        ended
    }

    fn install_as(&self, base: Option<&Game>) -> Result<InstallState, Stop> {
        match self.request.kind {
            DownloadKind::Installers => self.run_installers(base),
            DownloadKind::Archive => self.run_archive(base),
            DownloadKind::Setup => self.run_setup(&self.request.installer, base),
            DownloadKind::Program => self.add_program(base),
        }
    }

    /// What every new game remembers: when it was installed, and the title chosen for a game
    /// installed again.
    fn settle(&self, mut state: InstallState, old: Option<&Game>) -> Result<InstallState, Stop> {
        let InstallState::Done { game, title, .. } = &mut state else {
            return Ok(state);
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        // The next second: the installer's last files are not the player's.
        let now = (now.unwrap_or_default().as_secs() + 1).to_string();
        let renamed = old.is_some() && self.request.replaces.is_some();
        let edited = edit_game(self.parts.games.as_ref(), game, |g| {
            g.attributes.insert(attr::INSTALLED_AT.into(), now);
            if renamed && g.title != self.request.title {
                g.title.clone_from(&self.request.title);
                forget_lookups(g);
            }
            if old.is_some_and(|old| old.attribute(attr::GOG_ID) != g.attribute(attr::GOG_ID)) {
                forget_lookups(g);
            }
        })?;
        if let Some(edited) = edited {
            *title = edited.title;
        }
        Ok(state)
    }

    pub(super) fn run_installers(&self, base: Option<&Game>) -> Result<InstallState, Stop> {
        let dir = &self.request.dir;
        check_folder(dir)?;
        let steps = self.steps()?;
        if !is_free(dir) {
            return Err(InstallProblem::FolderInUse.into());
        }
        // The game as the launcher sees it: same runner and same prefix for the installers.
        let game = self.base_game(base)?;
        let prefix = self.prefix(&game);
        self.check_room(&prefix, steps.iter().map(|s| s.bytes).sum())?;

        let new_prefix = !prefix.exists();
        // Left by an installation cut short.
        tree::remove(dir)
            .and_then(|()| fs::create_dir_all(dir))
            .and_then(|()| fs::write(dir.join(MARKER), ""))
            .map_err(|e| InstallProblem::BadFolder(e.to_string()))?;
        tracing::info!(game = %game.id, dir = %dir.display(), "installing");
        let result = self.install(&steps, &game, &prefix);
        let no_program = matches!(result, Err(Stop::Problem(InstallProblem::NoExecutable(_))));
        let remove = |path: &Path| {
            if let Err(err) = tree::remove(path) {
                tracing::warn!(path = %path.display(), %err, "not removed");
            }
        };
        if result.is_ok() || (no_program && base.is_none()) {
            remove(&dir.join(MARKER));
        } else {
            remove(dir);
            if new_prefix {
                remove(&prefix);
            }
        }
        result
    }

    /// The game to install: `base` again, or a new one, with the runner chosen.
    pub(super) fn base_game(&self, base: Option<&Game>) -> Result<Game, Stop> {
        let Some(base) = base else {
            let known = self.parts.games.games()?;
            return Ok(self.new_game(known.iter().map(|g| &g.id)));
        };
        let mut game = base.clone();
        let mut native = NativeGame::from_game(&game);
        native.runner = self.request.runner.kind;
        native.runner_path = Some(self.request.runner.path.to_string_lossy().into_owned());
        native.apply_to(&mut game);
        Ok(game)
    }

    /// Folder of the Windows files of `game`, as the launcher will choose it.
    pub(super) fn prefix(&self, game: &Game) -> PathBuf {
        let chosen = NativeGame::from_game(game).prefix;
        chosen.map_or_else(
            || self.parts.prefixes.join(&game.external_id),
            PathBuf::from,
        )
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

    pub(super) fn new_game<'g>(&self, taken: impl Iterator<Item = &'g GameId>) -> Game {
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
                    work: InstallWork::Installing,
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
        self.check_cancelled()?;
        let title = self.add_to_library(game, found)?;
        Ok(InstallState::Done {
            game: game.id.clone(),
            title,
            failed,
            programs: None,
        })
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
        let command = step.installer.to_string_lossy().into_owned();
        let spec = self.installer_spec(game, prefix, command, join_args(&args))?;
        let drive = drive_c(game, prefix);

        let mut meter = Meter::new(dir.clone(), drive.join("users"), step.bytes);
        let mut messages = LogReader::new(log);
        let mut look = || {
            progress(meter.fraction());
            messages.update();
            let file = messages.wanted.take()?;
            Some(InstallProblem::MissingPart(file).into())
        };
        let status = self.follow(&spec, &mut look)?;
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

    /// The command running an installer with the runner and the Windows files of `game`.
    pub(super) fn installer_spec(
        &self,
        game: &Game,
        prefix: &Path,
        command: String,
        args: String,
    ) -> Result<LaunchSpec, Stop> {
        let mut run = NativeGame::from_game(game);
        run.command = command;
        run.args = args;
        run.working_dir = Some(prefix.to_string_lossy().into_owned());
        // What the user set for the game is not for its installer.
        run.env = String::new();
        let wine = run.runner == RunnerKind::Wine;
        let mut installer = game.clone();
        run.apply_to(&mut installer);
        let steam_root = self.parts.steam_root.as_deref();
        let mut spec = launch_spec(&installer, &self.parts.prefixes, steam_root)?;
        if wine {
            // Wine would add the game to the desktop's menu (Proton does not).
            let key = "WINEDLLOVERRIDES".to_owned();
            spec.env.insert(key, "winemenubuilder.exe=d".into());
        }
        Ok(spec)
    }

    /// Stores the game with what starts it; returns its title.
    fn add_to_library(&self, game: &Game, found: Installed) -> Result<String, Stop> {
        let dir = &self.request.dir;
        let mut game = game.clone();
        let mut native = NativeGame::from_game(&game);
        let Installed::Game { id, start, .. } = found else {
            return Err(InstallProblem::NoExecutable(dir.clone()).into());
        };
        // A game installed again keeps the user's settings as long as they work.
        let command = Path::new(&native.command);
        if !command.starts_with(dir) || !command.is_file() {
            let start = start.ok_or_else(|| InstallProblem::NoExecutable(dir.clone()))?;
            native.command = start.program.to_string_lossy().into_owned();
            native.args = start.args;
            native.working_dir = start.working_dir.map(|d| d.to_string_lossy().into_owned());
            native.apply_to(&mut game);
        }
        game.attributes.insert(attr::GOG_ID.into(), id);
        for other in [attr::IN_PLACE, attr::NAS_FOLDER, attr::NAS_ARCHIVE] {
            game.attributes.remove(other);
        }
        game.install_dir = Some(dir.clone());
        game.installed = true;
        self.parts.games.upsert_game(&game)?;
        tracing::info!(game = %game.id, "GOG game installed");
        Ok(game.title)
    }
}

/// The next lookups find out again what the title or the store tells.
fn forget_lookups(game: &mut Game) {
    for key in [
        media::attr::METADATA_FETCHED,
        gamepad::attr::DETECTED,
        gamepad::attr::CHECKED,
    ] {
        game.attributes.remove(key);
    }
}

/// Whether nothing would be lost in `dir`.
pub(super) fn is_free(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none() || dir.join(MARKER).is_file(),
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Refuses folders the installer could not write to by their Windows name.
pub(super) fn check_folder(dir: &Path) -> Result<(), InstallProblem> {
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
pub(super) fn windows_path(path: &Path) -> String {
    format!("Z:{}", path.to_string_lossy().replace('/', "\\"))
}
