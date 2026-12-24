//! `RsyncRemote`: `RemoteStorage` with rsync over SSH. Transfers are differential, resumable
//! (`--partial-dir`), report progress and give up after a time limit. Only rsync itself is run
//! on the NAS, never a shell command: a NAS may accept rsync from an account without a shell
//! (D073). So folders are made and files deleted with rsync too.

mod parse;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use lico_core::model::FileStamp;
use lico_core::services::{
    RemoteEntry, RemoteError, RemoteProblem, RemoteResult, RemoteStorage, TransferOptions,
    TransferProgress, TransferReport,
};

use crate::explain;
use crate::local::{PARTIAL_DIR, SKIPPED, local_err, skipped};
use crate::runner::{CommandOutput, CommandRunner};
use crate::ssh::{SshSettings, remote_path, sh_quote};

/// Files deleted per command (keeps the command line short).
const DELETE_BATCH: usize = 100;

/// File written then removed by the connection test.
const TEST_FILE: &str = ".lico-test";

/// rsync over SSH.
pub struct RsyncRemote {
    pub settings: SshSettings,
    pub runner: Arc<dyn CommandRunner>,
    /// Empty folders and small files to send are prepared there.
    pub scratch: PathBuf,
}

/// Local folder as rsync's "content of" source/destination.
fn local_spec(path: &Path) -> String {
    format!("{}/", path.to_string_lossy().trim_end_matches('/'))
}

/// `name` as an rsync filter matching only it, at the top of the folder.
fn exactly(name: &str) -> String {
    let mut pattern = String::from("/");
    for c in name.chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern
}

impl RsyncRemote {
    /// rsync's `-e` value: ssh and its options, quoted where needed (rsync splits on spaces).
    fn rsh(&self) -> String {
        std::iter::once(self.settings.ssh.clone())
            .chain(self.settings.options())
            .map(|a| {
                if a.contains(|c: char| c.is_whitespace() || c == '\'' || c == '"') {
                    sh_quote(&a)
                } else {
                    a
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// `host:path` for rsync (IPv6 addresses in brackets).
    fn file_spec(&self, path: &Path) -> String {
        let host = &self.settings.host;
        let path = remote_path(path);
        if host.contains(':') {
            format!("[{host}]:{path}")
        } else {
            format!("{host}:{path}")
        }
    }

    /// `host:path/`: the content of a folder.
    fn folder_spec(&self, path: &Path) -> String {
        format!("{}/", self.file_spec(path).trim_end_matches('/'))
    }

    /// Runs rsync with `args` after the connection options.
    fn rsync(&self, args: Vec<String>, line: &mut dyn FnMut(&str)) -> RemoteResult<CommandOutput> {
        let mut all = vec![
            "--no-human-readable".to_owned(),
            // Names as they are, not escaped.
            "--8-bit-output".into(),
            format!("--timeout={}", self.settings.timeout_secs()),
            "-e".into(),
            self.rsh(),
        ];
        all.extend(args);
        tracing::debug!(args = ?all, "rsync");
        self.runner
            .run("rsync", &all, line)
            .map_err(|e| RemoteError::new(RemoteProblem::NoTool, format!("rsync: {e}")))
    }

    fn failure(out: &CommandOutput) -> RemoteError {
        let err = RemoteError::new(
            explain::problem(out.code, &out.stderr),
            explain::detail(&out.stderr),
        );
        tracing::debug!(code = ?out.code, %err, "rsync failed");
        err
    }

    /// Whether the command failed only because the folder does not exist.
    fn missing(out: &CommandOutput) -> bool {
        !out.success()
            && parse::is_missing(&out.stderr)
            && explain::problem(out.code, &out.stderr) == RemoteProblem::Failed
    }

    /// Common options of a transfer.
    fn transfer_args(options: TransferOptions) -> Vec<String> {
        let mut args: Vec<String> = [
            // Recursive, links, permissions (game executables), times; no owner/group (NAS).
            "-rlpt",
            // Never replaces a newer file; dates one second apart are the same.
            "--update",
            "--modify-window=1",
            "--info=progress2",
            // Whole list first: the percentage is of the whole transfer.
            "--no-inc-recursive",
            "--stats",
        ]
        .map(String::from)
        .into();
        args.push(format!("--partial-dir={PARTIAL_DIR}"));
        args.extend(SKIPPED.map(|name| format!("--exclude={name}/")));
        if options.dry_run {
            args.push("--dry-run".into());
        }
        args
    }

    fn transfer(
        &self,
        mut args: Vec<String>,
        from: String,
        to: String,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<CommandOutput> {
        args.extend([from, to]);
        self.rsync(args, &mut |line| {
            if let Some(p) = parse::progress(line) {
                progress(p);
            }
        })
    }

    /// Listing of a folder; `None` when it does not exist.
    fn listing(&self, folder: &Path, recursive: bool) -> RemoteResult<Option<Vec<RemoteEntry>>> {
        let mut args = vec!["--list-only".to_owned()];
        if recursive {
            args.push("-r".into());
        }
        args.extend(SKIPPED.map(|name| format!("--exclude={name}/")));
        args.push(self.folder_spec(folder));
        let out = self.rsync(args, &mut |_| {})?;
        if out.success() {
            Ok(Some(parse::listing(&out.stdout)))
        } else if Self::missing(&out) {
            Ok(None)
        } else {
            Err(Self::failure(&out))
        }
    }

    /// An empty folder of the scratch folder.
    fn empty(&self, name: &str) -> RemoteResult<PathBuf> {
        let dir = self.scratch.join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| local_err(&dir, &e))?;
        Ok(dir)
    }

    /// Creates folder `remote` and its missing parents, by sending empty folders to the
    /// deepest one that exists.
    fn make_dirs(&self, remote: &Path) -> RemoteResult<()> {
        let path = PathBuf::from(remote_path(remote));
        let mut base = path.clone();
        let mut missing: Vec<_> = Vec::new();
        while self.listing(&base, false)?.is_none() {
            let Some(name) = base.file_name().map(ToOwned::to_owned) else {
                break;
            };
            missing.push(name);
            base.pop();
            if !base.components().any(|c| matches!(c, Component::Normal(_))) {
                break;
            }
        }
        if missing.is_empty() {
            return Ok(());
        }
        let skeleton = self.empty("new-folders")?;
        let new: PathBuf = missing.iter().rev().collect();
        let dir = skeleton.join(new);
        fs::create_dir_all(&dir).map_err(|e| local_err(&dir, &e))?;
        self.simple(vec![
            "-r".into(),
            local_spec(&skeleton),
            self.folder_spec(&base),
        ])
    }

    /// Runs a command whose output does not matter.
    fn simple(&self, args: Vec<String>) -> RemoteResult<()> {
        let out = self.rsync(args, &mut |_| {})?;
        if out.success() {
            Ok(())
        } else {
            Err(Self::failure(&out))
        }
    }
}

impl RemoteStorage for RsyncRemote {
    fn name(&self) -> &str {
        "rsync"
    }

    fn check(&self, remote: &Path) -> RemoteResult<()> {
        self.make_dirs(remote)?;
        let dir = self.empty("test")?;
        let file = dir.join(TEST_FILE);
        fs::write(&file, "").map_err(|e| local_err(&file, &e))?;
        self.simple(vec![
            "-r".into(),
            local_spec(&dir),
            self.folder_spec(remote),
        ])?;
        self.delete(&[remote.join(TEST_FILE)])
    }

    fn push(
        &self,
        local: &Path,
        remote: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        if !local.is_dir() {
            return Err(RemoteError::new(
                RemoteProblem::Local,
                format!("{} is not a folder", local.display()),
            ));
        }
        // rsync creates the last folder by itself, and nothing in a dry run.
        if !options.dry_run
            && let Some(parent) = remote.parent().filter(|p| p.file_name().is_some())
        {
            self.make_dirs(parent)?;
        }
        let out = self.transfer(
            Self::transfer_args(options),
            local_spec(local),
            self.folder_spec(remote),
            progress,
        )?;
        if out.success() {
            Ok(parse::stats(&out.stdout))
        } else if options.dry_run && Self::missing(&out) {
            // Its parent does not exist yet either: everything would be sent.
            let files = crate::local::stamps(local).map_err(|e| local_err(local, &e))?;
            Ok(TransferReport {
                files: files.len() as u64,
                bytes: files.iter().map(|f| f.size).sum(),
            })
        } else {
            Err(Self::failure(&out))
        }
    }

    fn push_files(
        &self,
        local: &Path,
        names: &[String],
        remote: &Path,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        if names.is_empty() {
            return Ok(TransferReport::default());
        }
        self.make_dirs(remote)?;
        let mut args = Self::transfer_args(TransferOptions::default());
        args.extend(names.iter().map(|n| format!("--include={}", exactly(n))));
        args.push("--exclude=*".into());
        let (from, to) = (local_spec(local), self.folder_spec(remote));
        let out = self.transfer(args, from, to, progress)?;
        if out.success() {
            Ok(parse::stats(&out.stdout))
        } else {
            Err(Self::failure(&out))
        }
    }

    fn pull(
        &self,
        remote: &Path,
        local: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        if !options.dry_run {
            fs::create_dir_all(local).map_err(|e| local_err(local, &e))?;
        }
        let out = self.transfer(
            Self::transfer_args(options),
            self.folder_spec(remote),
            local_spec(local),
            progress,
        )?;
        if out.success() {
            Ok(parse::stats(&out.stdout))
        } else if Self::missing(&out) {
            // Nothing on the NAS yet.
            Ok(TransferReport::default())
        } else {
            Err(Self::fetching(&out))
        }
    }

    fn pull_file(
        &self,
        remote: &Path,
        local: &Path,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<()> {
        if let Some(dir) = local.parent() {
            fs::create_dir_all(dir).map_err(|e| local_err(dir, &e))?;
        }
        let mut args = Self::transfer_args(TransferOptions::default());
        args.retain(|a| a != "--update");
        let to = local.to_string_lossy().into_owned();
        let out = self.transfer(args, self.file_spec(remote), to, progress)?;
        if out.success() {
            Ok(())
        } else {
            Err(Self::fetching(&out))
        }
    }

    fn tree(&self, remote: &Path) -> RemoteResult<Vec<FileStamp>> {
        let entries = self.listing(remote, true)?.unwrap_or_default();
        Ok(entries
            .into_iter()
            .filter(|e| !e.is_dir)
            .map(|e| FileStamp {
                path: e.name.into(),
                size: e.size,
                modified: e.modified,
            })
            .collect())
    }

    fn list(&self, remote: &Path) -> RemoteResult<Vec<RemoteEntry>> {
        let mut entries = self.listing(remote, false)?.unwrap_or_default();
        entries.retain(|e| !skipped(&e.name));
        Ok(entries)
    }

    fn delete(&self, files: &[PathBuf]) -> RemoteResult<()> {
        if files.is_empty() {
            return Ok(());
        }
        let mut folders: BTreeMap<&Path, Vec<String>> = BTreeMap::new();
        for file in files {
            if let (Some(dir), Some(name)) = (file.parent(), file.file_name()) {
                let name = exactly(&name.to_string_lossy());
                folders.entry(dir).or_default().push(name);
            }
        }
        let nothing = self.empty("nothing")?;
        for (dir, names) in folders {
            for batch in names.chunks(DELETE_BATCH) {
                // rsync removes what the (empty) source lacks, but only among the files
                // included: everything else is excluded, so protected.
                let mut args = vec!["-r".to_owned(), "--delete".into()];
                args.extend(batch.iter().map(|name| format!("--include={name}")));
                args.push("--exclude=*".into());
                args.extend([local_spec(&nothing), self.folder_spec(dir)]);
                match self.simple(args) {
                    Err(err) if !parse::is_missing(&err.detail) => return Err(err),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

impl RsyncRemote {
    /// The error of a copy to this PC: here, "permission denied" may be about a local file.
    fn fetching(out: &CommandOutput) -> RemoteError {
        let mut err = Self::failure(out);
        if err.problem == RemoteProblem::Denied && out.stderr.contains("[receiver]") {
            err.problem = RemoteProblem::Local;
        }
        err
    }
}

#[cfg(test)]
mod tests;
