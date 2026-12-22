//! NAS section logic: connection form <-> `NasSettings` (validation: host when enabled, port
//! 1–65535 or empty), the save states summary (counts, conflicts, errors), and the codes the
//! Slint side uses for problems and item states. Pure (no Slint, no I/O).

use lico_core::model::{GameId, GameSync, ItemKind, LibraryItem, SyncState};
use lico_core::services::RemoteProblem;

/// `[nas]` settings the desktop edits (empty optional texts = unset).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NasSettings {
    pub enabled: bool,
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    pub ssh_key: Option<String>,
    pub saves_path: String,
    pub library_path: String,
    pub games_dir: String,
}

/// Form fields, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NasForm {
    pub enabled: bool,
    pub host: String,
    pub port: String,
    pub user: String,
    pub ssh_key: String,
    pub saves_path: String,
    pub library_path: String,
    pub games_dir: String,
}

/// Why the form cannot be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NasFormError {
    NoHost,
    BadPort,
}

fn optional(text: &str) -> Option<String> {
    Some(text.trim().to_owned()).filter(|t| !t.is_empty())
}

impl NasForm {
    pub fn from_settings(s: &NasSettings) -> Self {
        Self {
            enabled: s.enabled,
            host: s.host.clone(),
            port: s.port.map(|p| p.to_string()).unwrap_or_default(),
            user: s.user.clone().unwrap_or_default(),
            ssh_key: s.ssh_key.clone().unwrap_or_default(),
            saves_path: s.saves_path.clone(),
            library_path: s.library_path.clone(),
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
        Ok(NasSettings {
            enabled: self.enabled,
            host: host.to_owned(),
            port,
            user: optional(&self.user),
            ssh_key: optional(&self.ssh_key),
            saves_path: self.saves_path.trim().to_owned(),
            library_path: self.library_path.trim().to_owned(),
            games_dir: self.games_dir.trim().to_owned(),
        })
    }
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
/// 6 local file, 7 other (detail), 8 not set up.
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
    }
}

/// UI code of an item kind: 0 game, 1 ROMs, 2 emulator profiles, 3 BIOS.
pub fn kind_code(kind: ItemKind) -> i32 {
    match kind {
        ItemKind::Game => 0,
        ItemKind::Roms => 1,
        ItemKind::Profiles => 2,
        ItemKind::Bios => 3,
    }
}

/// UI code of where an item is: 0 both, 1 this PC only, 2 NAS only.
pub fn place_code(item: &LibraryItem) -> i32 {
    match (item.local.is_some(), item.on_nas) {
        (true, true) => 0,
        (true, false) => 1,
        (false, _) => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_round_trips_and_checks_host_and_port() {
        let settings = NasSettings {
            enabled: true,
            host: "din".into(),
            port: Some(6032),
            user: Some("adam".into()),
            ssh_key: None,
            saves_path: "lico/saves".into(),
            library_path: "/volume1/jeux".into(),
            games_dir: "~/Games".into(),
        };
        let mut form = NasForm::from_settings(&settings);
        assert_eq!(form.port, "6032");
        assert_eq!(form.to_settings(), Ok(settings.clone()));
        form.user = "  ".into();
        form.port = String::new();
        let s = form.to_settings().unwrap();
        assert_eq!((s.user, s.port), (None, None));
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
            remote: "/n/b".into(),
            on_nas: false,
        };
        assert_eq!((kind_code(item.kind), place_code(&item)), (3, 1));
        item.on_nas = true;
        assert_eq!(place_code(&item), 0);
        item.local = None;
        assert_eq!(place_code(&item), 2);
        assert_eq!(problem_code(RemoteProblem::NotConfigured), 8);
    }
}
