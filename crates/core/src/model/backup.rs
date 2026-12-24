//! What to do with the copy of a downloaded game already on the NAS: `plan_installers` (GOG's
//! installers, add-ons included) and `plan_archive` compare names, versions and sizes, and give
//! what to send and remove (`BackupPlan`), or the question only the user can answer
//! (`BackupConflict`). Pure: the lists of files are given.

use std::cmp::Ordering;

use super::release::{ReleaseName, installer_stem};

/// A file of the backup, here or on the NAS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupFile {
    pub name: String,
    pub size: u64,
}

/// What to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupPlan {
    /// The NAS has all of it.
    UpToDate,
    /// The NAS has a newer version, which is kept: this one.
    NasNewer(String),
    /// Send `send`, then remove `remove`, which it replaces.
    Copy {
        send: Vec<String>,
        remove: Vec<String>,
    },
    Ask(BackupConflict),
}

/// Why lico cannot choose alone, with both versions as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupConflict {
    pub reason: ConflictReason,
    pub pc: String,
    pub nas: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictReason {
    /// Same version, but this file is not the same.
    OtherContent(String),
    /// The names do not tell which one is newer.
    UnknownOrder,
    /// This PC's is newer, but only the NAS has these add-ons.
    AddonsOnlyOnNas(Vec<String>),
    /// The NAS's is newer, but only this PC has these add-ons.
    AddonsOnlyHere(Vec<String>),
}

/// One installer and the files that go with it.
struct Release<'a> {
    stem: &'a str,
    name: ReleaseName,
    files: Vec<&'a BackupFile>,
}

/// Groups files by installer, the shortest names (the games) first. Other files are left out.
fn releases(files: &[BackupFile]) -> Vec<Release<'_>> {
    let mut found: Vec<Release> = Vec::new();
    for file in files {
        let (Some(stem), Some(name)) = (
            installer_stem(&file.name),
            ReleaseName::of_installer(&file.name),
        ) else {
            continue;
        };
        match found.iter_mut().find(|r| r.stem == stem) {
            Some(release) => release.files.push(file),
            None => found.push(Release {
                stem,
                name,
                files: vec![file],
            }),
        }
    }
    found.sort_by_key(|r| r.name.words.len());
    found
}

/// How the NAS stands for one installer of this PC.
enum Standing {
    Absent,
    /// The same one, these files excepted.
    Same(Vec<String>),
    /// The same one with another content for this file.
    Other(String),
    PcNewer,
    NasNewer(String),
    Unknown(String),
}

fn names<'a>(files: impl IntoIterator<Item = &'a &'a BackupFile>) -> Vec<String> {
    files.into_iter().map(|f| f.name.clone()).collect()
}

/// Files of `mine` the NAS lacks, or the first one it has with another size.
fn missing(mine: &[&BackupFile], theirs: &[&BackupFile]) -> Result<Vec<String>, String> {
    let mut missing = Vec::new();
    for file in mine {
        match theirs.iter().find(|t| t.name == file.name) {
            None => missing.push(file.name.clone()),
            Some(other) if other.size != file.size => return Err(file.name.clone()),
            Some(_) => {}
        }
    }
    Ok(missing)
}

/// Compares `mine` with the NAS's releases of the same thing; also gives the older files.
fn standing(mine: &Release, nas: &[Release]) -> (Standing, Vec<String>) {
    let (mut standing, mut old) = (Standing::Absent, Vec::new());
    let same_thing =
        |r: &&Release| r.name.words == mine.name.words && r.name.bits64 == mine.name.bits64;
    for theirs in nas.iter().filter(same_thing) {
        if theirs.stem == mine.stem {
            standing = match missing(&mine.files, &theirs.files) {
                Ok(files) => Standing::Same(files),
                Err(file) => return (Standing::Other(file), old),
            };
            continue;
        }
        let version = theirs.name.version_text();
        match theirs.name.compare(&mine.name) {
            Some(Ordering::Less) => {
                old.extend(names(&theirs.files));
                if matches!(standing, Standing::Absent) {
                    standing = Standing::PcNewer;
                }
            }
            Some(Ordering::Greater) => return (Standing::NasNewer(version), old),
            _ => return (Standing::Unknown(version), old),
        }
    }
    (standing, old)
}

/// What to do with the installers `pc` (a game and its add-ons) next to those of the NAS.
pub fn plan_installers(pc: &[BackupFile], nas: &[BackupFile]) -> BackupPlan {
    let (here, there) = (releases(pc), releases(nas));
    let Some((game, addons)) = here.split_first() else {
        return BackupPlan::UpToDate;
    };
    let ask = |reason, nas: String| {
        BackupPlan::Ask(BackupConflict {
            reason,
            pc: game.name.version_text(),
            nas,
        })
    };
    // Add-ons of `a` that `b` lacks, whatever their version.
    let only_in = |a: &[Release], b: &[Release]| -> Vec<String> {
        a.iter()
            .filter(|r| r.name.is_addon_of(&game.name))
            .filter(|r| !b.iter().any(|o| o.name.words == r.name.words))
            .map(|r| r.name.title())
            .collect()
    };
    let (state, mut remove) = standing(game, &there);
    let mut send = match state {
        Standing::Absent => names(&game.files),
        Standing::Same(files) => files,
        Standing::PcNewer => {
            let lost = only_in(&there, &here);
            if !lost.is_empty() {
                let nas = there.iter().find(|r| r.name.words == game.name.words);
                let version = nas.map_or_else(String::new, |r| r.name.version_text());
                return ask(ConflictReason::AddonsOnlyOnNas(lost), version);
            }
            names(&game.files)
        }
        Standing::NasNewer(version) => {
            let extra = only_in(&here, &there);
            return if extra.is_empty() {
                BackupPlan::NasNewer(version)
            } else {
                ask(ConflictReason::AddonsOnlyHere(extra), version)
            };
        }
        Standing::Other(file) => {
            return ask(ConflictReason::OtherContent(file), game.name.version_text());
        }
        Standing::Unknown(version) => return ask(ConflictReason::UnknownOrder, version),
    };
    for addon in addons {
        let (state, old) = standing(addon, &there);
        match state {
            Standing::Absent | Standing::PcNewer => send.extend(names(&addon.files)),
            Standing::Same(files) => send.extend(files),
            // Newer than this PC's: nothing is lost by keeping it.
            Standing::NasNewer(_) => {}
            Standing::Other(file) => {
                let version = addon.name.version_text();
                return ask(ConflictReason::OtherContent(file), version);
            }
            Standing::Unknown(version) => return ask(ConflictReason::UnknownOrder, version),
        }
        remove.extend(old);
    }
    copy(send, remove)
}

fn copy(send: Vec<String>, remove: Vec<String>) -> BackupPlan {
    if send.is_empty() && remove.is_empty() {
        BackupPlan::UpToDate
    } else {
        BackupPlan::Copy { send, remove }
    }
}

/// The user chose this PC's installers: the NAS ends with exactly these.
pub fn replace_installers(pc: &[BackupFile], nas: &[BackupFile]) -> BackupPlan {
    let installers = nas
        .iter()
        .filter(|f| ReleaseName::of_installer(&f.name).is_some());
    replace(pc, installers)
}

fn replace<'a>(pc: &[BackupFile], nas: impl Iterator<Item = &'a BackupFile>) -> BackupPlan {
    let nas: Vec<&BackupFile> = nas.collect();
    let send = pc.iter().filter(|f| !nas.contains(f));
    let remove = nas
        .iter()
        .filter(|f| !pc.iter().any(|mine| mine.name == f.name));
    copy(send.map(|f| f.name.clone()).collect(), names(remove))
}

/// The archives of `nas` holding the same game as the one titled `title`.
fn same_game<'a>(
    title: &str,
    nas: &'a [(BackupFile, String)],
) -> Vec<(&'a BackupFile, ReleaseName)> {
    let Some(mine) = ReleaseName::of_title(title) else {
        return Vec::new();
    };
    nas.iter()
        .filter_map(|(file, title)| Some((file, ReleaseName::of_title(title)?)))
        .filter(|(_, name)| name.words == mine.words)
        .collect()
}

/// What to do with the archive `pc` next to those of the NAS; each with the title its name gives.
pub fn plan_archive(pc: (&BackupFile, &str), nas: &[(BackupFile, String)]) -> BackupPlan {
    let (file, title) = pc;
    let mine = ReleaseName::of_title(title);
    let text = |name: Option<&ReleaseName>| name.map_or("?".into(), ReleaseName::version_text);
    let ask = |reason, nas: String| {
        BackupPlan::Ask(BackupConflict {
            reason,
            pc: text(mine.as_ref()),
            nas,
        })
    };
    let mut remove = Vec::new();
    let same_name = nas.iter().find(|(f, _)| f.name == file.name);
    if let Some((other, _)) = same_name.filter(|(f, _)| f.size != file.size) {
        let version = text(mine.as_ref());
        return ask(ConflictReason::OtherContent(other.name.clone()), version);
    }
    for (other, name) in same_game(title, nas) {
        if other.name == file.name {
            continue;
        }
        let order = mine.as_ref().and_then(|mine| name.compare(mine));
        match order {
            Some(Ordering::Less) => remove.push(other.name.clone()),
            Some(Ordering::Greater) => return BackupPlan::NasNewer(name.version_text()),
            _ => return ask(ConflictReason::UnknownOrder, name.version_text()),
        }
    }
    let send = same_name.is_none().then(|| file.name.clone());
    copy(send.into_iter().collect(), remove)
}

/// The user chose this PC's archive: the others of the same game go.
pub fn replace_archive(pc: (&BackupFile, &str), nas: &[(BackupFile, String)]) -> BackupPlan {
    let same_name = nas.iter().map(|(f, _)| f).filter(|f| f.name == pc.0.name);
    let others = same_game(pc.1, nas).into_iter().map(|(f, _)| f);
    let others = others.filter(|f| f.name != pc.0.name);
    replace(std::slice::from_ref(pc.0), same_name.chain(others))
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
