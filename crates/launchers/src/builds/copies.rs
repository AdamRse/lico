//! Copies of Windows prefixes made before another Proton build changes them (`PrefixCopies`):
//! one per prefix, in `<data>/prefix-copies`. `swap` puts a copy back with the newest saves and
//! keeps the replaced prefix as the new copy, so nothing is ever lost. Proton itself cannot go
//! back: an older build runs on the newer files without a word.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lico_core::model::proton::{BuildVersion, CopyOf};
use lico_core::model::text;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::store::identity;
use super::tree;

/// Room left on the disk after any copy or download.
pub const SPARE_BYTES: u64 = 2 << 30;

/// Description of a copy (`info.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyInfo {
    /// The prefix it was made from.
    pub prefix: PathBuf,
    /// Build the prefix was used with.
    pub build: String,
    /// Build it was made for.
    pub before: String,
}

impl CopyInfo {
    pub fn as_rule(&self) -> CopyOf<'_> {
        CopyOf {
            build: &self.build,
            before: &self.before,
        }
    }
}

/// Why no copy was made.
#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error("the prefix is too big ({0} MB)")]
    TooBig(u64),
    #[error("not enough room on the disk")]
    NoRoom,
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// The copies of every prefix.
pub struct PrefixCopies {
    pub dir: PathBuf,
}

impl PrefixCopies {
    /// Folder of the copy of `prefix`: readable, unique per path.
    fn folder(&self, prefix: &Path) -> PathBuf {
        let name = prefix
            .file_name()
            .map(|n| text::slug(&n.to_string_lossy()))
            .unwrap_or_default();
        let hash = Sha256::digest(prefix.to_string_lossy().as_bytes());
        let hash: String = hash.iter().take(4).map(|b| format!("{b:02x}")).collect();
        self.dir.join(format!("{name}-{hash}"))
    }

    /// The copy of `prefix`, if there is one.
    pub fn info(&self, prefix: &Path) -> Option<CopyInfo> {
        let folder = self.folder(prefix);
        read_info(&folder).filter(|_| folder.join("prefix").is_dir())
    }

    /// Copies `prefix` before `next` runs on it, replacing the former copy once done.
    pub fn make(
        &self,
        prefix: &Path,
        last: &str,
        next: &str,
        max_bytes: u64,
    ) -> Result<(), CopyError> {
        let size = tree::size(prefix);
        if size > max_bytes {
            return Err(CopyError::TooBig(size >> 20));
        }
        if tree::free_space(&self.dir)? < size + SPARE_BYTES {
            return Err(CopyError::NoRoom);
        }
        let new = self.staging(prefix)?;
        tree::copy_tree(prefix, &new.join("prefix")).inspect_err(|_| {
            let _ = tree::remove(&new);
        })?;
        self.finish(prefix, &new, last, next)?;
        Ok(())
    }

    /// Repairs an exchange cut short (power cut): the prefix always exists afterwards.
    pub fn recover(&self, prefix: &Path) -> io::Result<()> {
        let replaced = tree::sibling(prefix, "old");
        if !replaced.exists() {
            return Ok(());
        }
        tracing::warn!(prefix = %prefix.display(), "repairing an interrupted exchange");
        if !prefix.exists() {
            return fs::rename(&replaced, prefix);
        }
        // Only the last step was missing: what was replaced becomes the copy.
        let unknown = || "unknown".to_owned();
        let build = last_build(&replaced).unwrap_or_else(unknown);
        let before = last_build(prefix).unwrap_or_else(unknown);
        let new = self.staging(prefix)?;
        tree::move_tree(&replaced, &new.join("prefix"))?;
        self.finish(prefix, &new, &build, &before)
    }

    /// Exchanges `prefix` (used with `current`) and its copy. The paths `kept` (relative to the
    /// prefix: saves) stay as they are now.
    pub fn swap(&self, prefix: &Path, current: &str, kept: &[PathBuf]) -> Result<(), CopyError> {
        self.recover(prefix)?;
        let missing = || io::Error::new(io::ErrorKind::NotFound, "no copy of this game");
        let info = self.info(prefix).ok_or_else(missing)?;
        let copy = self.folder(prefix).join("prefix");
        for (from, near) in [(&copy, prefix), (&prefix.to_path_buf(), &*self.dir)] {
            if tree::free_space(near)? < tree::size(from) + SPARE_BYTES {
                return Err(CopyError::NoRoom);
            }
        }
        let restored = tree::sibling(prefix, "restore");
        let replaced = tree::sibling(prefix, "old");
        tree::remove(&restored)?;
        let prepared = tree::copy_tree(&copy, &restored)
            .and_then(|()| kept.iter().try_for_each(|rel| keep(prefix, &restored, rel)));
        if let Err(err) = prepared {
            let _ = tree::remove(&restored);
            return Err(err.into());
        }
        fs::rename(prefix, &replaced)?;
        if let Err(err) = fs::rename(&restored, prefix) {
            fs::rename(&replaced, prefix)?;
            return Err(err.into());
        }
        // The game is back in order; from here on only the new copy can fail.
        let new = self.staging(prefix)?;
        tree::move_tree(&replaced, &new.join("prefix"))?;
        self.finish(prefix, &new, current, &info.build)?;
        Ok(())
    }

    /// Repairs interrupted exchanges, then removes the copies whose prefix is gone (game
    /// uninstalled in Heroic).
    pub fn clean(&self) {
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let folder = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let info = read_info(&folder).filter(|_| !name.ends_with("-new"));
            let gone = match &info {
                Some(info) => {
                    if let Err(err) = self.recover(&info.prefix) {
                        tracing::warn!(%err, "cannot repair a prefix");
                        continue;
                    }
                    // A disk not plugged in: the folder above is missing too.
                    !info.prefix.exists() && info.prefix.parent().is_some_and(Path::exists)
                }
                None => name.ends_with("-new"),
            };
            if gone {
                tracing::info!(copy = name, "prefix copy removed: its game is gone");
                if let Err(err) = tree::remove(&folder) {
                    tracing::warn!(%err, "cannot remove a prefix copy");
                }
            }
        }
    }

    /// An empty folder for the next copy.
    fn staging(&self, prefix: &Path) -> io::Result<PathBuf> {
        let mut name = self.folder(prefix).into_os_string();
        name.push("-new");
        let new = PathBuf::from(name);
        tree::remove(&new)?;
        fs::create_dir_all(&new)?;
        Ok(new)
    }

    /// Describes the copy in `new`, then puts it in the place of the former one.
    fn finish(&self, prefix: &Path, new: &Path, build: &str, before: &str) -> io::Result<()> {
        let info = CopyInfo {
            prefix: prefix.to_path_buf(),
            build: build.to_owned(),
            before: before.to_owned(),
        };
        let text = serde_json::to_string_pretty(&info).map_err(io::Error::other)?;
        tree::write_atomic(&new.join("info.json"), &text)?;
        let folder = self.folder(prefix);
        tree::remove(&folder)?;
        fs::rename(new, folder)
    }
}

fn read_info(folder: &Path) -> Option<CopyInfo> {
    let text = fs::read_to_string(folder.join("info.json")).ok()?;
    serde_json::from_str(&text).ok()
}

/// Replaces `rel` in the folder `to` by what it is in `from`. Skipped when it leads out of the
/// prefix (user's link to another folder): it is not touched by the exchange then.
fn keep(from: &Path, to: &Path, rel: &Path) -> io::Result<()> {
    let (from, to) = (from.canonicalize()?, to.canonicalize()?);
    let Ok(source) = from.join(rel).canonicalize() else {
        return Ok(());
    };
    let Ok(rel) = source.strip_prefix(&from) else {
        return Ok(());
    };
    let (Some(parent), Some(name)) = (rel.parent(), rel.file_name()) else {
        return Ok(());
    };
    // Folder by folder: a link of the copy must not lead the saves elsewhere.
    let mut place = to;
    for part in parent.components() {
        place.push(part);
        if !fs::symlink_metadata(&place).is_ok_and(|m| m.is_dir()) {
            tree::remove(&place)?;
            fs::create_dir(&place)?;
        }
    }
    let target = place.join(name);
    tree::remove(&target)?;
    tree::copy_any(&source, &target)
}

/// Build that last ran on `prefix`; `None` when Proton never did. The prefix's own `version`
/// is not enough: since GE-Proton 11 several builds write the same one (`11.0-100`), but
/// `config_info` holds the path of the build.
pub fn last_build(prefix: &Path) -> Option<String> {
    let version = fs::read_to_string(prefix.join("version")).ok()?;
    let version = version.trim();
    if version.is_empty() {
        return None;
    }
    if BuildVersion::parse(version).is_some() {
        return Some(version.to_owned());
    }
    let from_path = || {
        let config = fs::read_to_string(prefix.join("config_info")).ok()?;
        let files = Path::new(config.lines().nth(1)?)
            .ancestors()
            .find(|p| p.file_name().is_some_and(|n| n == "files"))?;
        let folder = files.parent()?;
        let name = folder.file_name()?.to_str()?;
        match BuildVersion::parse(name) {
            Some(_) => Some(name.to_owned()),
            None => identity(folder).map(|(name, _)| name),
        }
    };
    Some(from_path().unwrap_or_else(|| version.to_owned()))
}

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;
