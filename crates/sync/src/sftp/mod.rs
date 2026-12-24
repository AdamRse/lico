//! `SftpRemote`: `RemoteStorage` with SFTP through the system's `ssh` (D073). Works with a NAS
//! account limited to one folder and without a shell. One connection serves every call until
//! this is dropped. Files are written apart (`PARTIAL_DIR`), dated, then renamed, so what is in
//! place is always whole, and an interrupted file goes on where it stopped (`copy`).

mod client;
mod copy;
mod link;
mod proto;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use lico_core::model::FileStamp;
use lico_core::services::{
    RemoteEntry, RemoteError, RemoteProblem, RemoteResult, RemoteStorage, TransferOptions,
    TransferProgress, TransferReport,
};

use crate::explain;
use crate::local::{local_err, local_problem, skipped, stamps, stamps_of, to_copy};
use crate::ssh::{SshSettings, remote_path};
use client::{Client, SftpError, SftpResult};
use copy::Progress;
use link::Link;

/// File written then removed by the connection test.
const TEST_FILE: &str = ".lico-test";

/// SFTP over ssh.
pub struct SftpRemote {
    settings: SshSettings,
    /// Environment of ssh (who gives the password).
    env: Vec<(String, String)>,
    session: Mutex<Option<(Client, Link)>>,
}

/// The error of an operation on `path`, for the user.
fn refused(path: &Path, err: &SftpError) -> RemoteError {
    let problem = match err {
        SftpError::Refused { code, .. } if *code == proto::status::PERMISSION_DENIED => {
            RemoteProblem::Denied
        }
        SftpError::Local(e) => {
            return RemoteError::new(local_problem(e), e.to_string());
        }
        _ => RemoteProblem::Failed,
    };
    RemoteError::new(problem, format!("{}: {err}", path.display()))
}

fn remote(path: &Path) -> PathBuf {
    PathBuf::from(remote_path(path))
}

impl SftpRemote {
    pub fn new(settings: SshSettings, env: Vec<(String, String)>) -> Self {
        Self {
            settings,
            env,
            session: Mutex::new(None),
        }
    }

    fn connect(&self) -> RemoteResult<(Client, Link)> {
        let s = &self.settings;
        let mut args = s.options();
        args.extend(["-s".into(), s.host.clone(), "sftp".into()]);
        tracing::debug!(program = s.ssh, ?args, "SFTP connection");
        let (link, (input, output)) = Link::open(&s.ssh, &args, &self.env)
            .map_err(|e| RemoteError::new(RemoteProblem::NoTool, format!("{}: {e}", s.ssh)))?;
        match Client::start(input, output) {
            Ok(client) => Ok((client, link)),
            Err(err) => Err(Self::lost(link, &err)),
        }
    }

    /// Why the conversation ended, from ssh's own words.
    fn lost(link: Link, err: &SftpError) -> RemoteError {
        let (code, stderr) = link.ended();
        let detail = match explain::detail(&stderr) {
            text if text.is_empty() => err.to_string(),
            text => text,
        };
        RemoteError::new(explain::problem(code, &stderr), detail)
    }

    /// Runs `work` in the conversation, opened if needed. `path` names what failed.
    fn with<T>(
        &self,
        path: &Path,
        work: impl FnOnce(&mut Client) -> SftpResult<T>,
    ) -> RemoteResult<T> {
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut client, link) = match session.take() {
            Some(open) => open,
            None => self.connect()?,
        };
        match work(&mut client) {
            Err(err @ SftpError::Closed(_)) => {
                drop(client);
                Err(Self::lost(link, &err))
            }
            other => {
                *session = Some((client, link));
                other.map_err(|err| refused(path, &err))
            }
        }
    }

    /// Creates folder `path` and its parents.
    fn make_dirs(&self, path: &Path) -> RemoteResult<()> {
        self.with(path, |client| copy::make_dirs(client, path))
            .map_err(|mut err| {
                // Many NAS only answer "failure" here.
                if err.problem == RemoteProblem::Failed {
                    err.problem = RemoteProblem::Denied;
                }
                err
            })
    }

    /// Sends `files` of `local` into `folder`.
    fn send(
        &self,
        local: &Path,
        folder: &Path,
        files: Vec<FileStamp>,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        let report = copy::report(&files);
        self.make_dirs(folder)?;
        let mut progress = Progress::new(report.bytes, progress);
        for (dir, files) in copy::by_folder(files) {
            let target = folder.join(&dir);
            self.make_dirs(&target)?;
            self.with(&target, |client| {
                copy::send_folder(client, local, folder, &dir, &files, &mut progress)
            })?;
        }
        Ok(report)
    }
}

impl RemoteStorage for SftpRemote {
    fn name(&self) -> &str {
        "sftp"
    }

    fn check(&self, folder: &Path) -> RemoteResult<()> {
        let folder = remote(folder);
        self.make_dirs(&folder)?;
        let file = folder.join(TEST_FILE);
        self.with(&file, |client| {
            let handle = client.open_write(&file)?;
            client.close(handle)?;
            client.remove(&file)
        })
    }

    fn push(
        &self,
        local: &Path,
        folder: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        if !local.is_dir() {
            return Err(RemoteError::new(
                RemoteProblem::Local,
                format!("{} is not a folder", local.display()),
            ));
        }
        let folder = remote(folder);
        let files = stamps(local).map_err(|e| local_err(local, &e))?;
        let there = self.with(&folder, |client| copy::tree(client, &folder))?;
        let files = to_copy(files, &there);
        if options.dry_run {
            return Ok(copy::report(&files));
        }
        self.send(local, &folder, files, progress)
    }

    fn push_files(
        &self,
        local: &Path,
        names: &[String],
        folder: &Path,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        let folder = remote(folder);
        let files = stamps_of(local, names).map_err(|e| local_err(local, &e))?;
        let there = self.with(&folder, |client| copy::tree(client, &folder))?;
        self.send(local, &folder, to_copy(files, &there), progress)
    }

    fn pull(
        &self,
        folder: &Path,
        local: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        let folder = remote(folder);
        let there = self.with(&folder, |client| copy::tree(client, &folder))?;
        let here = stamps(local).map_err(|e| local_err(local, &e))?;
        let files = to_copy(there, &here);
        let report = copy::report(&files);
        if options.dry_run {
            return Ok(report);
        }
        let mut progress = Progress::new(report.bytes, progress);
        for (dir, files) in copy::by_folder(files) {
            let source = folder.join(&dir);
            self.with(&source, |client| {
                copy::fetch_folder(client, &folder, local, &dir, &files, &mut progress)
            })?;
        }
        Ok(report)
    }

    fn pull_file(
        &self,
        file: &Path,
        local: &Path,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<()> {
        let file = remote(file);
        self.with(&file, |client| {
            let attrs = client.stat(&file)?;
            let mut progress = Progress::new(attrs.size, progress);
            copy::fetch_file(client, &file, local, &mut progress)
        })
    }

    fn tree(&self, folder: &Path) -> RemoteResult<Vec<FileStamp>> {
        let folder = remote(folder);
        self.with(&folder, |client| copy::tree(client, &folder))
    }

    fn list(&self, folder: &Path) -> RemoteResult<Vec<RemoteEntry>> {
        let folder = remote(folder);
        let found = self.with(&folder, |client| copy::entries(client, &folder))?;
        let mut entries: Vec<RemoteEntry> = found
            .into_iter()
            .map(|(name, attrs)| RemoteEntry {
                name: name.to_string_lossy().into_owned(),
                is_dir: attrs.is_dir(),
                size: attrs.size,
                modified: attrs.time(),
            })
            .filter(|e| !skipped(&e.name))
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    fn delete(&self, files: &[PathBuf]) -> RemoteResult<()> {
        for file in files {
            let file = remote(file);
            self.with(&file, |client| match client.remove(&file) {
                Err(err) if !err.is_missing() => Err(err),
                _ => Ok(()),
            })?;
        }
        Ok(())
    }
}
