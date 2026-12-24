//! Games bought on gog.com, installed from their offline installers without Heroic:
//! `GogInstaller` (implements `GogInstall`) runs one installation at a time on a thread. `files`
//! reads the folder of downloads, `job` runs the installers, `watch` follows them, `info` finds
//! what starts the game. The result is a store-less game, launched by `native`.

mod files;
mod info;
mod job;
mod watch;

#[cfg(test)]
mod testing;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use lico_core::services::{
    GameRepository, GogInstall, GogPackage, GogProblem, GogRequest, GogState, ProcessRunner,
};

use job::{Job, Signal, Stop};

/// What the installer works with.
pub struct GogParts {
    pub runner: Arc<dyn ProcessRunner>,
    pub games: Arc<dyn GameRepository>,
    /// Folder of the default prefixes, the same as `NativeLauncher`'s.
    pub prefixes: PathBuf,
    pub steam_root: Option<PathBuf>,
    /// Folder of the installers' logs (`gog-install-<step>.log`).
    pub logs: PathBuf,
    /// Folder where games are installed by default, asked each time.
    pub games_dir: Box<dyn Fn() -> PathBuf + Send + Sync>,
}

/// Installs GOG games. Dropping it stops the installation under way.
pub struct GogInstaller {
    shared: Arc<Shared>,
    running: Mutex<Option<Running>>,
}

struct Running {
    signals: Sender<Signal>,
    thread: JoinHandle<()>,
}

struct Shared {
    parts: GogParts,
    state: Mutex<GogState>,
    listeners: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn set(&self, state: GogState) {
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

impl GogInstaller {
    pub fn new(parts: GogParts) -> Self {
        Self {
            shared: Arc::new(Shared {
                parts,
                state: Mutex::default(),
                listeners: Mutex::default(),
            }),
            running: Mutex::default(),
        }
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

impl Drop for GogInstaller {
    fn drop(&mut self) {
        self.stop();
    }
}

impl GogInstall for GogInstaller {
    fn find(&self, folder: &Path) -> Result<Vec<GogPackage>, GogProblem> {
        files::find(folder, &(self.shared.parts.games_dir)())
    }

    fn start(&self, request: GogRequest) {
        let mut running = lock(&self.running);
        if running.as_ref().is_some_and(|r| !r.thread.is_finished()) {
            return;
        }
        // Shown before the first program starts: the checks read the disk.
        self.shared.set(GogState::Running {
            title: request.title.clone(),
            step: 1,
            steps: 1 + request.addons.len(),
            percent: 0,
        });
        let (signals, received) = mpsc::channel();
        let (shared, sender) = (Arc::clone(&self.shared), signals.clone());
        let spawned = std::thread::Builder::new()
            .name("lico-gog".into())
            .spawn(move || {
                let job = Job {
                    parts: &shared.parts,
                    request: &request,
                    signals: (sender, received),
                    report: &|state| shared.set(state),
                };
                let state = match job.run() {
                    Ok(done) => done,
                    Err(Stop::Cancelled) => GogState::Cancelled,
                    Err(Stop::Problem(problem)) => {
                        tracing::warn!(?problem, title = request.title, "GOG game not installed");
                        GogState::Failed(problem)
                    }
                };
                shared.set(state);
            });
        match spawned {
            Ok(thread) => *running = Some(Running { signals, thread }),
            Err(err) => self
                .shared
                .set(GogState::Failed(GogProblem::Failed(err.to_string()))),
        }
    }

    fn cancel(&self) {
        if let Some(running) = lock(&self.running).as_ref() {
            let _ = running.signals.send(Signal::Cancel);
        }
    }

    fn state(&self) -> GogState {
        lock(&self.shared.state).clone()
    }

    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>) {
        lock(&self.shared.listeners).push(listener);
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
