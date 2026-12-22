//! Saves section: searchable game list, then for one game its save locations (add / remove the
//! user's own, back to automatic) and its versions (make one, restore, delete) through core's
//! `SaveManager`. List rules live in `rules`.

mod rules;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use lico_core::model::{Game, SaveOrigin, SaveVersion, SnapshotKind, VersionReason};
use lico_core::services::{GameRepository, SaveManager};
use slint::{ComponentHandle, SharedString};

use crate::bind::{action, count, indexed, model, with_arg};
use crate::generated::{DesktopWindow, SaveGameRow, SaveLocationRow, SavePage, SaveVersionRow};
use crate::picker::{FilePicker, pick_path};
use rules::{grouped, matching, start_dir, with_added};

/// Most games listed at once (the search narrows the rest).
const MAX_ROWS: usize = 200;

/// Section state kept on the UI thread.
pub struct SaveSection {
    games: Arc<dyn GameRepository>,
    saves: Arc<dyn SaveManager>,
    picker: Arc<dyn FilePicker>,
    /// Whole library, by title.
    all: Vec<Game>,
    /// Indexes in `all` of the listed rows.
    rows: Vec<usize>,
    /// Game whose detail is shown.
    current: Option<Game>,
    /// Paths shown in the detail (to start the user's list from).
    shown: Vec<PathBuf>,
    manual: Vec<PathBuf>,
    versions: Vec<SaveVersion>,
}

impl SaveSection {
    pub fn new(
        games: Arc<dyn GameRepository>,
        saves: Arc<dyn SaveManager>,
        picker: Arc<dyn FilePicker>,
    ) -> Self {
        Self {
            games,
            saves,
            picker,
            all: Vec::new(),
            rows: Vec::new(),
            current: None,
            shown: Vec::new(),
            manual: Vec::new(),
            versions: Vec::new(),
        }
    }

    /// Connects the section's callbacks; the list is read again each time the section is shown.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        let page = ui.global::<SavePage>();
        page.on_shown(action(this, ui, Self::reload));
        page.on_search_edited(action(this, ui, Self::filter));
        page.on_close_game(action(this, ui, Self::close_game));
        page.on_automatic(action(this, ui, Self::automatic));
        page.on_snapshot(action(this, ui, Self::snapshot));
        page.on_open_game(indexed(this, ui, Self::open_game));
        page.on_remove_location(indexed(this, ui, Self::remove_location));
        page.on_restore(indexed(this, ui, Self::restore));
        page.on_delete_version(indexed(this, ui, Self::delete_version));
        page.on_add_location(with_arg(this, ui, |s, ui, folder| s.pick(ui, folder)));
        page.on_picked(with_arg(this, ui, |s, ui, path: SharedString| {
            s.add_location(ui, PathBuf::from(path.as_str()));
        }));
    }

    /// Reads the library again and shows the list (and the open game, if any).
    fn reload(&mut self, ui: &DesktopWindow) {
        self.all = self.games.games().unwrap_or_else(|err| {
            tracing::error!(%err, "cannot read the library");
            Vec::new()
        });
        self.all.sort_by_key(|g| g.title.to_lowercase());
        self.filter(ui);
        if self.current.is_some() {
            self.show_detail(ui);
        }
    }

    fn filter(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<SavePage>();
        let (rows, truncated) = matching(&self.all, &page.get_search(), MAX_ROWS);
        self.rows = rows;
        let items: Vec<SaveGameRow> = self
            .rows
            .iter()
            .map(|i| SaveGameRow {
                title: self.all[*i].title.as_str().into(),
                source: self.all[*i].source.as_str().into(),
            })
            .collect();
        page.set_games(model(items));
        page.set_truncated(truncated);
    }

    fn open_game(&mut self, ui: &DesktopWindow, row: usize) {
        let Some(game) = self.rows.get(row).and_then(|i| self.all.get(*i)) else {
            return;
        };
        self.current = Some(game.clone());
        let page = ui.global::<SavePage>();
        page.set_status(0);
        page.set_title(game.title.as_str().into());
        page.set_source(game.source.as_str().into());
        self.show_detail(ui);
        page.set_open(true);
    }

    fn close_game(&mut self, ui: &DesktopWindow) {
        self.current = None;
        ui.global::<SavePage>().set_open(false);
    }

    /// Reads the locations and versions of the open game and shows them.
    fn show_detail(&mut self, ui: &DesktopWindow) {
        let Some(game) = &self.current else { return };
        let page = ui.global::<SavePage>();
        let locations = self.saves.locations(game);
        self.manual = self.saves.manual_paths(&game.id).unwrap_or_else(|err| {
            tracing::warn!(%err, "cannot read the save paths set by the user");
            Vec::new()
        });
        self.shown = locations.iter().map(|l| l.path.clone()).collect();
        let rows: Vec<SaveLocationRow> = if self.manual.is_empty() {
            grouped(&locations)
        } else {
            // The user's own list: one line each, so each can be removed.
            locations.iter().map(|l| (l.clone(), 0)).collect()
        }
        .into_iter()
        .map(|(l, files)| SaveLocationRow {
            path: l.path.to_string_lossy().as_ref().into(),
            origin: match l.origin {
                SaveOrigin::Manual => 0,
                SaveOrigin::EmulatorProfile => 1,
                SaveOrigin::Manifest => 2,
            },
            files: count(files),
        })
        .collect();
        page.set_locations(model(rows));
        page.set_manual(!self.manual.is_empty());
        self.versions = self.saves.versions(&game.id).unwrap_or_else(|err| {
            tracing::warn!(%err, "cannot read the save versions");
            Vec::new()
        });
        let now = SystemTime::now();
        let rows: Vec<SaveVersionRow> = self
            .versions
            .iter()
            .map(|v| SaveVersionRow {
                age: minutes_since(v.created_at, now),
                reason: reason_code(v.reason),
                size_kb: count(v.size.div_ceil(1024)),
            })
            .collect();
        page.set_versions(model(rows));
        page.set_restoring(-1);
        page.set_deleting(-1);
    }

    /// Opens the file dialog in a thread; the answer comes back through `SavePage.picked`.
    fn pick(&self, ui: &DesktopWindow, folder: bool) {
        let page = ui.global::<SavePage>();
        let title = if folder {
            page.get_pick_folder()
        } else {
            page.get_pick_file()
        };
        let start = self
            .shown
            .first()
            .map(|p| start_dir(p))
            .filter(|p| !p.as_os_str().is_empty());
        pick_path(ui, &self.picker, &title, folder, start, |ui, answer| {
            let page = ui.global::<SavePage>();
            match answer {
                Ok(path) => page.invoke_picked(path.to_string_lossy().as_ref().into()),
                Err(err) => {
                    page.set_status_detail(err.into());
                    page.set_status(8);
                }
            }
        });
    }

    fn add_location(&mut self, ui: &DesktopWindow, path: PathBuf) {
        let paths = with_added(&self.manual, &self.shown, path);
        self.store_paths(ui, &paths);
    }

    fn remove_location(&mut self, ui: &DesktopWindow, index: usize) {
        let Some(path) = self.shown.get(index).cloned() else {
            return;
        };
        let paths: Vec<PathBuf> = self
            .manual
            .iter()
            .filter(|p| **p != path)
            .cloned()
            .collect();
        self.store_paths(ui, &paths);
    }

    fn automatic(&mut self, ui: &DesktopWindow) {
        self.store_paths(ui, &[]);
    }

    fn store_paths(&mut self, ui: &DesktopWindow, paths: &[PathBuf]) {
        let Some(game) = &self.current else { return };
        let page = ui.global::<SavePage>();
        match self.saves.set_manual_paths(&game.id, paths) {
            Ok(()) => {
                tracing::info!(game = %game.id, count = paths.len(), "save paths set");
                page.set_status(0);
            }
            Err(err) => fail(&page, &err.to_string()),
        }
        self.show_detail(ui);
    }

    fn snapshot(&mut self, ui: &DesktopWindow) {
        let Some(game) = &self.current else { return };
        let page = ui.global::<SavePage>();
        match self.saves.snapshot_now(game) {
            Ok(SnapshotKind::Created) => page.set_status(1),
            Ok(SnapshotKind::Unchanged) => page.set_status(2),
            Ok(SnapshotKind::NoSaves) => page.set_status(3),
            Ok(SnapshotKind::TooBig(bytes)) => {
                page.set_status_detail(bytes.div_ceil(1024 * 1024).to_string().into());
                page.set_status(4);
            }
            Err(err) => fail(&page, &err.to_string()),
        }
        self.show_detail(ui);
    }

    fn restore(&mut self, ui: &DesktopWindow, index: usize) {
        let (Some(game), Some(version)) = (&self.current, self.versions.get(index)) else {
            return;
        };
        let page = ui.global::<SavePage>();
        match self.saves.restore(game, version) {
            Ok(()) => {
                tracing::info!(game = %game.id, version = version.id, "save version restored");
                page.set_status(5);
            }
            Err(err) => fail(&page, &err.to_string()),
        }
        self.show_detail(ui);
    }

    fn delete_version(&mut self, ui: &DesktopWindow, index: usize) {
        let Some(version) = self.versions.get(index) else {
            return;
        };
        let page = ui.global::<SavePage>();
        match self.saves.delete_version(version) {
            Ok(()) => page.set_status(6),
            Err(err) => fail(&page, &err.to_string()),
        }
        self.show_detail(ui);
    }
}

fn fail(page: &SavePage<'_>, detail: &str) {
    tracing::warn!(detail, "saves action failed");
    page.set_status_detail(SharedString::from(detail));
    page.set_status(7);
}

fn minutes_since(time: SystemTime, now: SystemTime) -> i32 {
    let elapsed = now.duration_since(time).unwrap_or(Duration::ZERO);
    count(elapsed.as_secs() / 60)
}

/// Code understood by `VersionTexts.reason`.
fn reason_code(reason: VersionReason) -> i32 {
    match reason {
        VersionReason::BeforeGame => 0,
        VersionReason::AfterGame => 1,
        VersionReason::BeforeRestore => 2,
        VersionReason::Manual => 3,
    }
}
