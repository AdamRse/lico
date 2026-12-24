//! `NasWorker`: the NAS thread. Runs `NasJob`s one at a time (blocked on its channel when idle,
//! ends when lico drops the worker), rebuilding the NAS services from the current settings for
//! each job (`build`), so settings changed in the desktop apply at once. Reports `NasEvent`s to
//! the UI's listener. Also a `GameHooks`: after a game, its saves are sent.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};

use lico_core::model::{Game, GameId, SyncState};
use lico_core::services::{
    GameHooks, NasControl, NasEvent, NasJob, RemoteError, RemoteProblem, RemoteResult,
    TransferOptions,
};

use crate::{LibrarySync, SaveSync};

/// NAS services for one job.
pub struct NasSetup {
    pub saves: SaveSync,
    pub library: LibrarySync,
}

/// Builds the NAS services from the current settings; `None` = NAS off.
pub type NasBuild = Box<dyn Fn() -> Option<NasSetup> + Send>;
type Listener = Box<dyn Fn(NasEvent) + Send + Sync>;
type SharedListener = Arc<Mutex<Option<Listener>>>;

/// Handle to the NAS thread.
pub struct NasWorker {
    sender: Sender<NasJob>,
    listener: SharedListener,
}

fn not_configured(what: &str) -> RemoteError {
    RemoteError::new(RemoteProblem::NotConfigured, what)
}

impl NasWorker {
    /// Starts the NAS thread.
    pub fn start(build: NasBuild) -> std::io::Result<Self> {
        let (sender, jobs) = mpsc::channel();
        let listener: SharedListener = Arc::default();
        let events = Arc::clone(&listener);
        std::thread::Builder::new()
            .name("lico-nas".into())
            .spawn(move || run(&build, &jobs, &events))?;
        Ok(Self { sender, listener })
    }
}

fn emit(listener: &SharedListener, event: NasEvent) {
    let guard = listener.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(listen) = guard.as_ref() {
        listen(event);
    }
}

fn run(build: &NasBuild, jobs: &Receiver<NasJob>, listener: &SharedListener) {
    while let Ok(job) = jobs.recv() {
        emit(listener, NasEvent::Busy(true));
        let send = |e| emit(listener, e);
        match build() {
            Some(setup) => do_job(&setup, job, &send),
            None => refuse(job, &send),
        }
        emit(listener, NasEvent::Busy(false));
    }
    tracing::debug!("NAS thread ended");
}

/// Answers a job while the NAS is off.
fn refuse(job: NasJob, send: &dyn Fn(NasEvent)) {
    let err = not_configured("NAS disabled");
    match job {
        NasJob::Check => send(NasEvent::Checked(Err(err))),
        NasJob::Items => send(NasEvent::Items(Err(err))),
        NasJob::Fetch(_) | NasJob::FetchAll | NasJob::TakeRemote(_) => {
            send(NasEvent::Fetched(Err(err)))
        }
        NasJob::Transfer {
            item,
            direction,
            dry_run,
        } => send(NasEvent::Transferred {
            item,
            direction,
            dry_run,
            result: Err(err),
            installed: None,
        }),
        NasJob::SyncGame(_) | NasJob::SyncWaiting | NasJob::KeepLocal(_) => {}
    }
}

fn game(saves: &SaveSync, id: &GameId) -> RemoteResult<Game> {
    saves
        .games
        .game(id)
        .ok()
        .flatten()
        .ok_or_else(|| RemoteError::new(RemoteProblem::Local, format!("unknown game {id}")))
}

fn do_job(setup: &NasSetup, job: NasJob, send: &dyn Fn(NasEvent)) {
    let saves = &setup.saves;
    match job {
        NasJob::Check => send(NasEvent::Checked(setup.library.prepare())),
        NasJob::SyncGame(id) => {
            if let Ok(game) = game(saves, &id) {
                send(NasEvent::State(saves.mark_pending(&id)));
                send(NasEvent::State(saves.sync_game(&game)));
            }
        }
        NasJob::SyncWaiting => sync_waiting(saves, send),
        NasJob::KeepLocal(id) => {
            if let Ok(game) = game(saves, &id) {
                send(NasEvent::State(saves.keep_local(&game)));
            }
        }
        NasJob::TakeRemote(id) => {
            let result = game(saves, &id).and_then(|g| saves.take_remote(&g));
            match result {
                Ok(state) => {
                    send(NasEvent::State(state));
                    send(NasEvent::Fetched(Ok(1)));
                }
                Err(err) => send(NasEvent::Fetched(Err(err))),
            }
        }
        NasJob::Fetch(id) => send(NasEvent::Fetched(
            game(saves, &id).and_then(|g| saves.fetch(&g)),
        )),
        NasJob::FetchAll => send(NasEvent::Fetched(saves.fetch_all())),
        NasJob::Items => send(NasEvent::Items(setup.library.items())),
        NasJob::Transfer {
            item,
            direction,
            dry_run,
        } => {
            let mut last = None;
            let options = TransferOptions { dry_run };
            let result = setup.library.transfer(&item, direction, options, &mut |p| {
                // One event per percent is plenty for a progress bar.
                if last != Some(p.percent) {
                    last = Some(p.percent);
                    send(NasEvent::Progress(p));
                }
            });
            let (result, installed) = match result {
                Ok(done) => (Ok(done.report), done.installed),
                Err(err) => (Err(err), None),
            };
            send(NasEvent::Transferred {
                item,
                direction,
                dry_run,
                result,
                installed,
            });
        }
    }
}

/// Sends every waiting game, then looks for newer saves on the NAS; stops at once when it does
/// not answer.
fn sync_waiting(saves: &SaveSync, send: &dyn Fn(NasEvent)) {
    let waiting = saves.waiting();
    if let Err(err) = saves.remote.check(&saves.root) {
        tracing::info!(%err, waiting = waiting.len(), "NAS not reachable: saves wait");
        send(NasEvent::Synced {
            sent: 0,
            waiting: waiting.len(),
        });
        return;
    }
    let mut sent = 0;
    for game in &waiting {
        let state = saves.sync_game(game);
        if state.state == SyncState::Synced {
            sent += 1;
        }
        send(NasEvent::State(state));
    }
    match saves.look_for_newer() {
        Ok(found) => found
            .into_iter()
            .for_each(|state| send(NasEvent::State(state))),
        Err(err) => tracing::info!(%err, "cannot look for newer saves"),
    }
    send(NasEvent::Synced {
        sent,
        waiting: waiting.len() - sent,
    });
}

impl NasControl for NasWorker {
    fn request(&self, job: NasJob) {
        if self.sender.send(job).is_err() {
            tracing::warn!("NAS thread is gone");
        }
    }

    fn listen(&self, listener: Box<dyn Fn(NasEvent) + Send + Sync>) {
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    }
}

impl GameHooks for NasWorker {
    fn before_launch(&self, _: &Game) {}

    fn after_end(&self, game: &Game) {
        self.request(NasJob::SyncGame(game.id.clone()));
    }
}

#[cfg(test)]
mod tests;
