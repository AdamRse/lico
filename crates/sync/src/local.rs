//! Files of this PC for the transfers: the list of a folder (`stamps`), which files a copy must
//! send (`to_copy`: never one that would replace a newer file), errors with their path, and the
//! names kept out of every copy (`skipped`).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use lico_core::model::{Age, FileStamp, age};
use lico_core::services::{RemoteError, RemoteProblem};

/// Folder (inside each destination folder) where interrupted files are kept.
pub const PARTIAL_DIR: &str = ".lico-partial";

/// Never copied nor listed: interrupted files, and what Synology and others add by themselves.
pub const SKIPPED: [&str; 4] = [PARTIAL_DIR, "@eaDir", "#recycle", "#snapshot"];

/// Whether a folder of this name is kept out of the copies.
pub fn skipped(name: &str) -> bool {
    SKIPPED.contains(&name)
}

/// The error of an operation on a file of this PC.
pub fn local_err(path: &Path, err: &io::Error) -> RemoteError {
    RemoteError::new(local_problem(err), format!("{}: {err}", path.display()))
}

/// What a failure on this PC is for the user.
pub fn local_problem(err: &io::Error) -> RemoteProblem {
    match err.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => RemoteProblem::NoSpace,
        _ => RemoteProblem::Local,
    }
}

/// Files under `dir`, sub-folders included; a missing folder has none. A link to a file counts
/// as this file (many NAS cannot hold links), a link to a folder is skipped (it could loop).
pub fn stamps(dir: &Path) -> io::Result<Vec<FileStamp>> {
    let mut found = Vec::new();
    match walk(dir, Path::new(""), &mut found) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && !dir.exists() => Ok(Vec::new()),
        Err(e) => Err(e),
        Ok(()) => {
            found.sort_by(|a, b| a.path.cmp(&b.path));
            Ok(found)
        }
    }
}

/// Those of `names` that are files of `dir`.
pub fn stamps_of(dir: &Path, names: &[String]) -> io::Result<Vec<FileStamp>> {
    let stamp = |name: &String| {
        let meta = fs::metadata(dir.join(name))?;
        Ok(FileStamp {
            path: name.into(),
            size: meta.len(),
            modified: meta.modified()?,
        })
    };
    names.iter().map(stamp).collect()
}

fn walk(dir: &Path, prefix: &Path, found: &mut Vec<FileStamp>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let path = prefix.join(&name);
        if entry.file_type()?.is_dir() {
            if !skipped(&name.to_string_lossy()) {
                walk(&entry.path(), &path, found)?;
            }
            continue;
        }
        // A broken link is nothing to copy.
        let Ok(meta) = fs::metadata(entry.path()) else {
            continue;
        };
        if meta.is_file() {
            found.push(FileStamp {
                path,
                size: meta.len(),
                modified: meta.modified()?,
            });
        }
    }
    Ok(())
}

/// Files of `from` to copy over `to`: missing there, or older there.
pub fn to_copy(from: Vec<FileStamp>, to: &[FileStamp]) -> Vec<FileStamp> {
    let there: HashMap<&Path, &FileStamp> = to.iter().map(|f| (f.path.as_path(), f)).collect();
    from.into_iter()
        .filter(|f| {
            there
                .get(f.path.as_path())
                .is_none_or(|t| age((f.size, f.modified), (t.size, t.modified)) == Age::Newer)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_files_and_follows_links_to_files_only() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("game");
        fs::create_dir_all(dir.join("lib")).unwrap();
        fs::create_dir_all(dir.join("@eaDir")).unwrap();
        fs::write(dir.join("@eaDir/x"), "x").unwrap();
        fs::write(dir.join("lib/a.so.1"), "lib").unwrap();
        std::os::unix::fs::symlink("a.so.1", dir.join("lib/a.so")).unwrap();
        std::os::unix::fs::symlink("..", dir.join("lib/up")).unwrap();
        std::os::unix::fs::symlink("nothing", dir.join("broken")).unwrap();
        let names: Vec<String> = stamps(&dir)
            .unwrap()
            .iter()
            .map(|f| format!("{} {}", f.path.display(), f.size))
            .collect();
        assert_eq!(names, ["lib/a.so 3", "lib/a.so.1 3"]);
        assert!(stamps(&tmp.path().join("none")).unwrap().is_empty());
    }
}
