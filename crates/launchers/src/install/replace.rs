//! Installing a game again (`Aside`): its old files are put aside, under a hidden name of the
//! same disk, until the new ones are there. Then the saves they held are put back (or every save
//! is erased, if the user asked) and they are removed; after a failure they take their place
//! again, also at the next start if lico was killed (`recover`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lico_core::CoreError;
use lico_core::model::native::attr;
use lico_core::model::twin::own_folder;
use lico_core::model::{Game, NativeGame, SourceId};

use super::InstallerParts;
use super::follow::Stop;
use crate::builds::tree;

/// Files bigger than this are not the player's.
const PLAYER_FILE: u64 = 64 * 1024 * 1024;
/// Ends of files that never are saves.
const PROGRAMS: [&str; 6] = ["exe", "dll", "so", "bat", "sh", "pak"];

/// The old files of a game.
pub struct Aside<'a> {
    parts: &'a InstallerParts,
    old: &'a Game,
    keep_saves: bool,
    /// Where they were; they are now at `aside(place)`.
    folder: Option<PathBuf>,
    /// The Windows files, only when the saves are not kept.
    prefix: Option<PathBuf>,
    saves: Vec<PathBuf>,
}

fn aside(place: &Path) -> PathBuf {
    tree::sibling(place, "old")
}

/// The same once the new installation is whole: only the removal is left.
fn done(place: &Path) -> PathBuf {
    tree::sibling(place, "done")
}

/// lico's default Windows files of `game`; `None` if the user chose their folder.
fn default_prefix(parts: &InstallerParts, game: &Game) -> Option<PathBuf> {
    let chosen = NativeGame::from_game(game).prefix.is_some();
    (!chosen).then(|| parts.prefixes.join(&game.external_id))
}

fn failed(what: &str, err: io::Error) -> Stop {
    CoreError::backend(what.to_owned(), err).into()
}

impl<'a> Aside<'a> {
    /// Puts the files of `old` aside.
    pub fn take(parts: &'a InstallerParts, old: &'a Game, keep_saves: bool) -> Result<Self, Stop> {
        let games_dir = (parts.games_dir)();
        let holds_more = |dir: &Path| {
            let inside = [Some(&games_dir), Some(&parts.prefixes), parts.home.as_ref()];
            dir.parent().is_none() || inside.into_iter().flatten().any(|p| p.starts_with(dir))
        };
        let folder = own_folder(old).filter(|dir| dir.is_dir() && !holds_more(dir));
        let prefix = default_prefix(parts, old).filter(|p| !keep_saves && p.is_dir());
        // Read now: they are looked for where the game is.
        let saves = parts.saves.as_ref().map(|s| s.locations(old));
        let mut taken = Self {
            parts,
            old,
            keep_saves,
            folder: None,
            prefix: None,
            saves: saves.into_iter().flatten().map(|l| l.path).collect(),
        };
        let put_aside = |place: &Path| {
            let moved = settle(place).and_then(|()| fs::rename(place, aside(place)));
            moved.map_err(|err| failed("cannot put the old files aside", err))
        };
        if let Some(folder) = folder {
            put_aside(&folder)?;
            taken.folder = Some(folder);
        }
        if let Some(prefix) = prefix {
            if let Err(stop) = put_aside(&prefix) {
                taken.put_back();
                return Err(stop);
            }
            taken.prefix = Some(prefix);
        }
        Ok(taken)
    }

    fn places(&self) -> impl Iterator<Item = &PathBuf> {
        self.folder.iter().chain(&self.prefix)
    }

    /// The installation failed: everything as it was.
    pub fn put_back(&self) {
        for place in self.places() {
            restore(place);
        }
        if let Err(err) = self.parts.games.upsert_game(self.old) {
            tracing::error!(%err, "cannot put the game back in the library");
        }
    }

    /// The game is installed again in `dir`: settles the saves and removes the old files.
    pub fn finish(&self, dir: Option<&Path>) -> Result<(), Stop> {
        if let (true, Some(place), Some(dir)) = (self.keep_saves, &self.folder, dir)
            && let Err(err) = self.return_saves(place, dir)
        {
            return Err(failed("cannot copy the saves of the game", err));
        }
        for place in self.places() {
            // From now on, they are not put back whatever happens. Needs no room on the disk.
            if let Err(err) = fs::rename(aside(place), done(place)) {
                tracing::warn!(place = %place.display(), %err, "old files not marked");
            }
        }
        if !self.keep_saves {
            self.erase_saves();
        }
        for place in self.places() {
            if let Err(err) = tree::remove(&done(place)) {
                tracing::warn!(place = %place.display(), %err, "old files not removed");
            }
        }
        Ok(())
    }

    /// Copies the saves of the old folder into the new one.
    fn return_saves(&self, place: &Path, dir: &Path) -> io::Result<()> {
        let old = aside(place);
        if self.saves.is_empty() {
            // Where this game saves is not known: what was written while playing is kept.
            let since = installed_at(self.old);
            return since.map_or(Ok(()), |since| return_played(&old, dir, since));
        }
        for save in &self.saves {
            let Ok(inside) = save.strip_prefix(place) else {
                continue;
            };
            // The whole folder: no way to tell the saves from the game.
            if inside.as_os_str().is_empty() {
                if let Some(since) = installed_at(self.old) {
                    return_played(&old, dir, since)?;
                }
                continue;
            }
            let (from, to) = (old.join(inside), dir.join(inside));
            if fs::symlink_metadata(&from).is_err() {
                continue;
            }
            tree::remove(&to)?;
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            tree::copy_any(&from, &to)?;
        }
        Ok(())
    }

    /// Erases the saves outside of the folders put aside, and lico's versions.
    fn erase_saves(&self) {
        for save in &self.saves {
            if self.places().any(|p| save.starts_with(p)) {
                continue;
            }
            if self.is_shared(save) {
                tracing::warn!(path = %save.display(), "not erased: holds more than saves");
                continue;
            }
            match tree::remove(save) {
                Ok(()) => tracing::info!(path = %save.display(), "save erased"),
                Err(err) => tracing::warn!(path = %save.display(), %err, "save not erased"),
            }
        }
        let Some(saves) = &self.parts.saves else {
            return;
        };
        for version in saves.versions(&self.old.id).unwrap_or_default() {
            if let Err(err) = saves.delete_version(&version) {
                tracing::warn!(%err, "save version not erased");
            }
        }
    }

    /// Whether `path` is a folder of the user or of the system, chosen by mistake as a save.
    fn is_shared(&self, path: &Path) -> bool {
        let Some(home) = &self.parts.home else {
            return true;
        };
        let usual = [".local/share", ".config", ".local", ".cache"].map(|p| home.join(p));
        path.components().count() < 4
            || home.starts_with(path)
            || path.parent() == Some(home)
            || usual.iter().any(|p| p == path)
    }
}

/// When the last installation of `game` ended.
fn installed_at(game: &Game) -> Option<SystemTime> {
    let written = game.attribute(attr::INSTALLED_AT);
    let at = written.and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s.parse().ok()?)));
    at.or(game.added_at)
}

/// Copies from `old` to `new` the files written after `since`, except parts of the game.
fn return_played(old: &Path, new: &Path, since: SystemTime) -> io::Result<()> {
    for entry in fs::read_dir(old)? {
        let entry = entry?;
        let (from, to) = (entry.path(), new.join(entry.file_name()));
        let meta = fs::symlink_metadata(&from)?;
        if meta.is_dir() {
            return_played(&from, &to, since)?;
            continue;
        }
        let extension = from.extension().unwrap_or_default().to_string_lossy();
        let part = PROGRAMS.contains(&extension.to_lowercase().as_str());
        if !meta.is_file() || part || meta.len() > PLAYER_FILE || meta.modified()? <= since {
            continue;
        }
        tree::remove(&to)?;
        fs::create_dir_all(new)?;
        tree::copy_any(&from, &to)?;
    }
    Ok(())
}

/// Gives the old files their place again.
fn restore(place: &Path) {
    let old = aside(place);
    if !old.is_dir() {
        return;
    }
    let put = tree::remove(place).and_then(|()| fs::rename(&old, place));
    match put {
        Ok(()) => tracing::info!(place = %place.display(), "old files put back"),
        Err(err) => tracing::error!(place = %place.display(), %err, "old files not put back"),
    }
}

/// Ends what an installation cut short (lico killed, power cut) left at `place`.
fn settle(place: &Path) -> io::Result<()> {
    restore(place);
    tree::remove(&done(place))
}

/// Settles every game of the library, before anything else is installed.
pub fn recover(parts: &InstallerParts) {
    let games = parts.games.games().unwrap_or_default();
    for game in games.iter().filter(|g| g.source == SourceId::NATIVE) {
        let places = own_folder(game)
            .into_iter()
            .chain(default_prefix(parts, game));
        for place in places {
            if let Err(err) = settle(&place) {
                tracing::warn!(place = %place.display(), %err, "old files not removed");
            }
        }
    }
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
