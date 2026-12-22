//! NAS section glue: connection form (through `SettingsStore`, rules in `nas_form`), connection
//! test, save states (counts, conflicts with their two answers, errors), send now / fetch back,
//! and copies of library items (preview by dry run, confirmation, progress). Requests go to the
//! NAS thread (`NasControl`); its events are queued and processed on the UI thread (`pump`).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use lico_core::model::{Direction, GameId, LibraryItem};
use lico_core::services::{
    GameRepository, LibraryScanner, NasControl, NasEvent, NasJob, Registry, RemoteError,
    SyncRepository, refresh_library,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::generated::{DesktopWindow, NasGameRow, NasItemRow, NasPage};
use crate::library::{FilePicker, Library};
use crate::nas_form::{self, NasForm, NasFormError, Summary};
use crate::settings::SettingsStore;

/// Services of the NAS section.
pub struct NasServices {
    pub settings: Rc<dyn SettingsStore>,
    pub nas: Option<Arc<dyn NasControl>>,
    pub states: Arc<dyn SyncRepository>,
    pub games: Arc<dyn GameRepository>,
    pub picker: Arc<dyn FilePicker>,
    /// Library rescan after a game or profiles were fetched.
    pub scanners: Arc<Registry<dyn LibraryScanner>>,
}

type Queue = Arc<Mutex<VecDeque<NasEvent>>>;

/// Section state kept on the UI thread.
pub struct NasSection {
    services: NasServices,
    library: Rc<RefCell<Library>>,
    queue: Queue,
    /// Games of the conflicts list, in display order.
    conflicts: Vec<GameId>,
    items: Vec<LibraryItem>,
    /// Item being copied and the direction.
    copy: Option<(LibraryItem, Direction)>,
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn text(s: &str) -> SharedString {
    s.into()
}

impl NasSection {
    pub fn new(services: NasServices, library: Rc<RefCell<Library>>) -> Self {
        Self {
            services,
            library,
            queue: Arc::default(),
            conflicts: Vec::new(),
            items: Vec::new(),
            copy: None,
        }
    }

    /// Connects the callbacks and listens to the NAS thread.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        let page = ui.global::<NasPage>();
        let weak = ui.as_weak();
        let on = |f: fn(&mut NasSection, &DesktopWindow)| {
            let (state, weak) = (Rc::clone(this), weak.clone());
            move || {
                if let Some(ui) = weak.upgrade() {
                    f(&mut state.borrow_mut(), &ui);
                }
            }
        };
        page.on_shown(on(NasSection::shown));
        page.on_save(on(|s, ui| {
            s.save(ui);
        }));
        page.on_test(on(NasSection::test));
        page.on_browse_key(on(NasSection::browse_key));
        page.on_sync_now(on(|s, ui| s.request(ui, NasJob::SyncWaiting, 1)));
        page.on_fetch_all(on(|s, ui| s.request(ui, NasJob::FetchAll, 3)));
        page.on_refresh_items(on(NasSection::refresh_items));
        page.on_confirm_copy(on(NasSection::confirm_copy));
        page.on_cancel_copy(on(|_, ui| {
            let page = ui.global::<NasPage>();
            page.set_copy_stage(0);
            page.set_copy_item(-1);
        }));
        page.on_pump(on(NasSection::pump));
        let on_index = |f: fn(&mut NasSection, &DesktopWindow, usize)| {
            let (state, weak) = (Rc::clone(this), weak.clone());
            move |i: i32| {
                if let (Some(ui), Ok(i)) = (weak.upgrade(), usize::try_from(i)) {
                    f(&mut state.borrow_mut(), &ui, i);
                }
            }
        };
        page.on_keep_local(on_index(|s, ui, i| s.answer(ui, i, false)));
        page.on_take_remote(on_index(|s, ui, i| s.answer(ui, i, true)));
        let (state, w) = (Rc::clone(this), weak.clone());
        page.on_copy(move |i, direction| {
            if let (Some(ui), Ok(i)) = (w.upgrade(), usize::try_from(i)) {
                let direction = if direction == 0 {
                    Direction::Send
                } else {
                    Direction::Fetch
                };
                state.borrow_mut().preview(&ui, i, direction);
            }
        });

        let me = this.borrow();
        page.set_available(me.services.nas.is_some());
        if let Some(nas) = &me.services.nas {
            let queue = Arc::clone(&me.queue);
            nas.listen(Box::new(move |event| {
                queue
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push_back(event);
                let _ = weak.upgrade_in_event_loop(|ui| ui.global::<NasPage>().invoke_pump());
            }));
        }
    }

    /// Fills the section from the settings and the stored states.
    fn shown(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<NasPage>();
        let form = NasForm::from_settings(&self.services.settings.nas());
        page.set_enabled(form.enabled);
        page.set_host(text(&form.host));
        page.set_port(text(&form.port));
        page.set_user(text(&form.user));
        page.set_ssh_key(text(&form.ssh_key));
        page.set_saves_path(text(&form.saves_path));
        page.set_library_path(text(&form.library_path));
        page.set_games_dir(text(&form.games_dir));
        page.set_form_status(0);
        page.set_has_library(!form.library_path.trim().is_empty());
        self.show_states(ui);
        if form.enabled && page.get_has_library() && page.get_items_status() == 0 {
            self.refresh_items(ui);
        }
    }

    fn read_form(ui: &DesktopWindow) -> NasForm {
        let page = ui.global::<NasPage>();
        NasForm {
            enabled: page.get_enabled(),
            host: page.get_host().into(),
            port: page.get_port().into(),
            user: page.get_user().into(),
            ssh_key: page.get_ssh_key().into(),
            saves_path: page.get_saves_path().into(),
            library_path: page.get_library_path().into(),
            games_dir: page.get_games_dir().into(),
        }
    }

    /// Saves the form; `true` when saved.
    fn save(&mut self, ui: &DesktopWindow) -> bool {
        let page = ui.global::<NasPage>();
        let settings = match Self::read_form(ui).to_settings() {
            Ok(s) => s,
            Err(NasFormError::NoHost) => {
                page.set_form_status(2);
                return false;
            }
            Err(NasFormError::BadPort) => {
                page.set_form_status(3);
                return false;
            }
        };
        match self.services.settings.set_nas(&settings) {
            Ok(()) => {
                tracing::info!(enabled = settings.enabled, "NAS settings saved");
                page.set_form_status(1);
                let library = !settings.library_path.is_empty();
                page.set_has_library(library);
                page.set_items_status(0);
                self.items.clear();
                if settings.enabled && library {
                    self.refresh_items(ui);
                }
                true
            }
            Err(err) => {
                page.set_form_detail(text(&err));
                page.set_form_status(4);
                false
            }
        }
    }

    fn test(&mut self, ui: &DesktopWindow) {
        if self.save(ui) {
            ui.global::<NasPage>().set_test_status(1);
            self.send(NasJob::Check);
        }
    }

    fn send(&self, job: NasJob) {
        if let Some(nas) = &self.services.nas {
            nas.request(job);
        }
    }

    /// Sends a saves job and shows `status` (sending / fetching) meanwhile.
    fn request(&mut self, ui: &DesktopWindow, job: NasJob, status: i32) {
        ui.global::<NasPage>().set_saves_status(status);
        self.send(job);
    }

    fn browse_key(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<NasPage>();
        let title = page.get_pick_key();
        let current = page.get_ssh_key();
        let start = Path::new(current.trim())
            .parent()
            .filter(|p| p.is_absolute())
            .map(Path::to_path_buf)
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".ssh")));
        let picker = Arc::clone(&self.services.picker);
        let weak = ui.as_weak();
        let spawned = std::thread::Builder::new()
            .name("lico-file-dialog".into())
            .spawn(move || {
                let result = picker.pick(&title, false, start.as_deref());
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    let page = ui.global::<NasPage>();
                    match result {
                        Ok(Some(path)) => page.set_ssh_key(path.to_string_lossy().as_ref().into()),
                        Ok(None) => {}
                        Err(err) => {
                            page.set_form_detail(err.as_str().into());
                            page.set_form_status(5);
                        }
                    }
                });
            });
        if let Err(err) = spawned {
            tracing::error!(%err, "cannot open the file dialog");
        }
    }

    /// Counts, conflicts and errors from the stored states.
    fn show_states(&mut self, ui: &DesktopWindow) {
        let states = self.services.states.sync_states().unwrap_or_else(|err| {
            tracing::warn!(%err, "cannot read the NAS states");
            Vec::new()
        });
        let games = self.services.games.games().unwrap_or_default();
        let summary: Summary = nas_form::summary(&states, |id| {
            games.iter().find(|g| g.id == *id).map(|g| g.title.clone())
        });
        let page = ui.global::<NasPage>();
        page.set_synced(i32::try_from(summary.synced).unwrap_or(i32::MAX));
        page.set_pending(i32::try_from(summary.pending).unwrap_or(i32::MAX));
        let rows = |lines: &[nas_form::GameLine]| {
            model(
                lines
                    .iter()
                    .map(|l| NasGameRow {
                        title: text(&l.title),
                        detail: text(&l.detail),
                    })
                    .collect(),
            )
        };
        page.set_conflicts(rows(&summary.conflicts));
        page.set_failed(rows(&summary.failed));
        self.conflicts = summary.conflicts.into_iter().map(|l| l.game).collect();
    }

    fn answer(&mut self, ui: &DesktopWindow, row: usize, take_remote: bool) {
        let Some(game) = self.conflicts.get(row).cloned() else {
            return;
        };
        if take_remote {
            self.request(ui, NasJob::TakeRemote(game), 3);
        } else {
            self.send(NasJob::KeepLocal(game));
        }
    }

    fn refresh_items(&mut self, ui: &DesktopWindow) {
        ui.global::<NasPage>().set_items_status(1);
        self.send(NasJob::Items);
    }

    fn show_items(&self, ui: &DesktopWindow) {
        let rows: Vec<NasItemRow> = self
            .items
            .iter()
            .map(|i| NasItemRow {
                kind: nas_form::kind_code(i.kind),
                name: text(&i.name),
                place: nas_form::place_code(i),
                local: i
                    .local
                    .as_deref()
                    .map(|p| text(&p.to_string_lossy()))
                    .unwrap_or_default(),
            })
            .collect();
        let page = ui.global::<NasPage>();
        page.set_items(model(rows));
        page.set_items_status(2);
    }

    /// Asks what copying item `index` would do (dry run).
    fn preview(&mut self, ui: &DesktopWindow, index: usize, direction: Direction) {
        let Some(item) = self.items.get(index).cloned() else {
            return;
        };
        let page = ui.global::<NasPage>();
        page.set_copy_item(i32::try_from(index).unwrap_or(-1));
        page.set_copy_direction(i32::from(direction == Direction::Fetch));
        page.set_copy_stage(1);
        self.copy = Some((item.clone(), direction));
        self.send(NasJob::Transfer {
            item,
            direction,
            dry_run: true,
        });
    }

    fn confirm_copy(&mut self, ui: &DesktopWindow) {
        let Some((item, direction)) = self.copy.clone() else {
            return;
        };
        let page = ui.global::<NasPage>();
        page.set_copy_progress(0.0);
        page.set_copy_stage(3);
        self.send(NasJob::Transfer {
            item,
            direction,
            dry_run: false,
        });
    }

    /// Processes the queued events of the NAS thread.
    fn pump(&mut self, ui: &DesktopWindow) {
        loop {
            let next = self
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front();
            let Some(event) = next else {
                break;
            };
            self.on_event(ui, event);
        }
    }

    fn on_event(&mut self, ui: &DesktopWindow, event: NasEvent) {
        let page = ui.global::<NasPage>();
        let fail = |err: &RemoteError| (nas_form::problem_code(err.problem), text(&err.detail));
        match event {
            NasEvent::Busy(busy) => page.set_busy(busy),
            NasEvent::State(_) => self.show_states(ui),
            NasEvent::Checked(Ok(())) => page.set_test_status(2),
            NasEvent::Checked(Err(err)) => {
                let (code, detail) = fail(&err);
                page.set_test_problem(code);
                page.set_test_detail(detail);
                page.set_test_status(3);
            }
            NasEvent::Synced { sent, waiting } => {
                page.set_saves_count(i32::try_from(sent).unwrap_or(i32::MAX));
                page.set_saves_waiting(i32::try_from(waiting).unwrap_or(i32::MAX));
                page.set_saves_status(2);
                self.show_states(ui);
            }
            NasEvent::Fetched(Ok(added)) => {
                page.set_saves_count(i32::try_from(added).unwrap_or(i32::MAX));
                page.set_saves_status(4);
                self.show_states(ui);
            }
            NasEvent::Fetched(Err(err)) => {
                let (code, detail) = fail(&err);
                page.set_saves_problem(code);
                page.set_saves_detail(detail);
                page.set_saves_status(5);
            }
            NasEvent::Items(Ok(items)) => {
                self.items = items;
                self.show_items(ui);
            }
            NasEvent::Items(Err(err)) => {
                let (code, detail) = fail(&err);
                page.set_items_problem(code);
                page.set_items_detail(detail);
                page.set_items_status(3);
            }
            NasEvent::Progress(p) => page.set_copy_progress(f32::from(p.percent) / 100.0),
            NasEvent::Transferred {
                item,
                direction,
                dry_run,
                result,
            } => self.transferred(ui, &item, direction, dry_run, result),
        }
    }

    fn transferred(
        &mut self,
        ui: &DesktopWindow,
        item: &LibraryItem,
        direction: Direction,
        dry_run: bool,
        result: Result<lico_core::services::TransferReport, RemoteError>,
    ) {
        let page = ui.global::<NasPage>();
        // A late answer about another copy than the one shown is ignored.
        if self.copy.as_ref() != Some(&(item.clone(), direction)) {
            return;
        }
        match result {
            Ok(report) if dry_run => {
                if report.files == 0 {
                    page.set_copy_stage(6);
                } else {
                    page.set_copy_files(i32::try_from(report.files).unwrap_or(i32::MAX));
                    page.set_copy_kb(i32::try_from(report.bytes / 1024).unwrap_or(i32::MAX));
                    page.set_copy_stage(2);
                }
            }
            Ok(report) => {
                tracing::info!(
                    item = item.name,
                    ?direction,
                    files = report.files,
                    "NAS copy done"
                );
                page.set_copy_stage(4);
                if direction == Direction::Fetch {
                    // A fetched game or emulator profiles change the library.
                    let results =
                        refresh_library(&self.services.scanners, self.services.games.as_ref());
                    ui.set_library_refresh_failed(results.iter().any(|(_, r)| r.is_err()));
                    self.library.borrow_mut().reload(ui);
                }
                // Keep the confirmation line on this item after the list is read again.
                self.send(NasJob::Items);
            }
            Err(err) => {
                page.set_copy_problem(nas_form::problem_code(err.problem));
                page.set_copy_detail(text(&err.detail));
                page.set_copy_stage(5);
            }
        }
    }
}
