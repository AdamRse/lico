//! `RemoteStorage`: copies folders to/from the NAS (rsync over SSH first, mounted folder, later
//! SMB/rclone). Remote paths are relative to the backend's base (the SSH user's home) or
//! absolute. Errors say what went wrong in a way the UI can explain (`RemoteProblem`).

use std::path::{Path, PathBuf};

/// What a transfer did (or would do, in a dry run).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferReport {
    /// Files copied.
    pub files: u64,
    /// Bytes of the copied files.
    pub bytes: u64,
}

/// How to transfer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferOptions {
    /// Only report what would be copied; nothing changes.
    pub dry_run: bool,
}

/// Progress of a running transfer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferProgress {
    /// Bytes done so far.
    pub bytes: u64,
    /// Whole transfer done, 0 to 100.
    pub percent: u8,
}

/// One entry of a remote folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Why a remote operation failed, for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteProblem {
    /// The NAS does not answer (off, wrong address, no network).
    Unreachable,
    /// The NAS refused the login (key or password not accepted).
    Login,
    /// The NAS identity changed since the last connection (possible impostor).
    HostKey,
    /// The NAS has no rsync (or it is disabled).
    NoTool,
    /// The NAS or this PC is full.
    NoSpace,
    /// A local file or folder could not be read or written.
    Local,
    /// The NAS (or its shared folder) is not set up in the settings.
    NotConfigured,
    /// Anything else (detail in the message).
    Failed,
}

/// A failed remote operation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{problem:?}: {detail}")]
pub struct RemoteError {
    pub problem: RemoteProblem,
    /// Technical detail (last lines of the tool's error output).
    pub detail: String,
}

impl RemoteError {
    pub fn new(problem: RemoteProblem, detail: impl Into<String>) -> Self {
        Self {
            problem,
            detail: detail.into(),
        }
    }
}

impl From<RemoteError> for crate::CoreError {
    fn from(err: RemoteError) -> Self {
        crate::CoreError::backend("NAS", err)
    }
}

/// Result of remote operations.
pub type RemoteResult<T> = Result<T, RemoteError>;

/// A remote storage backend. Calls block (run them off the UI thread).
pub trait RemoteStorage: Send + Sync {
    /// Short name for logs and settings (e.g. `rsync`).
    fn name(&self) -> &str;
    /// Connects and checks the remote side can receive files.
    fn check(&self) -> RemoteResult<()>;
    /// Copies the content of folder `local` into folder `remote` (created if missing), only
    /// what changed. Files only on the remote side are kept.
    fn push(
        &self,
        local: &Path,
        remote: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport>;
    /// Copies the content of folder `remote` into folder `local` (created if missing), only
    /// what changed. Files only on this PC are kept.
    fn pull(
        &self,
        remote: &Path,
        local: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport>;
    /// Entries of remote folder `remote` (not recursive); a missing folder is empty.
    fn list(&self, remote: &Path) -> RemoteResult<Vec<RemoteEntry>>;
    /// Deletes remote files (missing ones are ignored).
    fn delete(&self, files: &[PathBuf]) -> RemoteResult<()>;
}
