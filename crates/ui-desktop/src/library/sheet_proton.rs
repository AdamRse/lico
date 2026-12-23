//! "Proton version" block of the game sheet: choice of the build that runs a Heroic game and
//! "back to the previous version" (on a thread: files are copied). Follows downloads through
//! `ProtonControl`; hidden for games it does not manage. Must not know how builds are chosen.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use lico_core::model::date::Date;
use lico_core::model::{Game, GameId};
use lico_core::services::{
    BuildDownload, BuildInfo, GameRepository, GoneBack, ProtonControl, ProtonView,
};
use slint::{ComponentHandle, SharedString};

use crate::bind::{action, indexed, model};
use crate::generated::{DesktopWindow, GameProton, ProtonBuild, ProtonDownload};

/// Block state kept on the UI thread.
pub struct SheetProton {
    games: Arc<dyn GameRepository>,
    proton: Option<Arc<dyn ProtonControl>>,
    current: Option<GameId>,
    /// Builds of the choice (index 0 = automatic), and its lines: set again only when they
    /// change, so a download does not disturb an open list.
    builds: Vec<String>,
    lines: Vec<SharedString>,
}

impl SheetProton {
    /// Connects the block's callbacks; the sheet calls `open` for each game shown.
    pub fn connect(
        ui: &DesktopWindow,
        games: Arc<dyn GameRepository>,
        proton: Option<Arc<dyn ProtonControl>>,
    ) -> Rc<RefCell<Self>> {
        let this = Rc::new(RefCell::new(Self {
            games,
            proton: proton.clone(),
            current: None,
            builds: Vec::new(),
            lines: Vec::new(),
        }));
        let page = ui.global::<GameProton>();
        page.on_choose(indexed(&this, ui, Self::choose));
        page.on_go_back(action(&this, ui, Self::go_back));
        page.on_refresh(action(&this, ui, Self::refresh));
        let (state, weak) = (Rc::clone(&this), ui.as_weak());
        page.on_went_back(move |game, status, detail| {
            if let Some(ui) = weak.upgrade() {
                state.borrow_mut().went_back(&ui, &game, status, detail);
            }
        });
        if let Some(proton) = proton {
            let weak = ui.as_weak();
            proton.listen(Box::new(move || {
                // Fails only when the window is closing.
                let _ = weak.upgrade_in_event_loop(|ui| {
                    ui.global::<GameProton>().invoke_refresh();
                });
            }));
        }
        this
    }

    /// Shows the block for `game` (hidden if its Proton is not managed).
    pub fn open(&mut self, ui: &DesktopWindow, game: &Game) {
        let page = ui.global::<GameProton>();
        if self.current.as_ref() != Some(&game.id) {
            self.current = Some(game.id.clone());
            page.set_status(0);
        }
        let view = self.proton.as_ref().and_then(|p| p.view(game));
        page.set_shown(view.is_some());
        if let Some(view) = view {
            self.show(&page, &view);
        }
    }

    fn show(&mut self, page: &GameProton, view: &ProtonView) {
        let lines: Vec<SharedString> =
            std::iter::once(page.invoke_automatic_text(view.automatic.name.as_str().into()))
                .chain(
                    view.builds
                        .iter()
                        .map(|b| page.invoke_build_text(build(Some(b)))),
                )
                .collect();
        if lines != self.lines {
            page.set_options(model(lines.clone()));
            self.lines = lines;
        }
        self.builds = std::iter::once(String::new())
            .chain(view.builds.iter().map(|b| b.name.clone()))
            .collect();
        let index = view
            .pinned
            .as_ref()
            .and_then(|pin| self.builds.iter().position(|b| b == pin))
            .unwrap_or(0);
        page.set_index(i32::try_from(index).unwrap_or(0));
        let used = index
            .checked_sub(1)
            .and_then(|i| view.builds.get(i))
            .unwrap_or(&view.automatic);
        page.set_current(build(Some(used)));
        page.set_download(download(view.download.as_ref()));
        page.set_previous(view.previous.as_deref().unwrap_or_default().into());
    }

    fn refresh(&mut self, ui: &DesktopWindow) {
        if !ui.global::<GameProton>().get_shown() {
            return;
        }
        let Some(id) = &self.current else { return };
        match self.games.game(id) {
            Ok(Some(game)) => self.open(ui, &game),
            Ok(None) => {}
            Err(err) => tracing::warn!(%err, "cannot read the game"),
        }
    }

    fn choose(&mut self, ui: &DesktopWindow, index: usize) {
        let (Some(id), Some(proton)) = (&self.current, &self.proton) else {
            return;
        };
        let name = self.builds.get(index).filter(|_| index > 0);
        let result = proton.choose(id, name.map(String::as_str));
        let page = ui.global::<GameProton>();
        page.set_status(0);
        if let Err(err) = result {
            page.set_status_detail(err.to_string().as_str().into());
            page.set_status(3);
        }
        self.refresh(ui);
    }

    fn go_back(&mut self, ui: &DesktopWindow) {
        let (Some(id), Some(proton)) = (self.current.clone(), self.proton.clone()) else {
            return;
        };
        let page = ui.global::<GameProton>();
        page.set_status(0);
        page.set_busy(true);
        let weak = ui.as_weak();
        let spawned = std::thread::Builder::new()
            .name("lico-proton-back".into())
            .spawn(move || {
                let (status, detail) = match proton.go_back(&id) {
                    Ok(GoneBack::Done) => (1, String::new()),
                    Ok(GoneBack::Downloading) => (2, String::new()),
                    Err(err) => {
                        tracing::warn!(%err, game = %id, "cannot go back");
                        (3, err.to_string())
                    }
                };
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    let page = ui.global::<GameProton>();
                    page.invoke_went_back(id.as_str().into(), status, detail.as_str().into());
                });
            });
        if let Err(err) = spawned {
            page.set_busy(false);
            page.set_status_detail(err.to_string().as_str().into());
            page.set_status(3);
        }
    }

    fn went_back(&mut self, ui: &DesktopWindow, game: &str, status: i32, detail: SharedString) {
        let page = ui.global::<GameProton>();
        page.set_busy(false);
        // Another game may be shown by now.
        if self.current.as_ref().is_some_and(|id| id.as_str() == game) {
            page.set_status_detail(detail);
            page.set_status(status);
            self.refresh(ui);
        }
    }
}

/// A build for the UI (`None` = empty name).
pub fn build(info: Option<&BuildInfo>) -> ProtonBuild {
    let Some(info) = info else {
        return ProtonBuild::default();
    };
    let date = info.released.map(Date::of);
    let part = |f: fn(&Date) -> i64| {
        date.as_ref()
            .map_or(0, |d| i32::try_from(f(d)).unwrap_or(0))
    };
    ProtonBuild {
        name: info.name.as_str().into(),
        year: part(|d| d.year),
        month: part(|d| d.month),
        day: part(|d| d.day),
        recommended: info.recommended,
        withdrawn: info.withdrawn,
    }
}

/// A download for the UI (`None` = empty name).
pub fn download(download: Option<&BuildDownload>) -> ProtonDownload {
    download.map_or_else(ProtonDownload::default, |d| ProtonDownload {
        name: d.name.as_str().into(),
        percent: d.percent.into(),
    })
}
