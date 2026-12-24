//! Mock of the GOG installer: fixed packages, requests recorded, state set by the test.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::lock;
use crate::services::{GogAddon, GogInstall, GogPackage, GogProblem, GogRequest, GogState};

/// Finds `Quest` (one add-on) in the folder `/downloads`, nothing elsewhere.
#[derive(Default)]
pub struct FakeGog {
    pub requests: Mutex<Vec<GogRequest>>,
    pub state: Mutex<GogState>,
    pub cancelled: Mutex<bool>,
}

impl GogInstall for FakeGog {
    fn find(&self, folder: &Path) -> Result<Vec<GogPackage>, GogProblem> {
        if folder != Path::new("/downloads") {
            return Err(GogProblem::NoInstaller);
        }
        Ok(vec![GogPackage {
            title: "Quest".into(),
            installer: folder.join("setup_quest.exe"),
            addons: vec![GogAddon {
                title: "Quest: One".into(),
                installer: folder.join("setup_quest_one.exe"),
            }],
            dir: PathBuf::from("/games/Quest"),
        }])
    }

    fn start(&self, request: GogRequest) {
        *lock(&self.state) = GogState::Running {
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

    fn state(&self) -> GogState {
        lock(&self.state).clone()
    }

    fn listen(&self, _: Box<dyn Fn() + Send + Sync>) {}
}
