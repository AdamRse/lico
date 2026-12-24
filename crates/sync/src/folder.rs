//! `FolderRemote`: `RemoteStorage` on a folder of this PC (a NAS share mounted by the system, or a
//! temporary folder in tests). Same rules as the other backends (`local`). Remote paths, relative or absolute, always stay inside `base`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lico_core::model::FileStamp;
use lico_core::services::{
    RemoteEntry, RemoteError, RemoteProblem, RemoteResult, RemoteStorage, TransferOptions,
    TransferProgress, TransferReport,
};

use crate::local::{PARTIAL_DIR, local_err, skipped, stamps, stamps_of, to_copy};

/// A folder used as the remote side.
#[derive(Debug, Clone)]
pub struct FolderRemote {
    pub base: PathBuf,
}

/// Copies the content of `from` into `to`: files missing or older there.
fn copy_tree(
    from: &Path,
    to: &Path,
    options: TransferOptions,
    progress: &mut dyn FnMut(TransferProgress),
) -> RemoteResult<TransferReport> {
    let source = stamps(from).map_err(|e| local_err(from, &e))?;
    copy_files(from, source, to, options, progress)
}

/// Copies the files `source` of `from` into `to`, unless they are there or newer there.
fn copy_files(
    from: &Path,
    source: Vec<FileStamp>,
    to: &Path,
    options: TransferOptions,
    progress: &mut dyn FnMut(TransferProgress),
) -> RemoteResult<TransferReport> {
    let there = stamps(to).map_err(|e| local_err(to, &e))?;
    let todo = to_copy(source, &there);
    let total: u64 = todo.iter().map(|f| f.size).sum();
    let mut report = TransferReport::default();
    for file in todo {
        report.files += 1;
        report.bytes += file.size;
        if !options.dry_run {
            copy_file(&from.join(&file.path), &to.join(&file.path))?;
        }
        let percent = (report.bytes * 100).checked_div(total).unwrap_or(100);
        progress(TransferProgress {
            bytes: report.bytes,
            percent: u8::try_from(percent).unwrap_or(100),
        });
    }
    Ok(report)
}

/// Copies one file with its date, creating its folder. Written apart, then renamed: what is in
/// place is always whole.
fn copy_file(from: &Path, to: &Path) -> RemoteResult<()> {
    let apart = to.parent().unwrap_or(Path::new("/")).join(PARTIAL_DIR);
    let partial = apart.join(to.file_name().unwrap_or_default());
    let done = fs::create_dir_all(&apart)
        .and_then(|()| fs::copy(from, &partial))
        .and_then(|_| fs::metadata(from)?.modified())
        .and_then(|time| {
            let file = fs::File::options().write(true).open(&partial)?;
            file.set_modified(time)
        })
        .and_then(|()| fs::rename(&partial, to));
    if done.is_err() {
        let _ = fs::remove_file(&partial);
    }
    // Fails while another copy uses it.
    let _ = fs::remove_dir(&apart);
    done.map_err(|e| local_err(to, &e))
}

impl FolderRemote {
    fn mounted(&self) -> RemoteResult<()> {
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

    fn check(&self, remote: &Path) -> RemoteResult<()> {
        self.mounted()?;
        let dir = self.path(remote);
        let file = dir.join(".lico-test");
        fs::create_dir_all(&dir)
            .and_then(|()| fs::write(&file, ""))
            .and_then(|()| fs::remove_file(&file))
            .map_err(|e| RemoteError::new(RemoteProblem::Denied, format!("{}: {e}", dir.display())))
    }

    fn push(
        &self,
        local: &Path,
        remote: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        self.mounted()?;
        if !local.is_dir() {
            return Err(RemoteError::new(
                RemoteProblem::Local,
                format!("{} is not a folder", local.display()),
            ));
        }
        copy_tree(local, &self.path(remote), options, progress)
    }

    fn push_files(
        &self,
        local: &Path,
        names: &[String],
        remote: &Path,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        self.mounted()?;
        let files = stamps_of(local, names).map_err(|e| local_err(local, &e))?;
        let options = TransferOptions::default();
        copy_files(local, files, &self.path(remote), options, progress)
    }

    fn pull(
        &self,
        remote: &Path,
        local: &Path,
        options: TransferOptions,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<TransferReport> {
        self.mounted()?;
        let from = self.path(remote);
        if !from.is_dir() {
            return Ok(TransferReport::default());
        }
        copy_tree(&from, local, options, progress)
    }

    fn pull_file(
        &self,
        remote: &Path,
        local: &Path,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> RemoteResult<()> {
        self.mounted()?;
        copy_file(&self.path(remote), local)?;
        progress(TransferProgress {
            bytes: fs::metadata(local).map_or(0, |m| m.len()),
            percent: 100,
        });
        Ok(())
    }

    fn tree(&self, remote: &Path) -> RemoteResult<Vec<FileStamp>> {
        self.mounted()?;
        let dir = self.path(remote);
        stamps(&dir).map_err(|e| local_err(&dir, &e))
    }

    fn list(&self, remote: &Path) -> RemoteResult<Vec<RemoteEntry>> {
        self.mounted()?;
        let dir = self.path(remote);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(local_err(&dir, &e)),
        };
        let mut out = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| local_err(&dir, &e))?;
            let meta = entry.metadata().map_err(|e| local_err(&entry.path(), &e))?;
            out.push(RemoteEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir: meta.is_dir(),
                size: meta.len(),
                modified: meta.modified().map_err(|e| local_err(&dir, &e))?,
            });
        }
        out.retain(|e| !skipped(&e.name));
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn delete(&self, files: &[PathBuf]) -> RemoteResult<()> {
        self.mounted()?;
        for file in files {
            let path = self.path(file);
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(local_err(&path, &e)),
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
            remote.check(Path::new("lico")).unwrap_err().problem,
            RemoteProblem::Unreachable
        );
    }
}
