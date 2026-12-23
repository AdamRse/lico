//! Small filesystem helpers shared by the storage modules (atomic writes, private files).
//! Must not know about any file format.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::error::{StorageError, StorageResult};

/// Writes `bytes` to `path` through a temporary file + rename, so a crash never leaves a
/// half-written file. Creates missing parent directories.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> StorageResult<()> {
    write_with_mode(path, bytes, 0o666)
}

/// `write_atomic` for a file only the user may read.
pub fn write_private(path: &Path, bytes: &[u8]) -> StorageResult<()> {
    write_with_mode(path, bytes, 0o600)
}

/// `mode`: permissions of the new file, before the umask.
fn write_with_mode(path: &Path, bytes: &[u8], mode: u32) -> StorageResult<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| StorageError::io("cannot create directory", dir, e))?;
    }
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = Path::new(&tmp_name);
    let write = || -> std::io::Result<()> {
        // A leftover of a crash would keep its own permissions.
        let _ = std::fs::remove_file(tmp);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(tmp)?;
        file.write_all(bytes)?;
        file.sync_all()
    };
    write().map_err(|e| StorageError::io("cannot write", tmp, e))?;
    std::fs::rename(tmp, path).map_err(|e| StorageError::io("cannot replace", path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_parents_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b/file.txt");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert!(!dir.path().join("a/b/file.txt.tmp").exists());
    }
}
