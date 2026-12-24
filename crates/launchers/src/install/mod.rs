//! Downloaded games installed without a store: `GameInstaller` (implements `GameInstall`) runs one
//! installation at a time on a thread. `files` and `program` find what the chosen file is, `job`
//! runs GOG's offline installers, `archive` unpacks archives, `setup` runs other installers,
//! `replace` puts aside the files of a game installed again, `follow` and `watch` follow the
//! programs run, `info` finds what starts a GOG game. The result is a store-less game, launched
//! by `native`.

mod archive;
mod files;
mod follow;
mod info;
mod job;
mod program;
mod replace;
mod setup;
mod watch;

#[cfg(test)]
mod testing;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use lico_core::model::twin::own_folder;
use lico_core::services::{
    ArchiveTools, DownloadKind, Found, GameInstall, GameRepository, InstallProblem, InstallRequest,
    InstallState, InstallWork, ProcessRunner, SaveManager,
};

use follow::{Signal, Stop};
use job::Job;

/// What the installer works with.
pub struct InstallerParts {
    pub runner: Arc<dyn ProcessRunner>,
    pub games: Arc<dyn GameRepository>,
    pub archives: Arc<dyn ArchiveTools>,
    /// Folder of the default prefixes, the same as `NativeLauncher`'s.
    pub prefixes: PathBuf,
    pub steam_root: Option<PathBuf>,
    /// Finds the saves of a game installed again; `None` = not known.
    pub saves: Option<Arc<dyn SaveManager>>,
    /// The user's home folder, never replaced nor erased.
    pub home: Option<PathBuf>,
    /// Folder of the installers' logs (`install-<step>.log`).
    pub logs: PathBuf,
    /// Folder where games are installed by default, asked each time.
    pub games_dir: Box<dyn Fn() -> PathBuf + Send + Sync>,
}

/// Installs downloaded games. Dropping it stops the installation under way.
pub struct GameInstaller {
    shared: Arc<Shared>,
    running: Mutex<Option<Running>>,
}

struct Running {
    signals: Sender<Signal>,
    thread: JoinHandle<()>,
}

struct Shared {
    parts: InstallerParts,
    state: Mutex<InstallState>,
    listeners: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn set(&self, state: InstallState) {
        {
            let mut current = lock(&self.state);
            if *current == state {
                return;
            }
            *current = state;
        }
        for listener in lock(&self.listeners).iter() {
            listener();
        }
    }
}

impl GameInstaller {
    pub fn new(parts: InstallerParts) -> Self {
        replace::recover(&parts);
        Self {
            shared: Arc::new(Shared {
                parts,
                state: Mutex::default(),
                listeners: Mutex::default(),
            }),
            running: Mutex::default(),
        }
    }

    #[cfg(test)]
    fn parts(&self) -> &InstallerParts {
        &self.shared.parts
    }

    /// Stops the installation under way and waits until its files are removed.
    pub fn stop(&self) {
        if let Some(running) = lock(&self.running).take() {
            // Fails when the thread has ended.
            let _ = running.signals.send(Signal::Cancel);
            let _ = running.thread.join();
        }
    }
}

impl Drop for GameInstaller {
    fn drop(&mut self) {
        self.stop();
    }
}

impl GameInstall for GameInstaller {
    fn find(&self, chosen: &Path) -> Result<Found, InstallProblem> {
        let parts = &self.shared.parts;
        let mut found = files::find(chosen, &(parts.games_dir)(), parts.archives.as_ref())?;
        let games = parts.games.games().unwrap_or_default();
        let is_owned = |dir: &Path| games.iter().any(|g| own_folder(g).as_deref() == Some(dir));
        for package in &mut found.packages {
            // Something else is there: the game goes next to it.
            let dir = &mut package.dir;
            if package.kind != DownloadKind::Program && !job::is_free(dir) && !is_owned(dir) {
                let name = dir.file_name().unwrap_or_default().to_string_lossy();
                let other = (2..).map(|n| dir.with_file_name(format!("{name} ({n})")));
                let free = other.into_iter().find(|dir| job::is_free(dir));
                *dir = free.unwrap_or_else(|| dir.clone());
            }
        }
        Ok(found)
    }

    fn start(&self, request: InstallRequest) {
        let mut running = lock(&self.running);
        if running.as_ref().is_some_and(|r| !r.thread.is_finished()) {
            return;
        }
        // Shown before the first program starts: the checks read the disk.
        self.shared.set(InstallState::Running {
            title: request.title.clone(),
            step: 1,
            steps: 1 + request.addons.len(),
            percent: 0,
            work: match request.kind {
                DownloadKind::Archive => InstallWork::Unpacking,
                DownloadKind::Setup => InstallWork::InWindow,
                DownloadKind::Installers | DownloadKind::Program => InstallWork::Installing,
            },
        });
        let (signals, received) = mpsc::channel();
        let (shared, sender) = (Arc::clone(&self.shared), signals.clone());
        let spawned = std::thread::Builder::new()
            .name("lico-install".into())
            .spawn(move || {
                let job = Job {
                    parts: &shared.parts,
                    request: &request,
                    signals: &(sender, received),
                    report: &|state| shared.set(state),
                };
                let state = match job.run() {
                    Ok(done) => done,
                    Err(Stop::Cancelled) => InstallState::Cancelled,
                    Err(Stop::Problem(problem)) => {
                        tracing::warn!(?problem, title = request.title, "game not installed");
                        InstallState::Failed(problem)
                    }
                };
                shared.set(state);
            });
        match spawned {
            Ok(thread) => *running = Some(Running { signals, thread }),
            Err(err) => self.shared.set(InstallState::Failed(InstallProblem::Failed(
                err.to_string(),
            ))),
        }
    }

    fn cancel(&self) {
        if let Some(running) = lock(&self.running).as_ref() {
            let _ = running.signals.send(Signal::Cancel);
        }
    }

    fn state(&self) -> InstallState {
        lock(&self.shared.state).clone()
    }

    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>) {
        lock(&self.shared.listeners).push(listener);
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
