//! Mocks of the installer of downloaded games (`FakeInstall`) and of their backup on the NAS
//! (`FakeBackup`): fixed packages, requests recorded, state set by the test.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::lock;
use crate::services::{
    Addon, BackupRequest, BackupState, DownloadKind, Found, GameBackup, GameInstall,
    InstallProblem, InstallRequest, InstallState, InstallWork, Package, Verdict,
};

/// Finds `Quest` (one add-on) in the folder `/downloads`: any other file of the folder than
/// `setup_quest.exe` leads to it. Elsewhere, an `.exe` is a game named like it, or its installer.
#[derive(Default)]
pub struct FakeInstall {
    pub requests: Mutex<Vec<InstallRequest>>,
    pub state: Mutex<InstallState>,
    pub cancelled: Mutex<bool>,
}

impl GameInstall for FakeInstall {
    fn find(&self, chosen: &Path) -> Result<Found, InstallProblem> {
        let folder = Path::new("/downloads");
        if !chosen.starts_with(folder) {
            let name = chosen.file_name().unwrap_or_default().to_string_lossy();
            let Some(title) = name.strip_suffix(".exe") else {
                return Err(InstallProblem::UnknownFile(name.into_owned()));
            };
            let package = |kind, dir: PathBuf| Package {
                kind,
                title: title.into(),
                version: "?".into(),
                installer: chosen.to_owned(),
                addons: Vec::new(),
                dir,
                files: Vec::new(),
            };
            return Ok(Found {
                packages: vec![
                    package(DownloadKind::Setup, Path::new("/games").join(title)),
                    package(DownloadKind::Program, chosen.with_file_name("")),
                ],
                selected: 1,
                redirected: false,
            });
        }
        let (game, addon) = (
            folder.join("setup_quest.exe"),
            folder.join("setup_quest_one.exe"),
        );
        Ok(Found {
            redirected: chosen != folder && chosen != game,
            selected: 0,
            packages: vec![Package {
                kind: DownloadKind::Installers,
                title: "Quest".into(),
                version: "1.0".into(),
                installer: game.clone(),
                addons: vec![Addon {
                    title: "Quest: One".into(),
                    installer: addon.clone(),
                }],
                dir: PathBuf::from("/games/Quest"),
                files: vec![game, addon],
            }],
        })
    }

    fn start(&self, request: InstallRequest) {
        *lock(&self.state) = InstallState::Running {
            title: request.title.clone(),
            step: 1,
            steps: 1 + request.addons.len(),
            percent: 0,
            work: InstallWork::Installing,
        };
        lock(&self.requests).push(request);
    }

    fn cancel(&self) {
        *lock(&self.cancelled) = true;
    }

    fn state(&self) -> InstallState {
        lock(&self.state).clone()
    }

    fn listen(&self, _: Box<dyn Fn() + Send + Sync>) {}
}

/// Records what is asked.
#[derive(Default)]
pub struct FakeBackup {
    pub requests: Mutex<Vec<BackupRequest>>,
    pub state: Mutex<BackupState>,
    pub answers: Mutex<Vec<bool>>,
    pub verdicts: Mutex<Vec<(PathBuf, Verdict)>>,
    pub cancelled: Mutex<bool>,
}

impl GameBackup for FakeBackup {
    fn start(&self, request: BackupRequest) {
        *lock(&self.state) = BackupState::Looking {
            title: request.title.clone(),
        };
        lock(&self.requests).push(request);
    }

    fn answer(&self, replace: bool) {
        lock(&self.answers).push(replace);
    }

    fn judge(&self, file: &Path, verdict: Verdict) {
        lock(&self.verdicts).push((file.to_owned(), verdict));
    }

    fn cancel(&self) {
        *lock(&self.cancelled) = true;
    }

    fn state(&self) -> BackupState {
        lock(&self.state).clone()
    }

    fn listen(&self, _: Box<dyn Fn() + Send + Sync>) {}
}
