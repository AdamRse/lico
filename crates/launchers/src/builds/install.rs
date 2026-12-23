//! Turns a downloaded archive into an installed build: checksum, unpacking in a temporary
//! folder of the same disk, checks, then one rename, so a build is there whole or not at all.
//! Must not download, nor choose builds.

use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Component, Path};

use flate2::read::GzDecoder;
use sha2::{Digest, Sha512};

use super::stop::{Failure, Stop};
use super::store::{BuildStore, identity};
use super::tree;

/// Start of the temporary folders.
const UNPACKING: &str = ".new-";
/// Folder of the downloads, in the store.
pub const DOWNLOADS: &str = ".download";

/// Checks `archive` against the published `checksums`, then installs it as `name`.
pub fn install(
    store: &BuildStore,
    name: &str,
    archive: &Path,
    checksums: &str,
    stop: &Stop,
) -> Result<(), Failure> {
    let expected = checksums.split_whitespace().next().unwrap_or_default();
    let found = sha512(archive, stop)?;
    if !found.eq_ignore_ascii_case(expected) {
        // Keeping it would fail again for ever.
        let _ = fs::remove_file(archive);
        return Err(Failure::Failed(format!("{name}: wrong checksum")));
    }
    let temporary = store.dir.join(format!("{UNPACKING}{name}"));
    let result = unpack(archive, &temporary, stop).and_then(|()| {
        let io = |e| Failure::new(name, e);
        let folder = only_folder(&temporary).map_err(io)?;
        if !folder.join("proton").is_file()
            || identity(&folder).is_none_or(|(built, _)| built != name)
        {
            return Err(Failure::Failed(format!("{name}: not a Proton build")));
        }
        tree::remove(&store.folder(name)).map_err(io)?;
        fs::rename(&folder, store.folder(name)).map_err(io)
    });
    if let Err(err) = tree::remove(&temporary) {
        tracing::warn!(%err, "cannot remove a temporary Proton folder");
    }
    result
}

/// Removes what an interrupted lico left, except the downloads of the builds in `kept`.
pub fn clean(store: &BuildStore, kept: &[String]) {
    let names = |dir: &Path| -> Vec<String> {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect()
    };
    let downloads = store.dir.join(DOWNLOADS);
    let unpacked = names(&store.dir)
        .into_iter()
        .filter(|n| n.starts_with(UNPACKING))
        .map(|n| store.dir.join(n));
    let partial = names(&downloads)
        .into_iter()
        .filter(|n| !kept.iter().any(|k| *n == archive_name(k)))
        .map(|n| downloads.join(n));
    for path in unpacked.chain(partial) {
        tracing::debug!(path = %path.display(), "leftover removed");
        if let Err(err) = tree::remove(&path) {
            tracing::warn!(%err, path = %path.display(), "cannot remove a leftover");
        }
    }
}

/// File name of a build's download.
pub fn archive_name(name: &str) -> String {
    format!("{name}.tar.gz")
}

/// Reads through `Stop`: hashing and unpacking end at once when asked.
struct Stoppable<'a, R> {
    inner: R,
    stop: &'a Stop,
}

impl<R: Read> Read for Stoppable<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.stop.asked() {
            return Err(io::Error::other("stopped"));
        }
        self.inner.read(buf)
    }
}

fn open<'a>(archive: &Path, stop: &'a Stop) -> io::Result<Stoppable<'a, File>> {
    Ok(Stoppable {
        inner: File::open(archive)?,
        stop,
    })
}

fn failure(stop: &Stop, what: &str, err: io::Error) -> Failure {
    if stop.asked() {
        Failure::Stopped
    } else {
        Failure::new(what, err)
    }
}

fn sha512(file: &Path, stop: &Stop) -> Result<String, Failure> {
    let mut hash = Sha512::new();
    open(file, stop)
        .and_then(|input| io::copy(&mut BufReader::with_capacity(1 << 20, input), &mut hash))
        .map_err(|e| failure(stop, "checksum", e))?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn unpack(archive: &Path, to: &Path, stop: &Stop) -> Result<(), Failure> {
    let run = || -> io::Result<()> {
        tree::remove(to)?;
        fs::create_dir_all(to)?;
        let input = BufReader::with_capacity(1 << 20, open(archive, stop)?);
        let mut tar = tar::Archive::new(GzDecoder::new(input));
        for entry in tar.entries()? {
            let mut entry = entry?;
            let path = entry.path()?.into_owned();
            let link = entry.link_name()?.map(|l| l.into_owned());
            let hard = entry.header().entry_type().is_hard_link();
            let refused = |what: &str| {
                io::Error::other(format!("refused {what} in the archive: {}", path.display()))
            };
            // A hard link's target counts from the top of the archive, a symbolic one's from
            // the folder of the link.
            let base = if hard {
                Path::new("")
            } else {
                path.parent().unwrap_or(Path::new(""))
            };
            if !stays_inside(Path::new(""), &path) {
                return Err(refused("path"));
            }
            if link.is_some_and(|l| !stays_inside(base, &l)) {
                return Err(refused("link"));
            }
            // Checks again on its own that nothing is written elsewhere, links included.
            if !entry.unpack_in(to)? {
                return Err(refused("entry"));
            }
        }
        Ok(())
    };
    run().map_err(|e| failure(stop, "unpacking", e))
}

/// Whether `path`, followed from the folder `base` of the archive, stays in the archive.
fn stays_inside(base: &Path, path: &Path) -> bool {
    let mut depth = 0_usize;
    for part in base.components().chain(path.components()) {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    true
}

/// The single folder in `dir`: its name varies (`GE-Proton11-19-x86_64`).
fn only_folder(dir: &Path) -> io::Result<std::path::PathBuf> {
    let entries: Vec<_> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
    match entries.as_slice() {
        [one] => Ok(one.path()),
        _ => Err(io::Error::other("the archive must hold one folder")),
    }
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
