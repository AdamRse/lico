//! Folder helpers of the Proton builds: exact copy of a folder (`copy_tree`: links, rights and
//! times kept), its size, free space, moving across disks. Must not know what the folders hold.

use std::fs::{self, File, FileTimes};
use std::io;
use std::path::{Path, PathBuf};

/// Copies the folder `from` to `to` (which must not exist). Symbolic links are copied as they
/// are, never followed; sockets and the like are skipped.
pub fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy_any(&entry.path(), &to.join(entry.file_name()))?;
    }
    // Last: a read-only folder could not be filled.
    fs::set_permissions(to, fs::symlink_metadata(from)?.permissions())
}

/// Copies one file, link or folder to `to` (which must not exist).
pub fn copy_any(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(from)?, to)
    } else if meta.is_dir() {
        copy_tree(from, to)
    } else if meta.is_file() {
        // Instant on disks sharing blocks between copies (btrfs, xfs). Keeps the rights.
        fs::copy(from, to)?;
        // Save versions compare modification times. A read-only file cannot be opened to
        // write, but its owner may still set the times through a reading handle.
        let times = FileTimes::new().set_modified(meta.modified()?);
        File::open(to)?.set_times(times)
    } else {
        Ok(())
    }
}

/// Bytes of the files under `dir` (links not followed).
pub fn size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|e| Some((e.path(), e.metadata().ok()?)))
        .map(|(path, meta)| {
            if meta.is_dir() {
                size(&path)
            } else {
                meta.len()
            }
        })
        .sum()
}

/// Bytes free for the user on the disk of `path` (its closest existing parent).
pub fn free_space(path: &Path) -> io::Result<u64> {
    let existing = path.ancestors().find(|p| p.exists()).unwrap_or(path);
    let stats = rustix::fs::statvfs(existing)?;
    Ok(stats.f_bavail.saturating_mul(stats.f_frsize))
}

/// Removes a file, link or folder; missing is fine.
pub fn remove(path: &Path) -> io::Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(err) => Err(err),
    };
    match result {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// Moves the folder `from` to `to` (which must not exist), copying when they are on two disks.
pub fn move_tree(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            copy_tree(from, to)?;
            remove(from)
        }
        other => other,
    }
}

/// Hidden name next to `path`, for work in progress.
pub fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.lico-{suffix}"))
}

/// Writes `text` to `path` in one go: readers never see half of it.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn copies_links_rights_and_times() {
        let tmp = tempfile::tempdir().unwrap();
        let (from, to) = (tmp.path().join("a"), tmp.path().join("b"));
        fs::create_dir_all(from.join("sub")).unwrap();
        fs::write(from.join("sub/run"), "12345").unwrap();
        let old = UNIX_EPOCH + Duration::from_secs(1_000_000);
        File::options()
            .write(true)
            .open(from.join("sub/run"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        fs::set_permissions(from.join("sub/run"), fs::Permissions::from_mode(0o555)).unwrap();
        // Like Wine's `z:`: following it would copy the whole PC.
        symlink("/", from.join("z:")).unwrap();
        symlink("missing", from.join("dangling")).unwrap();

        copy_tree(&from, &to).unwrap();
        let meta = fs::metadata(to.join("sub/run")).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o555);
        assert_eq!(meta.modified().unwrap(), old);
        assert_eq!(fs::read_link(to.join("z:")).unwrap(), Path::new("/"));
        assert!(to.join("dangling").is_symlink());
        assert!(size(&to) < 1_000, "links are not followed");
        assert!(copy_tree(&from, &to).is_err(), "never merged");

        let moved = tmp.path().join("c");
        move_tree(&to, &moved).unwrap();
        assert!(!to.exists() && moved.join("sub/run").is_file());
        remove(&moved).unwrap();
        remove(&moved).unwrap();
        assert!(Path::new("/").exists() && !moved.exists());
        assert!(free_space(&moved).unwrap() > 0);
    }
}
