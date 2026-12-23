//! `RsyncRemote`: `RemoteStorage` with rsync over SSH (key, or password given by the runner's
//! askpass program), host/port/user/key from config or `~/.ssh/config`. Transfers are differential, resumable
//! (`--partial-dir`), report progress and give up after `timeout` without an answer. Remote
//! folders are created with `mkdir -p`, files deleted with `rm -f` (paths quoted for the shell).
//! Commands go through `CommandRunner` so everything here is unit-tested.

mod parse;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lico_core::services::{
    RemoteEntry, RemoteError, RemoteProblem, RemoteResult, RemoteStorage, TransferOptions,
    TransferProgress, TransferReport,
};

use crate::runner::{CommandOutput, CommandRunner};
pub use parse::sh_quote;

/// Folder (inside each destination folder) where rsync keeps interrupted files.
pub const PARTIAL_DIR: &str = ".lico-partial";

/// Files deleted per `rm` command (keeps the command line short).
const DELETE_BATCH: usize = 100;

/// How to reach the NAS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsyncSettings {
    /// Host name, address or `~/.ssh/config` alias.
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    /// Private key file.
    pub key: Option<PathBuf>,
    /// Log in with a password: ssh asks the program named by `SSH_ASKPASS`, which the runner
    /// must set. Never the password itself here: arguments are visible to other users.
    pub password: bool,
    /// Without any answer for this long, a connection or transfer is given up.
    pub timeout: Duration,
    /// rsync program.
    pub rsync: String,
    /// ssh program.
    pub ssh: String,
}

impl RsyncSettings {
    /// Settings for `host` with the default programs and time limit.
    pub fn new(host: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port: None,
            user: None,
            key: None,
            password: false,
            timeout: Duration::from_secs(15),
            rsync: "rsync".into(),
            ssh: "ssh".into(),
        }
    }

    fn timeout_secs(&self) -> u64 {
        self.timeout.as_secs().max(1)
    }

    /// Options given to ssh, for direct commands and inside rsync's `-e`.
    fn ssh_options(&self) -> Vec<String> {
        let secs = self.timeout_secs();
        let mut args: Vec<String> = [
            "-o",
            // First connection to a NAS: remember its key; a changed key is still refused.
            "StrictHostKeyChecking=accept-new",
        ]
        .map(String::from)
        .into();
        let login: &[&str] = match (self.password, &self.key) {
            // Never hangs on a question.
            (false, _) => &["BatchMode=yes"],
            // One try: a NAS blocks the PC after a few refused logins. The usual keys are not
            // offered first for the same reason, only one chosen by the user.
            (true, None) => &[
                "NumberOfPasswordPrompts=1",
                "PreferredAuthentications=keyboard-interactive,password",
            ],
            (true, Some(_)) => &[
                "NumberOfPasswordPrompts=1",
                "IdentitiesOnly=yes",
                "PreferredAuthentications=publickey,keyboard-interactive,password",
            ],
        };
        for option in login {
            args.push("-o".into());
            args.push((*option).into());
        }
        args.push("-o".into());
        args.push(format!("ConnectTimeout={secs}"));
        args.push("-o".into());
        args.push(format!("ServerAliveInterval={}", secs.div_ceil(3).max(1)));
        args.push("-o".into());
        args.push("ServerAliveCountMax=3".into());
        if let Some(port) = self.port {
            args.push("-p".into());
            args.push(port.to_string());
        }
        if let Some(key) = &self.key {
            args.push("-i".into());
            args.push(key.to_string_lossy().into_owned());
        }
        if let Some(user) = &self.user {
            args.push("-l".into());
            args.push(user.clone());
        }
        args
    }

    /// rsync's `-e` value: ssh and its options, quoted where needed (rsync splits on spaces).
    fn rsh(&self) -> String {
        std::iter::once(self.ssh.clone())
            .chain(self.ssh_options())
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

    /// `host:path/` for rsync (IPv6 addresses in brackets).
    fn remote_spec(&self, path: &Path) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!("{host}:{}/", remote_path(path))
    }
}

/// Remote path as text: `~/x` and `~` are relative to the home (where ssh starts anyway).
fn remote_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.trim_end_matches('/');
    match text.strip_prefix("~/") {
        Some(rest) => rest.to_owned(),
        None if text == "~" || text.is_empty() => ".".to_owned(),
        None => text.to_owned(),
    }
}

/// Local folder as rsync's "content of" source/destination.
fn local_spec(path: &Path) -> String {
    format!("{}/", path.to_string_lossy().trim_end_matches('/'))
}

/// rsync over SSH.
pub struct RsyncRemote {
    pub settings: RsyncSettings,
    pub runner: Arc<dyn CommandRunner>,
}

impl RsyncRemote {
    fn run(
        &self,
        program: &str,
        args: Vec<String>,
        line: &mut dyn FnMut(&str),
    ) -> RemoteResult<CommandOutput> {
        tracing::debug!(program, ?args, "NAS command");
        self.runner
            .run(program, &args, line)
            .map_err(|e| RemoteError::new(RemoteProblem::NoTool, format!("{program}: {e}")))
    }

    fn failure(out: &CommandOutput) -> RemoteError {
        let err = RemoteError::new(
            parse::problem(out.code, &out.stderr),
            parse::detail(&out.stderr),
        );
        tracing::debug!(code = ?out.code, %err, "NAS command failed");
        err
    }

    /// Runs `command` (a shell command line) on the NAS.
    fn ssh(&self, command: String) -> RemoteResult<CommandOutput> {
        let s = &self.settings;
        let mut args = s.ssh_options();
        args.push(s.host.clone());
        args.push(command);
        let out = self.run(&s.ssh, args, &mut |_| {})?;
        if out.success() {
            Ok(out)
        } else {
            Err(Self::failure(&out))
        }
    }

    /// Common rsync options of a transfer.
    fn transfer_args(&self, options: TransferOptions) -> Vec<String> {
        let s = &self.settings;
        let mut args: Vec<String> = [
            // Recursive, links, permissions (game executables), times; no owner/group (NAS).
            "-rlpt",
            "--no-human-readable",
            "--info=progress2",
            // Whole list first: the percentage is of the whole transfer.
            "--no-inc-recursive",
            "--stats",
        ]
        .map(String::from)
        .into();
        args.push(format!("--partial-dir={PARTIAL_DIR}"));
        args.push(format!("--timeout={}", s.timeout_secs()));
        args.push("-e".into());
        args.push(s.rsh());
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
        args.push(from);
        args.push(to);
        let rsync = self.settings.rsync.clone();
        self.run(&rsync, args, &mut |line| {
            if let Some(p) = parse::progress(line) {
                progress(p);
            }
        })
    }
}

impl RemoteStorage for RsyncRemote {
    fn name(&self) -> &str {
        "rsync"
    }

    fn check(&self) -> RemoteResult<()> {
        let out = self.ssh("rsync --version".into())?;
        if out.stdout.contains("rsync") {
            Ok(())
        } else {
            Err(RemoteError::new(RemoteProblem::NoTool, out.stdout.trim()))
        }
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
        self.ssh(format!("mkdir -p -- {}", sh_quote(&remote_path(remote))))?;
        let args = self.transfer_args(options);
        let out = self.transfer(
            args,
            local_spec(local),
            self.settings.remote_spec(remote),
            progress,
        )?;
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
            std::fs::create_dir_all(local).map_err(|e| {
                RemoteError::new(RemoteProblem::Local, format!("{}: {e}", local.display()))
            })?;
        }
        let args = self.transfer_args(options);
        let out = self.transfer(
            args,
            self.settings.remote_spec(remote),
            local_spec(local),
            progress,
        )?;
        if out.success() {
            Ok(parse::stats(&out.stdout))
        } else if parse::is_missing(&out.stderr)
            && parse::problem(out.code, &out.stderr) == RemoteProblem::Failed
        {
            // Nothing on the NAS yet.
            Ok(TransferReport::default())
        } else {
            Err(Self::failure(&out))
        }
    }

    fn list(&self, remote: &Path) -> RemoteResult<Vec<RemoteEntry>> {
        let s = &self.settings;
        let args = vec![
            "--list-only".into(),
            "--no-human-readable".into(),
            format!("--timeout={}", s.timeout_secs()),
            "-e".into(),
            s.rsh(),
            s.remote_spec(remote),
        ];
        let rsync = s.rsync.clone();
        let out = self.run(&rsync, args, &mut |_| {})?;
        if out.success() {
            Ok(parse::listing(&out.stdout))
        } else if parse::is_missing(&out.stderr)
            && parse::problem(out.code, &out.stderr) == RemoteProblem::Failed
        {
            Ok(Vec::new())
        } else {
            Err(Self::failure(&out))
        }
    }

    fn delete(&self, files: &[PathBuf]) -> RemoteResult<()> {
        for batch in files.chunks(DELETE_BATCH) {
            let quoted: Vec<String> = batch.iter().map(|f| sh_quote(&remote_path(f))).collect();
            self.ssh(format!("rm -f -- {}", quoted.join(" ")))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
