//! Saves section glue: searchable game list, then for one game its save locations (add /
//! remove the user's own, back to automatic) and its versions (make one, restore, delete)
//! through core's `SaveManager`. List rules (`matching`, `with_added`) are pure and tested.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use lico_core::model::{Game, SaveLocation, SaveOrigin, SaveVersion, SnapshotKind, VersionReason};
use lico_core::services::{GameRepository, SaveManager};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::generated::{DesktopWindow, SaveGameRow, SaveLocationRow, SavePage, SaveVersionRow};
use crate::library::FilePicker;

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
        let weak = ui.as_weak();
        let on = |f: fn(&mut SaveSection, &DesktopWindow)| {
            let (state, weak) = (Rc::clone(this), weak.clone());
            move || {
                if let Some(ui) = weak.upgrade() {
                    f(&mut state.borrow_mut(), &ui);
                }
            }
        };
        page.on_shown(on(SaveSection::reload));
        page.on_search_edited(on(SaveSection::filter));
        page.on_close_game(on(SaveSection::close_game));
        page.on_automatic(on(SaveSection::automatic));
        page.on_snapshot(on(SaveSection::snapshot));
        let on_index = |f: fn(&mut SaveSection, &DesktopWindow, usize)| {
            let (state, weak) = (Rc::clone(this), weak.clone());
            move |i: i32| {
                if let (Some(ui), Ok(i)) = (weak.upgrade(), usize::try_from(i)) {
                    f(&mut state.borrow_mut(), &ui, i);
                }
            }
        };
        page.on_open_game(on_index(SaveSection::open_game));
        page.on_remove_location(on_index(SaveSection::remove_location));
        page.on_restore(on_index(SaveSection::restore));
        page.on_delete_version(on_index(SaveSection::delete_version));
        let (state, w) = (Rc::clone(this), weak.clone());
        page.on_add_location(move |folder| {
            if let Some(ui) = w.upgrade() {
                state.borrow().pick(&ui, folder);
            }
        });
        let (state, w) = (Rc::clone(this), weak);
        page.on_picked(move |path| {
            if let Some(ui) = w.upgrade() {
                state
                    .borrow_mut()
                    .add_location(&ui, PathBuf::from(path.as_str()));
            }
        });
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
            files: i32::try_from(files).unwrap_or(i32::MAX),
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
                size_kb: i32::try_from(v.size.div_ceil(1024)).unwrap_or(i32::MAX),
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
        let picker = Arc::clone(&self.picker);
        let weak = ui.as_weak();
        let spawned = std::thread::Builder::new()
            .name("lico-file-dialog".into())
            .spawn(move || {
                let result = picker.pick(&title, folder, start.as_deref());
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    let page = ui.global::<SavePage>();
                    match result {
                        Ok(Some(path)) => {
                            page.invoke_picked(path.to_string_lossy().as_ref().into())
                        }
                        Ok(None) => {}
                        Err(err) => {
                            page.set_status_detail(err.into());
                            page.set_status(8);
                        }
                    }
                });
            });
        if let Err(err) = spawned {
            tracing::error!(%err, "cannot open the file dialog");
        }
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

/// Indexes of the games whose title contains `query` (any case), at most `limit`, and whether
/// more matched.
pub fn matching(games: &[Game], query: &str, limit: usize) -> (Vec<usize>, bool) {
    let query = query.trim().to_lowercase();
    let mut found = games
        .iter()
        .enumerate()
        .filter(|(_, g)| query.is_empty() || g.title.to_lowercase().contains(&query))
        .map(|(i, _)| i);
    let rows: Vec<usize> = found.by_ref().take(limit).collect();
    let more = found.next().is_some();
    (rows, more)
}

/// The user's list after adding `path`: the first correction starts from what was shown, so
/// right automatic locations are kept and only wrong ones need removing.
pub fn with_added(manual: &[PathBuf], shown: &[PathBuf], path: PathBuf) -> Vec<PathBuf> {
    let mut paths = if manual.is_empty() {
        shown.to_vec()
    } else {
        manual.to_vec()
    };
    if !paths.contains(&path) {
        paths.push(path);
    }
    paths
}

/// Files found by the same locator in the same folder, from `GROUP_FROM` on, shown as that
/// folder with a file count (a game may keep dozens of save files side by side).
const GROUP_FROM: usize = 3;

/// Display lines: `(location, files)`, `files` > 0 for a folder standing for its files.
pub fn grouped(locations: &[SaveLocation]) -> Vec<(SaveLocation, usize)> {
    let key = |l: &SaveLocation| (l.path.parent().map(Path::to_path_buf), l.origin);
    let mut lines: Vec<(SaveLocation, usize)> = Vec::new();
    for loc in locations {
        let siblings = locations.iter().filter(|o| key(o) == key(loc)).count();
        match loc.path.parent() {
            Some(parent) if siblings >= GROUP_FROM => {
                let folder = SaveLocation {
                    path: parent.to_path_buf(),
                    origin: loc.origin,
                };
                if !lines.iter().any(|(l, n)| *n > 0 && *l == folder) {
                    lines.push((folder, siblings));
                }
            }
            _ => lines.push((loc.clone(), 0)),
        }
    }
    lines
}

/// Folder the file dialog opens in: a location's parent (its own folder may be the one to fix).
fn start_dir(path: &Path) -> PathBuf {
    path.parent().map(Path::to_path_buf).unwrap_or_default()
}

fn minutes_since(time: SystemTime, now: SystemTime) -> i32 {
    let elapsed = now.duration_since(time).unwrap_or(Duration::ZERO);
    i32::try_from(elapsed.as_secs() / 60).unwrap_or(i32::MAX)
}

/// Code understood by `SaveTexts.reason`.
fn reason_code(reason: VersionReason) -> i32 {
    match reason {
        VersionReason::BeforeGame => 0,
        VersionReason::AfterGame => 1,
        VersionReason::BeforeRestore => 2,
        VersionReason::Manual => 3,
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::SourceId;

    fn games(titles: &[&str]) -> Vec<Game> {
        titles
            .iter()
            .enumerate()
            .map(|(i, t)| Game::new(SourceId::NATIVE, i.to_string(), *t))
            .collect()
    }

    #[test]
    fn search_ignores_case_and_is_capped() {
        let list = games(&["Hades", "hades II", "Celeste", "Shadow"]);
        assert_eq!(matching(&list, " HADES", 10), (vec![0, 1], false));
        assert_eq!(matching(&list, "", 2), (vec![0, 1], true));
        assert_eq!(matching(&list, "zzz", 5), (vec![], false));
    }

    #[test]
    fn many_files_of_one_folder_make_one_line() {
        let loc = |p: &str| SaveLocation {
            path: PathBuf::from(p),
            origin: SaveOrigin::Manifest,
        };
        let list = [loc("/s/1.sav"), loc("/c"), loc("/s/2.sav"), loc("/s/3.sav")];
        assert_eq!(grouped(&list), [(loc("/s"), 3), (loc("/c"), 0)]);
        assert_eq!(
            grouped(&list[..3]),
            [(loc("/s/1.sav"), 0), (loc("/c"), 0), (loc("/s/2.sav"), 0)]
        );
    }

    #[test]
    fn first_added_path_keeps_the_shown_ones() {
        let shown = vec![PathBuf::from("/a")];
        assert_eq!(
            with_added(&[], &shown, PathBuf::from("/b")),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        let manual = vec![PathBuf::from("/m")];
        assert_eq!(
            with_added(&manual, &shown, PathBuf::from("/m")),
            [PathBuf::from("/m")]
        );
    }
}
