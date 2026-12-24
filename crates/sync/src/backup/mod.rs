//! `BackupWorker` (implements `GameBackup`): saves downloaded games on the NAS on its own thread
//! and with its own connection, so that neither the installation nor the saves wait for it (and
//! the other way round). Blocked on its channel when idle; ends when lico drops it. `job` does
//! one backup.

mod job;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lico_core::model::BackupConflict;
use lico_core::services::{
    BackupRequest, BackupState, GameBackup, RemoteError, RemoteProblem, RemoteStorage, Verdict,
};

use job::{End, Job, Wait};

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
    /// `Shared::trials` changed.
    Judged,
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
    /// Games being installed, by first file, and how it ended.
    trials: Mutex<HashMap<PathBuf, Option<Verdict>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a backup is under way.
fn active(state: &BackupState) -> bool {
    matches!(
        state,
        BackupState::Looking { .. }
            | BackupState::Sending { .. }
            | BackupState::Waiting { .. }
            | BackupState::Asking { .. }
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

    fn verdict(&self, file: Option<&PathBuf>) -> Option<Verdict> {
        *lock(&self.trials).get(file?)?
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

/// What the thread waits for in the middle of a backup.
struct Waiting<'a> {
    title: &'a str,
    /// Key of `Shared::trials`.
    file: Option<&'a PathBuf>,
    messages: &'a Receiver<Message>,
    shared: &'a Shared,
    /// Asked meanwhile.
    queue: &'a mut VecDeque<BackupRequest>,
}

impl Wait for Waiting<'_> {
    fn answer(&mut self, conflict: BackupConflict) -> Option<bool> {
        self.shared.set(BackupState::Asking {
            title: self.title.to_owned(),
            conflict,
        });
        loop {
            if self.shared.verdict(self.file) == Some(Verdict::Bad) {
                return None;
            }
            match self.messages.recv() {
                Ok(Message::Answer(replace)) => return Some(replace),
                Ok(Message::Start(request)) => self.queue.push_back(request),
                Ok(Message::Judged) => {}
                Ok(Message::Cancel) | Err(_) => return None,
            }
        }
    }

    fn verdict(&mut self) -> Verdict {
        loop {
            if let Some(verdict) = self.shared.verdict(self.file) {
                return verdict;
            }
            self.shared.set(BackupState::Waiting {
                title: self.title.to_owned(),
            });
            match self.messages.recv() {
                Ok(Message::Start(request)) => self.queue.push_back(request),
                Ok(_) => {}
                Err(_) => return Verdict::Unknown,
            }
        }
    }
}

fn run(build: &BackupBuild, messages: &Receiver<Message>, shared: &Shared) {
    // Asked while another one was waiting.
    let mut queue = VecDeque::new();
    loop {
        let request = match queue.pop_front() {
            Some(request) => request,
            None => match messages.recv() {
                Ok(Message::Start(request)) => request,
                // Come too late.
                Ok(Message::Answer(_) | Message::Judged | Message::Cancel) => continue,
                Err(_) => break,
            },
        };
        let title = request.title.clone();
        let file = request.files.first();
        shared.set(BackupState::Looking {
            title: title.clone(),
        });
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
                verdict: &|| shared.verdict(file),
            }
            .run(&mut Waiting {
                title: &title,
                file,
                messages,
                shared,
                queue: &mut queue,
            }),
            None => {
                let error = RemoteError::new(RemoteProblem::NotConfigured, "NAS disabled");
                Err(End::Failed(error))
            }
        };
        shared.cancelled.store(false, Ordering::SeqCst);
        if let Some(file) = file.filter(|_| request.on_trial) {
            lock(&shared.trials).remove(file);
        }
        shared.set(match end {
            Ok(result) => {
                tracing::info!(title, ?result, "game backup done");
                BackupState::Done { title, result }
            }
            Err(End::Cancelled) => BackupState::Cancelled { title },
            Err(End::Rejected) => {
                tracing::warn!(title, "bad files, not kept on the NAS");
                BackupState::Rejected { title }
            }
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
        if let Some(file) = request.files.first().filter(|_| request.on_trial) {
            lock(&self.shared.trials).insert(file.clone(), None);
        }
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

    fn judge(&self, file: &Path, verdict: Verdict) {
        if let Some(trial) = lock(&self.shared.trials).get_mut(file) {
            *trial = Some(verdict);
        }
        self.send(Message::Judged);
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
