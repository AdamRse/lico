//! One backup (`Job`): compares the game's files with the NAS's (`core::model::backup` decides),
//! asks the user if needed, sends what is missing file by file, checks it, and removes the older
//! version only once the installation proved the files good. GOG's installers go to `installers/<game>/`, archives to `games/`.

use std::path::{Path, PathBuf};

use lico_core::model::release::ReleaseName;
use lico_core::model::{
    BackupConflict, BackupFile, BackupPlan, plan_archive, plan_installers, replace_archive,
    replace_installers,
};
use lico_core::services::{
    BackupRequest, BackupResult, DownloadKind, RemoteError, RemoteProblem, RemoteResult, Verdict,
};

use super::BackupTarget;
use crate::library::{GAMES, INSTALLERS, archive_title};
use crate::local::local_err;

/// Why a backup did not reach its end.
pub enum End {
    Cancelled,
    /// The files are bad.
    Rejected,
    Failed(RemoteError),
}

impl From<RemoteError> for End {
    fn from(error: RemoteError) -> Self {
        Self::Failed(error)
    }
}

/// A backup to do.
pub struct Job<'a> {
    pub target: &'a BackupTarget,
    pub request: &'a BackupRequest,
    /// Told the percentage sent.
    pub progress: &'a dyn Fn(u8),
    pub cancelled: &'a dyn Fn() -> bool,
    /// What the installation showed so far; `None` = not known yet, or not being installed.
    pub verdict: &'a dyn Fn() -> Option<Verdict>,
}

/// How `Job::run` waits for others.
pub trait Wait {
    /// The user's answer: replace the NAS's copy or not, `None` = give up.
    fn answer(&mut self, conflict: BackupConflict) -> Option<bool>;
    /// How the installation ended.
    fn verdict(&mut self) -> Verdict;
}

/// The files of this PC, and where they go.
struct Files {
    folder: PathBuf,
    here: Vec<BackupFile>,
    remote: PathBuf,
}

fn wrong(detail: impl Into<String>) -> RemoteError {
    RemoteError::new(RemoteProblem::Local, detail)
}

impl Job<'_> {
    pub fn run(&self, wait: &mut dyn Wait) -> Result<BackupResult, End> {
        let files = self.files()?;
        let mut sent = Vec::new();
        match self.copy(&files, wait, &mut sent) {
            Err(End::Cancelled) if (self.verdict)() == Some(Verdict::Bad) => {
                self.remove(&files.remote, &sent)?;
                Err(End::Rejected)
            }
            end => end,
        }
    }

    /// `sent`: files put on the NAS so far.
    fn copy(
        &self,
        files: &Files,
        wait: &mut dyn Wait,
        sent: &mut Vec<String>,
    ) -> Result<BackupResult, End> {
        let there = self.there(&files.remote)?;
        let (send, remove) = match self.plan(&files.here, &there, false) {
            BackupPlan::UpToDate => return Ok(BackupResult::AlreadyThere),
            BackupPlan::NasNewer(version) => return Ok(BackupResult::NasNewer(version)),
            BackupPlan::Copy { send, remove } => (send, remove),
            BackupPlan::Ask(conflict) => {
                tracing::info!(title = self.request.title, ?conflict, "backup: asking");
                match wait.answer(conflict) {
                    None => return Err(End::Cancelled),
                    Some(false) => return Ok(BackupResult::Kept),
                    Some(true) => {}
                }
                match self.plan(&files.here, &there, true) {
                    BackupPlan::Copy { send, remove } => (send, remove),
                    _ => return Ok(BackupResult::AlreadyThere),
                }
            }
        };
        let mut trial = self.request.on_trial;
        // Both cannot be kept under the same name: only proven files take the place.
        if trial && there.iter().any(|f| send.contains(&f.name)) {
            if wait.verdict() != Verdict::Good {
                return Err(End::Cancelled);
            }
            trial = false;
        }
        self.send(files, &there, &send, sent)?;
        // The older version goes once the new one is really there, and good.
        let now = self.there(&files.remote)?;
        if let Some(lost) = files
            .here
            .iter()
            .find(|f| send.contains(&f.name) && !now.contains(f))
        {
            let detail = format!("{} is not whole on the NAS", lost.name);
            return Err(RemoteError::new(RemoteProblem::Failed, detail).into());
        }
        let verdict = if trial { wait.verdict() } else { Verdict::Good };
        match verdict {
            Verdict::Good => self.remove(&files.remote, &remove)?,
            Verdict::Unknown => tracing::info!(?remove, "backup: older version kept"),
            Verdict::Bad => return Err(End::Cancelled),
        }
        Ok(BackupResult::Sent)
    }

    fn files(&self) -> RemoteResult<Files> {
        let first = self.request.files.first();
        let folder = first
            .and_then(|f| f.parent())
            .ok_or_else(|| wrong("nothing to save"))?;
        let mut here = Vec::new();
        for file in &self.request.files {
            let name = file.file_name().and_then(|n| n.to_str());
            let name = name.filter(|_| file.parent() == Some(folder));
            let name = name.ok_or_else(|| wrong(file.display().to_string()))?;
            let meta = std::fs::metadata(file).map_err(|e| local_err(file, &e))?;
            here.push(BackupFile {
                name: name.to_owned(),
                size: meta.len(),
            });
        }
        let root = &self.target.root;
        let remote = match self.request.kind {
            DownloadKind::Archive => root.join(GAMES),
            DownloadKind::Setup | DownloadKind::Program => return Err(wrong("not a download")),
            DownloadKind::Installers => {
                // The game's name is the shortest: its add-ons' start with it.
                let game = here
                    .iter()
                    .filter_map(|f| ReleaseName::of_installer(&f.name))
                    .min_by_key(|n| n.words.len())
                    .ok_or_else(|| wrong("no installer"))?;
                root.join(INSTALLERS)
                    .join(crate::library::folder_name(&game.words.join(" ")))
            }
        };
        Ok(Files {
            folder: folder.to_owned(),
            here,
            remote,
        })
    }

    fn there(&self, remote: &Path) -> RemoteResult<Vec<BackupFile>> {
        let entries = self.target.remote.list(remote)?.into_iter();
        let files = entries.filter(|e| !e.is_dir).map(|e| BackupFile {
            name: e.name,
            size: e.size,
        });
        Ok(files.collect())
    }

    /// `replace`: the user chose this PC's copy.
    fn plan(&self, here: &[BackupFile], there: &[BackupFile], replace: bool) -> BackupPlan {
        match (self.request.kind, here) {
            (DownloadKind::Archive, [file]) => {
                let titled = |f: &BackupFile| Some((f.clone(), archive_title(&f.name)?));
                let there: Vec<_> = there.iter().filter_map(titled).collect();
                let title = archive_title(&file.name).unwrap_or_default();
                let decide = if replace {
                    replace_archive
                } else {
                    plan_archive
                };
                decide((file, &title), &there)
            }
            _ if replace => replace_installers(here, there),
            _ => plan_installers(here, there),
        }
    }

    fn send(
        &self,
        files: &Files,
        there: &[BackupFile],
        names: &[String],
        sent: &mut Vec<String>,
    ) -> Result<(), End> {
        let todo: Vec<&BackupFile> = files
            .here
            .iter()
            .filter(|f| names.contains(&f.name))
            .collect();
        let total: u64 = todo.iter().map(|f| f.size).sum::<u64>().max(1);
        let mut before = 0;
        (self.progress)(0);
        for file in todo {
            if (self.cancelled)() || (self.verdict)() == Some(Verdict::Bad) {
                return Err(End::Cancelled);
            }
            // No copy replaces a file by itself (it could be a newer one): here it was decided.
            if there.iter().any(|f| f.name == file.name) {
                self.remove(&files.remote, std::slice::from_ref(&file.name))?;
            }
            let names = [file.name.clone()];
            let remote = &self.target.remote;
            remote.push_files(&files.folder, &names, &files.remote, &mut |p| {
                let done = before + file.size / 100 * u64::from(p.percent);
                (self.progress)(u8::try_from(done * 100 / total).unwrap_or(100));
            })?;
            sent.push(file.name.clone());
            before += file.size;
        }
        Ok(())
    }

    fn remove(&self, remote: &Path, names: &[String]) -> RemoteResult<()> {
        if names.is_empty() {
            return Ok(());
        }
        tracing::info!(folder = %remote.display(), ?names, "backup: removing replaced files");
        let paths: Vec<PathBuf> = names.iter().map(|n| remote.join(n)).collect();
        self.target.remote.delete(&paths)
    }
}
