//! `RemoteStorage`: copies files to/from the NAS (rsync over SSH first, SMB/rclone later).
//! Remote paths are relative to the backend's configured root.

use std::path::Path;

use crate::error::CoreResult;

/// What a transfer did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferReport {
    pub files: u64,
    pub bytes: u64,
}

/// A remote storage backend.
pub trait RemoteStorage: Send + Sync {
    /// Short name for logs and settings (e.g. `rsync`).
    fn name(&self) -> &str;
    /// Whether the remote is reachable now (cheap check before syncing).
    fn is_reachable(&self) -> bool;
    /// Sends `local` (file or directory) to `remote`, differentially when possible.
    fn push(&self, local: &Path, remote: &Path) -> CoreResult<TransferReport>;
    /// Fetches `remote` into `local`.
    fn pull(&self, remote: &Path, local: &Path) -> CoreResult<TransferReport>;
}
