//! lico's own GE-Proton builds (`BuildStore`): one folder per build under `<data>/proton`, and
//! what lico remembers about them (`BuildState`, `state.json`). Heroic's folder is never
//! written. Must not decide what to install or remove.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lico_core::model::proton::BuildVersion;
use serde::{Deserialize, Serialize};

use super::tree;

/// What lico remembers between two starts. Times are Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildState {
    /// Build of the automatic games, and since when.
    pub active: Option<String>,
    pub active_since: u64,
    /// The one before.
    pub previous: Option<String>,
    /// Build chosen by the last check, still to be installed.
    pub candidate: Option<String>,
    /// Older build asked by "back to the previous version".
    pub wanted: Option<String>,
    pub last_check: u64,
    /// Builds their author advises against.
    pub withdrawn: BTreeSet<String>,
}

/// The builds installed by lico.
pub struct BuildStore {
    pub dir: PathBuf,
    state: Mutex<BuildState>,
}

/// Unix seconds of `time`.
pub fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The opposite of `seconds`.
pub fn time(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

impl BuildStore {
    /// Opens the folder `dir` (created with the first build).
    pub fn open(dir: PathBuf) -> Self {
        let state = std::fs::read_to_string(dir.join("state.json"))
            .ok()
            .and_then(|text| {
                serde_json::from_str(&text)
                    .inspect_err(|err| tracing::warn!(%err, "Proton state unreadable, reset"))
                    .ok()
            })
            .unwrap_or_default();
        Self {
            dir,
            state: Mutex::new(state),
        }
    }

    fn lock(&self) -> MutexGuard<'_, BuildState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn state(&self) -> BuildState {
        self.lock().clone()
    }

    /// Changes the state and writes it down.
    pub fn update(&self, change: impl FnOnce(&mut BuildState)) {
        let mut state = self.lock();
        let before = state.clone();
        change(&mut state);
        if *state == before {
            return;
        }
        let written = serde_json::to_string_pretty(&*state)
            .map_err(std::io::Error::other)
            .and_then(|text| tree::write_atomic(&self.dir.join("state.json"), &text));
        if let Err(err) = written {
            tracing::warn!(%err, "cannot remember the Proton builds' state");
        }
    }

    pub fn folder(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// The `proton` program of `name`, if installed.
    pub fn script(&self, name: &str) -> Option<PathBuf> {
        BuildVersion::parse(name)?;
        Some(self.folder(name).join("proton")).filter(|p| p.is_file())
    }

    /// Installed builds, newest first.
    pub fn installed(&self) -> Vec<String> {
        let mut names: Vec<(BuildVersion, String)> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| self.script(name).is_some())
            .filter_map(|name| BuildVersion::parse(&name).map(|v| (v, name)))
            .collect();
        names.sort_by(|a, b| b.cmp(a));
        names.into_iter().map(|(_, name)| name).collect()
    }

    /// The build `script` belongs to, when it is one of lico's.
    pub fn owner(&self, script: &Path) -> Option<String> {
        let first = script.strip_prefix(&self.dir).ok()?.components().next()?;
        let name = first.as_os_str().to_str()?;
        BuildVersion::parse(name).map(|_| name.to_owned())
    }
}

/// Name and build date written in a build folder (`version`: `1774238111 GE-Proton10-34`).
pub fn identity(folder: &Path) -> Option<(String, SystemTime)> {
    let text = std::fs::read_to_string(folder.join("version")).ok()?;
    let (date, name) = text.trim().split_once(' ')?;
    BuildVersion::parse(name)?;
    Some((name.to_owned(), time(date.parse().ok()?)))
}

/// Puts a fake build in a folder.
#[cfg(test)]
pub fn fake_build(folder: &Path, name: &str) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("proton"), "#!/bin/sh\n").unwrap();
    std::fs::write(folder.join("version"), format!("1774238111 {name}\n")).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_builds_and_keeps_its_state() {
        let tmp = tempfile::tempdir().unwrap();
        let store = BuildStore::open(tmp.path().join("proton"));
        assert!(store.installed().is_empty());
        for name in ["GE-Proton11-9", "GE-Proton11-19", "GE-Proton10-34"] {
            fake_build(&store.folder(name), name);
        }
        std::fs::create_dir_all(store.folder("GE-Proton12-1")).unwrap();
        fake_build(&store.folder(".new"), "GE-Proton12-2");
        assert_eq!(
            store.installed(),
            ["GE-Proton11-19", "GE-Proton11-9", "GE-Proton10-34"]
        );
        let script = store.script("GE-Proton11-9").unwrap();
        assert_eq!(store.owner(&script).as_deref(), Some("GE-Proton11-9"));
        assert_eq!(store.owner(Path::new("/usr/bin/proton")), None);
        assert_eq!(store.script(".."), None);
        let (name, built) = identity(&store.folder("GE-Proton11-9")).unwrap();
        assert_eq!(
            (name.as_str(), seconds(built)),
            ("GE-Proton11-9", 1_774_238_111)
        );

        store.update(|s| s.active = Some("GE-Proton11-19".into()));
        let again = BuildStore::open(store.dir.clone());
        assert_eq!(again.state().active.as_deref(), Some("GE-Proton11-19"));
        std::fs::write(store.dir.join("state.json"), "{").unwrap();
        assert_eq!(
            BuildStore::open(store.dir.clone()).state(),
            BuildState::default()
        );
    }
}
