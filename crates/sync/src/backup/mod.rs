//! `BackupWorker` (implements `GameBackup`): saves downloaded games on the NAS on its own thread
//! and with its own connection, so that neither the installation nor the saves wait for it (and
//! the other way round). Blocked on its channel when idle; ends when lico drops it. `job` does
//! one backup.

mod job;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lico_core::model::BackupConflict;
use lico_core::services::{
    BackupRequest, BackupState, GameBackup, RemoteError, RemoteProblem, RemoteStorage,
};

use job::{End, Job};

/// Where backups go.
pub struct BackupTarget {
    /// Not shared with the NAS thread.
    pub remote: Arc<dyn RemoteStorage>,
    /// lico's folder on the NAS.
    pub root: PathBuf,
}

/// Gives the target from the current settings; `None` = NAS off.
pub type BackupBuild = Box<dyn Fn() -> Option<BackupTarget> + Send>;

enum Message {
    Start(BackupRequest),
    Answer(bool),
    Cancel,
}

/// Handle to the backup thread.
pub struct BackupWorker {
    sender: Sender<Message>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<BackupState>,
    listeners: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
    /// The backup under way must stop.
    cancelled: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a backup is under way.
fn active(state: &BackupState) -> bool {
    matches!(
        state,
        BackupState::Looking { .. } | BackupState::Sending { .. } | BackupState::Asking { .. }
    )
}

impl Shared {
    fn set(&self, state: BackupState) {
        {
            let mut current = lock(&self.state);
            if *current == state {
                return;
            }
            *current = state;
        }
        self.tell();
    }

    fn tell(&self) {
        for listener in lock(&self.listeners).iter() {
            listener();
        }
    }
}

impl BackupWorker {
    /// Starts the backup thread.
    pub fn start(build: BackupBuild) -> std::io::Result<Self> {
        let (sender, messages) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let state = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("lico-backup".into())
            .spawn(move || run(&build, &messages, &state))?;
        Ok(Self { sender, shared })
    }

    fn send(&self, message: Message) {
        if self.sender.send(message).is_err() {
            tracing::warn!("backup thread is gone");
        }
    }
}

fn run(build: &BackupBuild, messages: &Receiver<Message>, shared: &Shared) {
    // Asked while another one was waiting for an answer.
    let mut waiting = std::collections::VecDeque::new();
    loop {
        let request = match waiting.pop_front() {
            Some(request) => request,
            None => match messages.recv() {
                Ok(Message::Start(request)) => request,
                // Come too late.
                Ok(Message::Answer(_) | Message::Cancel) => continue,
                Err(_) => break,
            },
        };
        let title = request.title.clone();
        shared.set(BackupState::Looking {
            title: title.clone(),
        });
        let mut ask = |conflict: BackupConflict| {
            shared.set(BackupState::Asking {
                title: title.clone(),
                conflict,
            });
            loop {
                match messages.recv() {
                    Ok(Message::Answer(replace)) => return Some(replace),
                    Ok(Message::Start(request)) => waiting.push_back(request),
                    Ok(Message::Cancel) | Err(_) => return None,
                }
            }
        };
        let end = match build() {
            Some(target) => Job {
                target: &target,
                request: &request,
                progress: &|percent| {
                    shared.set(BackupState::Sending {
                        title: title.clone(),
                        percent,
                        stopping: shared.cancelled.load(Ordering::SeqCst),
                    });
                },
                cancelled: &|| shared.cancelled.load(Ordering::SeqCst),
            }
            .run(&mut ask),
            None => {
                let error = RemoteError::new(RemoteProblem::NotConfigured, "NAS disabled");
                Err(End::Failed(error))
            }
        };
        shared.cancelled.store(false, Ordering::SeqCst);
        shared.set(match end {
            Ok(result) => {
                tracing::info!(title, ?result, "game backup done");
                BackupState::Done { title, result }
            }
            Err(End::Cancelled) => BackupState::Cancelled { title },
            Err(End::Failed(error)) => {
                tracing::warn!(title, %error, "game not saved on the NAS");
                BackupState::Failed { title, error }
            }
        });
    }
    tracing::debug!("backup thread ended");
}

impl GameBackup for BackupWorker {
    fn start(&self, request: BackupRequest) {
        // Shown before the thread takes it, unless it is busy with another one.
        if !active(&lock(&self.shared.state)) {
            self.shared.set(BackupState::Looking {
                title: request.title.clone(),
            });
        }
        self.send(Message::Start(request));
    }

    fn answer(&self, replace: bool) {
        self.send(Message::Answer(replace));
    }

    fn cancel(&self) {
        {
            let mut state = lock(&self.shared.state);
            if !active(&state) {
                return;
            }
            self.shared.cancelled.store(true, Ordering::SeqCst);
            if let BackupState::Sending { stopping, .. } = &mut *state {
                *stopping = true;
            }
        }
        self.shared.tell();
        self.send(Message::Cancel);
    }

    fn state(&self) -> BackupState {
        lock(&self.shared.state).clone()
    }

    fn listen(&self, listener: Box<dyn Fn() + Send + Sync>) {
        lock(&self.shared.listeners).push(listener);
    }
}

#[cfg(test)]
mod tests;
