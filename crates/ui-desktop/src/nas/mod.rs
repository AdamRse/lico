//! NAS section: connection form (through `SettingsStore`, rules in `form`), connection test,
//! save states (counts, conflicts with their two answers, errors), send now / fetch back; copies
//! of library items are in `copies`. Requests go to the NAS thread (`NasControl`); its events are
//! queued and processed on the UI thread (`pump`).

mod copies;
mod form;
pub use form::problem_code;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use lico_core::model::{DetectedRunner, Direction, GameId, InstalledGame, LibraryItem};
use lico_core::services::{
    GameRepository, NasControl, NasEvent, NasJob, RemoteError, SyncRepository,
};
use slint::{ComponentHandle, SharedString};

use crate::bind::{action, count, indexed, model};
use crate::generated::{DesktopWindow, NasGameRow, NasPage};
use crate::library::Library;
use crate::picker::{FilePicker, pick_path, start_dir};
use crate::settings::SettingsStore;
use form::{NasForm, NasFormError, Summary};

/// Services of the NAS section.
pub struct NasServices {
    pub settings: Rc<dyn SettingsStore>,
    pub nas: Option<Arc<dyn NasControl>>,
    pub states: Arc<dyn SyncRepository>,
    pub games: Arc<dyn GameRepository>,
    pub picker: Arc<dyn FilePicker>,
    /// Runs the Windows games installed from the NAS.
    pub runner: Option<DetectedRunner>,
}

type Queue = Arc<Mutex<VecDeque<NasEvent>>>;

/// Section state kept on the UI thread.
pub struct NasSection {
    services: NasServices,
    /// Rescanned after a game or profiles were fetched.
    library: Rc<RefCell<Library>>,
    queue: Queue,
    /// Games of the conflicts list, in display order.
    conflicts: Vec<GameId>,
    items: Vec<LibraryItem>,
    /// Item being copied and the direction.
    copy: Option<(LibraryItem, Direction)>,
    /// Game just installed, until another copy.
    new_game: Option<InstalledGame>,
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
            new_game: None,
        }
    }

    /// Connects the callbacks and listens to the NAS thread.
    pub fn connect(this: &Rc<RefCell<Self>>, ui: &DesktopWindow) {
        let page = ui.global::<NasPage>();
        let weak = ui.as_weak();
        page.on_shown(action(this, ui, Self::shown));
        page.on_save(action(this, ui, |s, ui| {
            if s.save(ui) {
                s.start_using(ui);
            }
        }));
        page.on_test(action(this, ui, Self::test));
        page.on_forget_password(action(this, ui, Self::forget_password));
        page.on_browse_key(action(this, ui, Self::browse_key));
        page.on_sync_now(action(this, ui, |s, ui| {
            s.request(ui, NasJob::SyncWaiting, 1);
        }));
        page.on_fetch_all(action(this, ui, |s, ui| s.request(ui, NasJob::FetchAll, 3)));
        page.on_refresh_items(action(this, ui, Self::refresh_items));
        page.on_confirm_copy(action(this, ui, Self::confirm_copy));
        page.on_cancel_copy(action(this, ui, Self::cancel_copy));
        page.on_pump(action(this, ui, Self::pump));
        page.on_keep_local(indexed(this, ui, |s, ui, i| s.answer(ui, i, false)));
        page.on_take_remote(indexed(this, ui, |s, ui, i| s.answer(ui, i, true)));
        page.on_choose_program(indexed(this, ui, Self::choose_program));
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
        let settings = &self.services.settings;
        let form = NasForm::from_settings(&settings.nas(), settings.has_nas_password());
        page.set_protocol(form::protocol_code(&form.backend));
        page.set_login(i32::from(form.use_key));
        page.set_enabled(form.enabled);
        page.set_host(text(&form.host));
        page.set_port(text(&form.port));
        page.set_user(text(&form.user));
        page.set_ssh_key(text(&form.ssh_key));
        page.set_password(text(""));
        page.set_has_password(form.has_password);
        page.set_path(text(&form.path));
        page.set_games_dir(text(&form.games_dir));
        page.set_form_status(0);
        self.show_states(ui);
        page.set_ready(form.enabled);
        if form.enabled && page.get_items_status() == 0 {
            self.refresh_items(ui);
        }
    }

    fn read_form(&self, ui: &DesktopWindow) -> NasForm {
        let page = ui.global::<NasPage>();
        let store = &self.services.settings;
        NasForm {
            backend: form::protocol(page.get_protocol(), &store.nas().backend),
            use_key: page.get_login() == 1,
            has_password: store.has_nas_password() || !page.get_password().is_empty(),
            enabled: page.get_enabled(),
            host: page.get_host().into(),
            port: page.get_port().into(),
            user: page.get_user().into(),
            ssh_key: page.get_ssh_key().into(),
            path: page.get_path().into(),
            games_dir: page.get_games_dir().into(),
        }
    }

    /// Saves the form; `true` when saved.
    fn save(&mut self, ui: &DesktopWindow) -> bool {
        let page = ui.global::<NasPage>();
        let settings = match self.read_form(ui).to_settings() {
            Ok(s) => s,
            Err(NasFormError::NoHost) => {
                page.set_form_status(2);
                return false;
            }
            Err(NasFormError::BadPort) => {
                page.set_form_status(3);
                return false;
            }
            Err(NasFormError::NoPassword) => {
                page.set_form_status(6);
                return false;
            }
        };
        let store = &self.services.settings;
        let password = page.get_password();
        let saved = store.set_nas(&settings).and_then(|()| {
            if page.get_login() == 1 {
                return store.set_nas_password(None);
            }
            // Empty = the stored one is kept.
            if password.is_empty() {
                return Ok(());
            }
            store.set_nas_password(Some(&password))
        });
        match saved {
            Ok(()) => {
                page.set_password(text(""));
                page.set_has_password(store.has_nas_password());
                tracing::info!(enabled = settings.enabled, "NAS settings saved");
                page.set_form_status(1);
                page.set_ready(settings.enabled);
                page.set_items_status(0);
                self.items.clear();
                true
            }
            Err(err) => {
                page.set_form_detail(text(&err));
                page.set_form_status(4);
                false
            }
        }
    }

    /// After a change of settings: sends the saves waiting (all of them in a new folder) and
    /// reads what the NAS holds.
    fn start_using(&mut self, ui: &DesktopWindow) {
        if ui.global::<NasPage>().get_ready() {
            self.request(ui, NasJob::SyncWaiting, 1);
            self.refresh_items(ui);
        }
    }

    fn test(&mut self, ui: &DesktopWindow) {
        if self.save(ui) {
            ui.global::<NasPage>().set_test_status(1);
            self.send(NasJob::Check);
        }
    }

    fn forget_password(&mut self, ui: &DesktopWindow) {
        let page = ui.global::<NasPage>();
        let store = &self.services.settings;
        if let Err(err) = store.set_nas_password(None) {
            page.set_form_detail(text(&err));
            page.set_form_status(4);
        }
        page.set_password(text(""));
        page.set_has_password(store.has_nas_password());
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
        let start = start_dir(&current)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".ssh")));
        let picker = &self.services.picker;
        pick_path(ui, picker, &title, false, start, |ui, answer| {
            let page = ui.global::<NasPage>();
            match answer {
                Ok(path) => page.set_ssh_key(path.to_string_lossy().as_ref().into()),
                Err(err) => {
                    page.set_form_detail(err.as_str().into());
                    page.set_form_status(5);
                }
            }
        });
    }

    /// Counts, conflicts and errors from the stored states.
    fn show_states(&mut self, ui: &DesktopWindow) {
        let states = self.services.states.sync_states().unwrap_or_else(|err| {
            tracing::warn!(%err, "cannot read the NAS states");
            Vec::new()
        });
        let games = self.services.games.games().unwrap_or_default();
        let summary: Summary = form::summary(&states, |id| {
            games.iter().find(|g| g.id == *id).map(|g| g.title.clone())
        });
        let page = ui.global::<NasPage>();
        page.set_synced(count(summary.synced));
        page.set_pending(count(summary.pending));
        let rows = |lines: &[form::GameLine]| {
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
        let fail = |err: &RemoteError| (form::problem_code(err.problem), text(&err.detail));
        match event {
            NasEvent::Busy(busy) => page.set_busy(busy),
            NasEvent::State(_) => self.show_states(ui),
            NasEvent::Checked(Ok(())) => {
                page.set_test_status(2);
                self.start_using(ui);
            }
            NasEvent::Checked(Err(err)) => {
                let (code, detail) = fail(&err);
                page.set_test_problem(code);
                page.set_test_detail(detail);
                page.set_test_status(3);
            }
            NasEvent::Synced { sent, waiting } => {
                page.set_saves_count(count(sent));
                page.set_saves_waiting(count(waiting));
                page.set_saves_status(2);
                self.show_states(ui);
            }
            NasEvent::Fetched(Ok(added)) => {
                page.set_saves_count(count(added));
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
                installed,
            } => self.transferred(ui, &item, direction, dry_run, result, installed),
        }
    }
}
