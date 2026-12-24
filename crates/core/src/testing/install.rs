//! Mock of the GOG installer: fixed packages, requests recorded, state set by the test.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::lock;
use crate::services::{Addon, GameInstall, InstallProblem, InstallRequest, InstallState, Package};

/// Finds `Quest` (one add-on) in the folder `/downloads`, nothing elsewhere.
#[derive(Default)]
pub struct FakeInstall {
    pub requests: Mutex<Vec<InstallRequest>>,
    pub state: Mutex<InstallState>,
    pub cancelled: Mutex<bool>,
}

impl GameInstall for FakeInstall {
    fn find(&self, folder: &Path) -> Result<Vec<Package>, InstallProblem> {
        if folder != Path::new("/downloads") {
            return Err(InstallProblem::NoInstaller);
        }
        Ok(vec![Package {
            title: "Quest".into(),
            installer: folder.join("setup_quest.exe"),
            addons: vec![Addon {
                title: "Quest: One".into(),
                installer: folder.join("setup_quest_one.exe"),
            }],
            dir: PathBuf::from("/games/Quest"),
        }])
    }

    fn start(&self, request: InstallRequest) {
        *lock(&self.state) = InstallState::Running {
            title: request.title.clone(),
            step: 1,
            steps: 1 + request.addons.len(),
            percent: 0,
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
