//! Archive format of a save version: a gzip-compressed tar where location `i` is stored as
//! entry `i` (a file) or under `i/` (a folder and its content). Also the fingerprint of the
//! locations (names, sizes, modification times) used to skip unchanged saves, and their size.
//! Symbolic links are skipped (no loops, nothing outside the save folders).

use std::fs::File;
use std::io::{self, BufReader, BufWriter};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

/// Every regular file under `root` (itself if it is a file), relative paths, sorted.
fn files(root: &Path) -> Vec<(PathBuf, std::fs::Metadata)> {
    let mut found = Vec::new();
    let Ok(meta) = std::fs::symlink_metadata(root) else {
        return found;
    };
    if meta.is_file() {
        found.push((PathBuf::new(), meta));
    } else if meta.is_dir() {
        walk(root, Path::new(""), &mut found);
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn walk(dir: &Path, rel: &Path, found: &mut Vec<(PathBuf, std::fs::Metadata)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        // `DirEntry::metadata` does not follow symbolic links: they are skipped.
        let Ok(meta) = entry.metadata() else { continue };
        let rel = rel.join(entry.file_name());
        if meta.is_dir() {
            walk(&entry.path(), &rel, found);
        } else if meta.is_file() {
            found.push((rel, meta));
        }
    }
}

/// Every sub-folder under `root`, relative paths, parents first.
fn folders(root: &Path, rel: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root.join(rel)) else {
        return;
    };
    let mut names: Vec<_> = entries
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_dir()))
        .map(|e| rel.join(e.file_name()))
        .collect();
    names.sort();
    for name in names {
        found.push(name.clone());
        folders(root, &name, found);
    }
}

/// Total size in bytes of the files of `locations`.
pub fn total_size(locations: &[PathBuf]) -> u64 {
    locations
        .iter()
        .flat_map(|l| files(l))
        .map(|(_, m)| m.len())
        .sum()
}

/// Summary of `locations`: changes when a file is added, removed, resized or modified.
pub fn fingerprint(locations: &[PathBuf]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for location in locations {
        feed(location.to_string_lossy().as_bytes());
        for (rel, meta) in files(location) {
            feed(rel.to_string_lossy().as_bytes());
            feed(&meta.len().to_le_bytes());
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            feed(&modified.to_le_bytes());
        }
        feed(b"\0");
    }
    format!("{hash:016x}")
}

/// Writes `locations` into the archive `file` (through a temporary file, renamed at the end).
pub fn pack(locations: &[PathBuf], file: &Path) -> io::Result<()> {
    let tmp = file.with_extension("partial");
    let result = (|| {
        let out = BufWriter::new(File::create(&tmp)?);
        let mut tar = tar::Builder::new(GzEncoder::new(out, Compression::fast()));
        tar.follow_symlinks(false);
        for (i, location) in locations.iter().enumerate() {
            let name = PathBuf::from(i.to_string());
            if location.is_dir() {
                tar.append_dir(&name, location)?;
                let mut subs = Vec::new();
                folders(location, Path::new(""), &mut subs);
                for sub in subs {
                    tar.append_dir(name.join(&sub), location.join(&sub))?;
                }
                for (rel, _) in files(location) {
                    let path = location.join(&rel);
                    let mut src = File::open(&path)?;
                    tar.append_file(name.join(&rel), &mut src)?;
                }
            } else if location.is_file() {
                tar.append_file(&name, &mut File::open(location)?)?;
            }
        }
        tar.into_inner()?.finish()?.into_inner()?.sync_all()
    })();
    match result {
        Ok(()) => std::fs::rename(&tmp, file),
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            Err(err)
        }
    }
}

/// Puts the content of archive `file` back to `locations` (same order as when packed). Each
/// location is first extracted next to its place, then swapped in, so a failure never leaves a
/// half-restored folder. A location absent from the archive is removed (it did not exist then).
pub fn unpack(file: &Path, locations: &[PathBuf]) -> io::Result<()> {
    let staging: Vec<PathBuf> = locations.iter().map(|l| sibling(l, "restore")).collect();
    for s in &staging {
        remove(s)?;
    }
    let result = extract(file, &staging);
    if let Err(err) = result {
        for s in &staging {
            let _ = remove(s);
        }
        return Err(err);
    }
    for (location, staged) in locations.iter().zip(&staging) {
        let old = sibling(location, "old");
        remove(&old)?;
        if std::fs::symlink_metadata(location).is_ok() {
            std::fs::rename(location, &old)?;
        }
        if std::fs::symlink_metadata(staged).is_ok() {
            std::fs::rename(staged, location)?;
        }
        remove(&old)?;
    }
    Ok(())
}

fn extract(file: &Path, staging: &[PathBuf]) -> io::Result<()> {
    let mut tar = tar::Archive::new(GzDecoder::new(BufReader::new(File::open(file)?)));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let mut parts = path.components();
        let Some(Component::Normal(first)) = parts.next() else {
            continue;
        };
        let Some(target) = first
            .to_str()
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|i| staging.get(i))
        else {
            continue;
        };
        let rest: PathBuf = parts.collect();
        // Only plain names below the location: never `..` nor absolute paths.
        if rest
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            continue;
        }
        let dest = if rest.as_os_str().is_empty() {
            target.clone()
        } else {
            target.join(&rest)
        };
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if entry.header().entry_type().is_dir() {
            std::fs::create_dir_all(&dest)?;
        } else if entry.header().entry_type().is_file() {
            entry.unpack(&dest)?;
        }
    }
    Ok(())
}

/// `<parent>/.<name>.lico-<what>`: a hidden working copy next to `path`.
fn sibling(path: &Path, what: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.lico-{what}"))
}

/// Removes a file or folder; missing is fine.
fn remove(path: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn read(p: &Path) -> String {
        fs::read_to_string(p).unwrap()
    }

    #[test]
    fn pack_then_unpack_restores_folders_and_files() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("Saves");
        fs::create_dir_all(saves.join("slots/empty")).unwrap();
        fs::write(saves.join("slots/1.sav"), "one").unwrap();
        fs::write(saves.join("profile"), "p").unwrap();
        let config = dir.path().join("settings.ini");
        fs::write(&config, "volume=3").unwrap();
        let locations = vec![saves.clone(), config.clone()];
        let archive = dir.path().join("v1.tar.gz");
        let before = fingerprint(&locations);
        pack(&locations, &archive).unwrap();
        assert!(archive.is_file());
        assert_eq!(total_size(&locations), 3 + 1 + 8);

        // The game changes things: a new file, a modified one, the config removed.
        fs::write(saves.join("slots/2.sav"), "two").unwrap();
        fs::write(saves.join("slots/1.sav"), "one, later").unwrap();
        fs::remove_file(&config).unwrap();
        assert_ne!(fingerprint(&locations), before);

        unpack(&archive, &locations).unwrap();
        assert_eq!(read(&saves.join("slots/1.sav")), "one");
        assert!(!saves.join("slots/2.sav").exists());
        assert!(saves.join("slots/empty").is_dir());
        assert_eq!(read(&config), "volume=3");
        // No working copies left behind.
        let names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("lico-"))
            .collect();
        assert!(names.is_empty(), "{names:?}");
    }

    #[test]
    fn location_missing_from_the_archive_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let later = dir.path().join("later.sav");
        let archive = dir.path().join("v.tar.gz");
        pack(std::slice::from_ref(&later), &archive).unwrap();
        fs::write(&later, "created after").unwrap();
        unpack(&archive, std::slice::from_ref(&later)).unwrap();
        assert!(!later.exists());
    }

    #[test]
    fn broken_archive_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("save.dat");
        fs::write(&save, "current").unwrap();
        let archive = dir.path().join("bad.tar.gz");
        fs::write(&archive, "not an archive").unwrap();
        assert!(unpack(&archive, std::slice::from_ref(&save)).is_err());
        assert_eq!(read(&save), "current");
        assert!(pack(&[save], &dir.path().join("missing/dir/v.tar.gz")).is_err());
    }
}
