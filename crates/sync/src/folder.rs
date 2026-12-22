//! `FolderRemote`: `RemoteStorage` on a folder of this PC (a NAS share mounted by the system, or a
//! temporary folder in tests). Copies a file when its size or modification time differ, keeps the
//! time, skips symbolic links. Remote paths, relative or absolute, always stay inside `base`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lico_core::services::{
    RemoteEntry, RemoteError, RemoteProblem, RemoteResult, RemoteStorage, TransferOptions,
    TransferProgress, TransferReport,
};

/// A folder used as the remote side.
#[derive(Debug, Clone)]
pub struct FolderRemote {
    pub base: PathBuf,
}

fn local_err(path: &Path, err: io::Error) -> RemoteError {
    let problem = if err.raw_os_error() == Some(28) {
        RemoteProblem::NoSpace
    } else {
        RemoteProblem::Local
    };
    RemoteError::new(problem, format!("{}: {err}", path.display()))
}

/// Files under `dir` (relative path, size), symbolic links skipped.
fn files(dir: &Path, prefix: &Path, out: &mut Vec<(PathBuf, u64)>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let rel = prefix.join(entry.file_name());
        if kind.is_dir() {
            files(&entry.path(), &rel, out)?;
        } else if kind.is_file() {
            out.push((rel, entry.metadata()?.len()));
        }
    }
    Ok(())
}

/// Whether `to` already holds the same file as `from` (size and modification time).
fn same(from: &fs::Metadata, to: &Path) -> bool {
    let Ok(to) = fs::metadata(to) else {
        return false;
    };
    from.len() == to.len() && from.modified().ok() == to.modified().ok()
}

/// Copies the content of `from` into `to`, only changed files.
fn copy_tree(
    from: &Path,
    to: &Path,
    options: TransferOptions,
    progress: &mut dyn FnMut(TransferProgress),
) -> RemoteResult<TransferReport> {
    let mut list = Vec::new();
    files(from, Path::new(""), &mut list).map_err(|e| local_err(from, e))?;
    let mut todo = Vec::new();
    for (rel, size) in list {
        let source = from.join(&rel);
        let meta = fs::metadata(&source).map_err(|e| local_err(&source, e))?;
        if !same(&meta, &to.join(&rel)) {
            todo.push((rel, size, meta));
        }
    }
    let total: u64 = todo.iter().map(|(_, size, _)| size).sum();
    let mut report = TransferReport::default();
    for (rel, size, meta) in todo {
        report.files += 1;
        report.bytes += size;
        if !options.dry_run {
            let target = to.join(&rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| local_err(parent, e))?;
            }
            fs::copy(from.join(&rel), &target).map_err(|e| local_err(&target, e))?;
            if let Ok(time) = meta.modified() {
                let file = fs::File::options()
                    .write(true)
                    .open(&target)
                    .map_err(|e| local_err(&target, e))?;
                file.set_modified(time).map_err(|e| local_err(&target, e))?;
            }
        }
        let percent = (report.bytes * 100).checked_div(total).unwrap_or(100);
        progress(TransferProgress {
            bytes: report.bytes,
            percent: u8::try_from(percent).unwrap_or(100),
        });
    }
    Ok(report)
}

impl FolderRemote {
    /// Remote path inside `base` (absolute paths too: never outside the share; `~/` = base).
    fn path(&self, remote: &Path) -> PathBuf {
        let inside: PathBuf = remote
            .components()
            .filter(|c| matches!(c, std::path::Component::Normal(_)))
            .filter(|c| c.as_os_str() != "~")
            .collect();
        self.base.join(inside)
    }
}

impl RemoteStorage for FolderRemote {
    fn name(&self) -> &str {
        "folder"
    }

    fn check(&self) -> RemoteResult<()> {
        if self.base.is_dir() {
            Ok(())
        } else {
            Err(RemoteError::new(
                RemoteProblem::Unreachable,
                format!(
                    "{} is not a folder (share not mounted?)",
                    self.base.display()
                ),
            ))
        }
    }

    fn push(
        &self,
        local: &Path,
        remote: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        self.check()?;
        if !local.is_dir() {
            return Err(RemoteError::new(
                RemoteProblem::Local,
                format!("{} is not a folder", local.display()),
            ));
        }
        copy_tree(local, &self.path(remote), options, progress)
    }

    fn pull(
        &self,
        remote: &Path,
        local: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        self.check()?;
        let from = self.path(remote);
        if !from.is_dir() {
            return Ok(TransferReport::default());
        }
        copy_tree(&from, local, options, progress)
    }

    fn list(&self, remote: &Path) -> RemoteResult<Vec<RemoteEntry>> {
        self.check()?;
        let dir = self.path(remote);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(local_err(&dir, e)),
        };
        let mut out = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| local_err(&dir, e))?;
            let meta = entry.metadata().map_err(|e| local_err(&entry.path(), e))?;
            out.push(RemoteEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir: meta.is_dir(),
                size: meta.len(),
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn delete(&self, files: &[PathBuf]) -> RemoteResult<()> {
        self.check()?;
        for file in files {
            let path = self.path(file);
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(local_err(&path, e)),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_copies_only_changes_and_pull_brings_back() {
        let nas = tempfile::tempdir().unwrap();
        let pc = tempfile::tempdir().unwrap();
        fs::create_dir_all(pc.path().join("sub")).unwrap();
        fs::write(pc.path().join("a.txt"), "aaaa").unwrap();
        fs::write(pc.path().join("sub/b.txt"), "bb").unwrap();
        let remote = FolderRemote {
            base: nas.path().to_owned(),
        };
        let none = TransferOptions::default();
        let dry = remote
            .push(
                pc.path(),
                Path::new("x"),
                TransferOptions { dry_run: true },
                &mut |_| {},
            )
            .unwrap();
        assert_eq!(dry, TransferReport { files: 2, bytes: 6 });
        assert!(remote.list(Path::new("x")).unwrap().is_empty());

        let mut last = 0;
        let report = remote
            .push(pc.path(), Path::new("x"), none, &mut |p| last = p.percent)
            .unwrap();
        assert_eq!(report.files, 2);
        assert_eq!(last, 100);
        let again = remote
            .push(pc.path(), Path::new("x"), none, &mut |_| {})
            .unwrap();
        assert_eq!(again.files, 0, "unchanged files are not copied again");

        let names: Vec<String> = remote
            .list(Path::new("x"))
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["a.txt", "sub"]);
        remote
            .delete(&[PathBuf::from("x/a.txt"), PathBuf::from("x/none")])
            .unwrap();

        let back = tempfile::tempdir().unwrap();
        remote
            .pull(Path::new("x"), back.path(), none, &mut |_| {})
            .unwrap();
        assert_eq!(
            fs::read_to_string(back.path().join("sub/b.txt")).unwrap(),
            "bb"
        );
        assert!(!back.path().join("a.txt").exists());
        let missing = remote
            .pull(Path::new("nothing"), back.path(), none, &mut |_| {})
            .unwrap();
        assert_eq!(missing, TransferReport::default());
    }

    #[test]
    fn paths_never_leave_the_share() {
        let remote = FolderRemote {
            base: "/mnt/nas".into(),
        };
        assert_eq!(
            remote.path(Path::new("/shared/x")),
            Path::new("/mnt/nas/shared/x")
        );
        assert_eq!(
            remote.path(Path::new("~/a/../b")),
            Path::new("/mnt/nas/a/b")
        );
    }

    #[test]
    fn unmounted_share_is_unreachable() {
        let remote = FolderRemote {
            base: "/no/such/share".into(),
        };
        assert_eq!(
            remote.check().unwrap_err().problem,
            RemoteProblem::Unreachable
        );
    }
}
