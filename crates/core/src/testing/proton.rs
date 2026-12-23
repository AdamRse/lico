//! Mock of the Proton builds manager: a fixed view, calls recorded.

use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

use super::lock;
use crate::error::CoreResult;
use crate::model::{Game, GameId};
use crate::services::{BuildInfo, GoneBack, ProtonControl, ProtonStatus, ProtonView};

/// Shows `view` for every game and `status` in the settings.
#[derive(Debug, Default)]
pub struct FakeProton {
    pub status: ProtonStatus,
    pub view: Mutex<Option<ProtonView>>,
    calls: Mutex<Vec<String>>,
}

impl FakeProton {
    /// GE-Proton11-19 (2026-12-14) is the automatic build.
    pub fn recommending_11_19() -> Self {
        Self {
            status: ProtonStatus {
                recommended: Some(BuildInfo {
                    name: "GE-Proton11-19".into(),
                    released: Some(UNIX_EPOCH + Duration::from_secs(1_797_275_376)),
                    recommended: true,
                    withdrawn: false,
                }),
                download: None,
            },
            ..Self::default()
        }
    }

    /// Requests received so far (`choose <build>`, `back`, `wake`).
    pub fn calls(&self) -> Vec<String> {
        lock(&self.calls).clone()
    }
}

impl ProtonControl for FakeProton {
    fn status(&self) -> ProtonStatus {
        self.status.clone()
    }
    fn view(&self, _: &Game) -> Option<ProtonView> {
        lock(&self.view).clone()
    }
    fn choose(&self, _: &GameId, build: Option<&str>) -> CoreResult<()> {
        lock(&self.calls).push(format!("choose {}", build.unwrap_or("automatic")));
        if let Some(view) = lock(&self.view).as_mut() {
            view.pinned = build.map(str::to_owned);
        }
        Ok(())
    }
    fn go_back(&self, _: &GameId) -> CoreResult<GoneBack> {
        lock(&self.calls).push("back".into());
        Ok(GoneBack::Done)
    }
    fn wake(&self) {
        lock(&self.calls).push("wake".into());
    }
    fn listen(&self, _: Box<dyn Fn() + Send + Sync>) {}
}
