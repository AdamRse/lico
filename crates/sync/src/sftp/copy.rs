//! Whole files and folders over an SFTP conversation: listing a tree, creating folders, sending
//! and fetching files through `PARTIAL_DIR` (resumed when interrupted, dated, then renamed into
//! place). Which files to copy is decided by the caller.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use lico_core::model::FileStamp;
use lico_core::services::{TransferProgress, TransferReport};

use super::client::{Client, SftpError, SftpResult, WINDOW};
use super::proto::Attrs;
use crate::local::{PARTIAL_DIR, skipped};

/// Progress of a whole transfer, given file by file.
pub struct Progress<'a> {
    total: u64,
    /// Bytes of the files already copied.
    before: u64,
    tell: &'a mut dyn FnMut(TransferProgress),
}

impl<'a> Progress<'a> {
    pub fn new(total: u64, tell: &'a mut dyn FnMut(TransferProgress)) -> Self {
        Self {
            total,
            before: 0,
            tell,
        }
    }

    fn at(&mut self, done: u64) {
        let bytes = self.before + done;
        let percent = (bytes.min(self.total) * 100)
            .checked_div(self.total)
            .unwrap_or(100);
        (self.tell)(TransferProgress {
            bytes,
            percent: u8::try_from(percent).unwrap_or(100),
        });
    }

    fn file_done(&mut self, size: u64) {
        self.at(size);
        self.before += size;
    }
}

/// A failure on the file `path` of this PC.
fn here(path: &Path) -> impl Fn(io::Error) -> SftpError {
    move |err| {
        SftpError::Local(io::Error::new(
            err.kind(),
            format!("{}: {err}", path.display()),
        ))
    }
}

/// What copying `files` amounts to.
pub fn report(files: &[FileStamp]) -> TransferReport {
    TransferReport {
        files: files.len() as u64,
        bytes: files.iter().map(|f| f.size).sum(),
    }
}

/// Files by folder, so each folder is prepared once.
pub fn by_folder(files: Vec<FileStamp>) -> BTreeMap<PathBuf, Vec<FileStamp>> {
    let mut folders: BTreeMap<PathBuf, Vec<FileStamp>> = BTreeMap::new();
    for file in files {
        let dir = file.path.parent().unwrap_or(Path::new("")).to_owned();
        folders.entry(dir).or_default().push(file);
    }
    folders
}

/// Name of the unfinished copy of a file: a newer version never goes on from an old one.
fn partial_name(file: &FileStamp) -> String {
    let mut hash = DefaultHasher::new();
    let secs = file
        .modified
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (file.path.file_name(), file.size, secs).hash(&mut hash);
    format!("{:016x}", hash.finish())
}

/// Where to go on from an unfinished copy of `len` bytes: a little before its end, whose last
/// blocks may not all have been written.
fn resume_at(len: u64, size: u64) -> u64 {
    if len > size {
        0
    } else {
        len.saturating_sub(WINDOW)
    }
}

/// Content of a folder, links replaced by what they lead to; a missing folder is empty.
pub fn entries(client: &mut Client, dir: &Path) -> SftpResult<Vec<(OsString, Attrs)>> {
    let mut found = match client.read_dir(dir) {
        Err(err) if err.is_missing() => return Ok(Vec::new()),
        other => other?,
    };
    for (name, attrs) in &mut found {
        if attrs.is_link() {
            match client.stat(&dir.join(name)) {
                Ok(target) => *attrs = target,
                Err(err @ SftpError::Closed(_)) => return Err(err),
                // A broken link: neither a file nor a folder.
                Err(_) => {}
            }
        }
    }
    Ok(found)
}

/// Every file under `dir`. Links to folders are not followed (they could loop).
pub fn tree(client: &mut Client, dir: &Path) -> SftpResult<Vec<FileStamp>> {
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        let path = if folder.as_os_str().is_empty() {
            dir.to_owned()
        } else {
            dir.join(&folder)
        };
        let found = match client.read_dir(&path) {
            Err(err) if err.is_missing() => continue,
            other => other?,
        };
        for (name, attrs) in found {
            let relative = folder.join(&name);
            let attrs = if attrs.is_link() {
                match client.stat(&path.join(&name)) {
                    Ok(target) if target.is_file() => target,
                    Err(err @ SftpError::Closed(_)) => return Err(err),
                    _ => continue,
                }
            } else {
                attrs
            };
            if attrs.is_dir() {
                if !skipped(&name.to_string_lossy()) {
                    folders.push(relative);
                }
            } else if attrs.is_file() {
                files.push(FileStamp {
                    path: relative,
                    size: attrs.size,
                    modified: attrs.time(),
                });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// Creates `path` and its missing parents.
pub fn make_dirs(client: &mut Client, path: &Path) -> SftpResult<()> {
    match client.stat(path) {
        Ok(attrs) if attrs.is_dir() => return Ok(()),
        Err(err @ SftpError::Closed(_)) => return Err(err),
        _ => {}
    }
    if let Some(parent) = path
        .parent()
        .filter(|p| p.components().any(|c| matches!(c, Component::Normal(_))))
    {
        make_dirs(client, parent)?;
    }
    client.make_dir(path)
}

/// Removes the unfinished copies of `dir` that are not of one of `files`.
fn forget_others(client: &mut Client, partial: &Path, files: &[FileStamp]) -> SftpResult<()> {
    let wanted: Vec<String> = files.iter().map(partial_name).collect();
    for (name, _) in client.read_dir(partial)? {
        if !wanted.iter().any(|w| name.to_str() == Some(w)) {
            client.remove(&partial.join(name))?;
        }
    }
    Ok(())
}

/// Sends `files` of the folder `dir` (relative) from `local` to `remote`, where it exists.
pub fn send_folder(
    client: &mut Client,
    local: &Path,
    remote: &Path,
    dir: &Path,
    files: &[FileStamp],
    progress: &mut Progress<'_>,
) -> SftpResult<()> {
    let partial = remote.join(dir).join(PARTIAL_DIR);
    make_dirs(client, &partial)?;
    forget_others(client, &partial, files)?;
    for file in files {
        let path = local.join(&file.path);
        let source = File::open(&path).map_err(here(&path))?;
        let mode = source.metadata().map_err(here(&path))?.permissions();
        let part = partial.join(partial_name(file));
        let start = match client.stat(&part) {
            Ok(attrs) => resume_at(attrs.size, file.size),
            Err(err) if err.is_missing() => 0,
            Err(err) => return Err(err),
        };
        let handle = client.open_write(&part)?;
        let sent = client
            .upload(&handle, &source, start, file.size, &mut |n| progress.at(n))
            .and_then(|()| {
                // Some NAS manage rights by themselves: the date alone is what matters.
                client
                    .set_attrs(&handle, Some(mode.mode() & 0o777), file.modified)
                    .or_else(|_| client.set_attrs(&handle, None, file.modified))
            });
        client.close(handle)?;
        sent?;
        client.rename(&part, &remote.join(&file.path))?;
        progress.file_done(file.size);
    }
    // Still there if another copy uses it.
    let _ = client.remove_dir(&partial);
    Ok(())
}

/// Fetches `files` of the folder `dir` (relative) from `remote` to `local`.
pub fn fetch_folder(
    client: &mut Client,
    remote: &Path,
    local: &Path,
    dir: &Path,
    files: &[FileStamp],
    progress: &mut Progress<'_>,
) -> SftpResult<()> {
    let partial = local.join(dir).join(PARTIAL_DIR);
    fs::create_dir_all(&partial).map_err(here(&partial))?;
    let wanted: Vec<String> = files.iter().map(partial_name).collect();
    for old in fs::read_dir(&partial).map_err(here(&partial))?.flatten() {
        if !wanted.iter().any(|w| old.file_name().to_str() == Some(w)) {
            fs::remove_file(old.path()).map_err(here(&old.path()))?;
        }
    }
    for file in files {
        fetch(
            client,
            &remote.join(&file.path),
            &local.join(&file.path),
            file,
            progress,
        )?;
    }
    let _ = fs::remove_dir(&partial);
    Ok(())
}

/// Fetches one file, whatever is at `local`.
pub fn fetch_file(
    client: &mut Client,
    remote: &Path,
    local: &Path,
    progress: &mut Progress<'_>,
) -> SftpResult<()> {
    let attrs = client.stat(remote)?;
    let stamp = FileStamp {
        path: local.file_name().map(PathBuf::from).unwrap_or_default(),
        size: attrs.size,
        modified: attrs.time(),
    };
    let partial = local.with_file_name(PARTIAL_DIR);
    fs::create_dir_all(&partial).map_err(here(&partial))?;
    fetch(client, remote, local, &stamp, progress)?;
    let _ = fs::remove_dir(&partial);
    Ok(())
}

fn fetch(
    client: &mut Client,
    remote: &Path,
    local: &Path,
    file: &FileStamp,
    progress: &mut Progress<'_>,
) -> SftpResult<()> {
    let part = local.with_file_name(PARTIAL_DIR).join(partial_name(file));
    let target = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&part)
        .map_err(here(local))?;
    let len = target.metadata().map_err(here(local))?.len();
    let start = resume_at(len, file.size);
    if len > file.size {
        target.set_len(file.size).map_err(here(local))?;
    }
    let mode = client.stat(remote)?.mode;
    let handle = client.open_read(remote)?;
    let got = client.download(&handle, &target, start, file.size, &mut |n| progress.at(n));
    client.close(handle)?;
    got?;
    target
        // Always readable and writable by the user, whatever the NAS says.
        .set_permissions(fs::Permissions::from_mode(mode & 0o755 | 0o600))
        .and_then(|()| target.set_modified(file.modified))
        .and_then(|()| fs::rename(&part, local))
        .map_err(here(local))?;
    progress.file_done(file.size);
    Ok(())
}
