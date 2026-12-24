//! NAS section logic: connection form <-> `NasSettings` (validation: host when enabled, port
//! 1–65535 or empty), the save states summary (counts, conflicts, errors), and the codes the
//! Slint side uses for problems and item states. Pure (no Slint, no I/O).

use lico_core::model::{GameId, GameSync, ItemKind, LibraryItem, Place, SyncState};
use lico_core::services::RemoteProblem;

use crate::settings::NasSettings;

/// Form fields, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NasForm {
    pub enabled: bool,
    pub backend: String,
    pub host: String,
    pub port: String,
    pub user: String,
    /// Log in with a key, not a password.
    pub use_key: bool,
    pub ssh_key: String,
    /// A password is stored or typed.
    pub has_password: bool,
    pub path: String,
    pub games_dir: String,
}

/// Why the form cannot be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NasFormError {
    NoHost,
    BadPort,
    NoPassword,
}

fn optional(text: &str) -> Option<String> {
    Some(text.trim().to_owned()).filter(|t| !t.is_empty())
}

impl NasForm {
    pub fn from_settings(s: &NasSettings, has_password: bool) -> Self {
        Self {
            enabled: s.enabled,
            backend: s.backend.clone(),
            host: s.host.clone(),
            port: s.port.map(|p| p.to_string()).unwrap_or_default(),
            user: s.user.clone().unwrap_or_default(),
            ssh_key: s.ssh_key.clone().unwrap_or_default(),
            // A NAS used without a password works with a key, maybe one of the usual ones.
            use_key: !has_password && !s.host.is_empty(),
            has_password,
            path: s.path.clone(),
            games_dir: s.games_dir.clone(),
        }
    }

    pub fn to_settings(&self) -> Result<NasSettings, NasFormError> {
        let host = self.host.trim();
        if self.enabled && host.is_empty() {
            return Err(NasFormError::NoHost);
        }
        let port = match self.port.trim() {
            "" => None,
            p => Some(
                p.parse::<u16>()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or(NasFormError::BadPort)?,
            ),
        };
        // A mounted folder has no login.
        let logs_in = protocol_code(&self.backend) != OTHER;
        if self.enabled && logs_in && !self.use_key && !self.has_password {
            return Err(NasFormError::NoPassword);
        }
        Ok(NasSettings {
            enabled: self.enabled,
            backend: self.backend.clone(),
            host: host.to_owned(),
            port,
            user: optional(&self.user),
            ssh_key: optional(&self.ssh_key).filter(|_| self.use_key),
            path: self.path.trim().to_owned(),
            games_dir: self.games_dir.trim().to_owned(),
        })
    }
}

/// Protocols of the form, by UI code.
const PROTOCOLS: [&str; 2] = ["sftp", "rsync"];
/// UI code of a backend set by hand in `config.toml`.
const OTHER: i32 = 2;

/// UI code of a protocol: 0 SFTP, 1 rsync, 2 another one.
pub fn protocol_code(backend: &str) -> i32 {
    match PROTOCOLS.iter().position(|p| *p == backend) {
        Some(0) => 0,
        Some(_) => 1,
        None => OTHER,
    }
}

/// The protocol chosen in the form; `current` = the one set, kept if it is another one.
pub fn protocol(code: i32, current: &str) -> String {
    usize::try_from(code)
        .ok()
        .and_then(|i| PROTOCOLS.get(i))
        .map_or(current, |p| p)
        .to_owned()
}

/// One game in the conflicts or errors list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameLine {
    pub game: GameId,
    pub title: String,
    pub detail: String,
}

/// Save states of the library at a glance.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub synced: usize,
    pub pending: usize,
    pub failed: Vec<GameLine>,
    pub conflicts: Vec<GameLine>,
}

/// Counts and lists from the NAS states; `title` gives a game's title (`None` = not in the
/// library any more: skipped).
pub fn summary(states: &[GameSync], title: impl Fn(&GameId) -> Option<String>) -> Summary {
    let mut s = Summary::default();
    for state in states {
        let Some(name) = title(&state.game) else {
            continue;
        };
        let line = || GameLine {
            game: state.game.clone(),
            title: name.clone(),
            detail: state.detail.clone(),
        };
        match state.state {
            SyncState::Synced => s.synced += 1,
            SyncState::Pending => s.pending += 1,
            SyncState::Failed => s.failed.push(line()),
            SyncState::Conflict => s.conflicts.push(line()),
        }
    }
    let by_title = |a: &GameLine, b: &GameLine| a.title.to_lowercase().cmp(&b.title.to_lowercase());
    s.failed.sort_by(by_title);
    s.conflicts.sort_by(by_title);
    s
}

/// UI code of a problem: 1 unreachable, 2 login, 3 host key, 4 no rsync, 5 no space,
/// 6 local file, 7 other (detail), 8 not set up, 9 writing refused,
/// 10 no program to unpack (detail: which), 11 nothing to start (detail: where).
pub fn problem_code(problem: RemoteProblem) -> i32 {
    match problem {
        RemoteProblem::Unreachable => 1,
        RemoteProblem::Login => 2,
        RemoteProblem::HostKey => 3,
        RemoteProblem::NoTool => 4,
        RemoteProblem::NoSpace => 5,
        RemoteProblem::Local => 6,
        RemoteProblem::Failed => 7,
        RemoteProblem::NotConfigured => 8,
        RemoteProblem::Denied => 9,
        RemoteProblem::NoUnpacker => 10,
        RemoteProblem::NoProgram => 11,
    }
}

/// UI code of an item kind: 0 game, 1 ROMs, 2 emulator profiles, 3 BIOS, 4 archive, 5 emulator,
/// 6 installers.
pub fn kind_code(kind: ItemKind) -> i32 {
    match kind {
        ItemKind::Game => 0,
        ItemKind::Roms => 1,
        ItemKind::Profiles => 2,
        ItemKind::Bios => 3,
        ItemKind::Archive => 4,
        ItemKind::App => 5,
        ItemKind::Installer => 6,
    }
}

/// UI code of where the newest files of an item are, and how many files differ: 0 same on both
/// sides, 1 this PC only, 2 NAS only, 3 newer on the NAS, 4 newer on this PC, 5 more files on
/// the NAS, 6 more on this PC, 7 differences on both sides.
pub fn place_code(item: &LibraryItem) -> (i32, usize) {
    let c = &item.changes;
    match item.place() {
        Place::Both => (0, 0),
        Place::OnlyPc => (1, 0),
        Place::OnlyNas => (2, 0),
        Place::NasNewer => (3, c.nas_newer),
        Place::PcNewer => (4, c.pc_newer),
        Place::NasMore => (5, c.nas_only),
        Place::PcMore => (6, c.pc_only),
        Place::Mixed => (7, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::Comparison;

    #[test]
    fn form_round_trips_and_checks_host_and_port() {
        let settings = NasSettings {
            enabled: true,
            backend: "rsync".into(),
            host: "din".into(),
            port: Some(6032),
            user: Some("adam".into()),
            ssh_key: None,
            path: "/lico".into(),
            games_dir: "~/Games".into(),
        };
        let mut form = NasForm::from_settings(&settings, true);
        assert_eq!(form.port, "6032");
        assert_eq!(form.to_settings(), Ok(settings.clone()));
        form.user = "  ".into();
        form.port = String::new();
        let s = form.to_settings().unwrap();
        assert_eq!((s.user, s.port), (None, None));
        form.has_password = false;
        assert_eq!(form.to_settings(), Err(NasFormError::NoPassword));
        form.ssh_key = "~/.ssh/k".into();
        form.use_key = true;
        assert_eq!(form.to_settings().unwrap().ssh_key.unwrap(), "~/.ssh/k");
        assert!(NasForm::from_settings(&settings, false).use_key);
        assert!(!NasForm::from_settings(&NasSettings::default(), false).use_key);
        form.port = "70000".into();
        assert_eq!(form.to_settings(), Err(NasFormError::BadPort));
        form.port = "0".into();
        assert_eq!(form.to_settings(), Err(NasFormError::BadPort));
        form.port = String::new();
        form.host = " ".into();
        assert_eq!(form.to_settings(), Err(NasFormError::NoHost));
        form.enabled = false;
        assert!(form.to_settings().is_ok(), "no host needed while off");
    }

    #[test]
    fn protocols_round_trip_and_others_are_kept() {
        for backend in ["sftp", "rsync", "folder"] {
            assert_eq!(protocol(protocol_code(backend), backend), backend);
        }
        assert_eq!(protocol(0, "folder"), "sftp");
    }

    #[test]
    fn summary_counts_and_lists() {
        let id = |e: &str| GameId::parse(&format!("native:{e}")).unwrap();
        let state = |e: &str, s: SyncState| GameSync {
            state: s,
            detail: format!("{e} detail"),
            ..GameSync::pending(id(e))
        };
        let states = [
            state("a", SyncState::Synced),
            state("b", SyncState::Pending),
            state("z", SyncState::Conflict),
            state("c", SyncState::Conflict),
            state("d", SyncState::Failed),
            state("gone", SyncState::Failed),
        ];
        let s = summary(&states, |g| {
            (g.as_str() != "native:gone").then(|| g.as_str().to_uppercase())
        });
        assert_eq!((s.synced, s.pending), (1, 1));
        let titles: Vec<&str> = s.conflicts.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(titles, ["NATIVE:C", "NATIVE:Z"]);
        assert_eq!(s.failed.len(), 1);
        assert_eq!(s.failed[0].detail, "d detail");
    }

    #[test]
    fn item_codes() {
        let mut item = LibraryItem {
            kind: ItemKind::Bios,
            key: "snes".into(),
            name: "Snes9x".into(),
            local: Some("/b".into()),
            target: None,
            remote: "/n/b".into(),
            on_nas: false,
            changes: Comparison::default(),
            no_emulator: false,
        };
        assert_eq!((kind_code(item.kind), place_code(&item)), (3, (1, 0)));
        item.on_nas = true;
        assert_eq!(place_code(&item), (0, 0));
        item.changes.nas_newer = 2;
        item.changes.nas_only = 5;
        assert_eq!(place_code(&item), (3, 2));
        item.local = None;
        assert_eq!(place_code(&item), (2, 0));
        assert_eq!(problem_code(RemoteProblem::NotConfigured), 8);
    }
}
