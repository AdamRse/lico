//! "Screens and sound" section (`ScreenSection`): binds `ScreensPage` to the console setup (rules
//! in `form`). Reading the screens and the test run on short threads: the window stays responsive.

mod form;

use std::rc::Rc;
use std::sync::Arc;

use lico_core::CoreResult;
use lico_core::model::setup::{ConsoleSetup, DetectedSetup, ScreenMode, SoundChoice};
use lico_core::services::SetupControl;
use slint::{ComponentHandle, SharedString};

use crate::bind::{Shared, action, count, indexed, model};
use crate::generated::{DesktopWindow, ScreenRow, ScreensPage};
use crate::settings::SettingsStore;
use form::{Row, SetupForm};

/// State of the section; `form` is `None` until the screens are read.
pub struct ScreenSection {
    settings: Rc<dyn SettingsStore>,
    control: Arc<dyn SetupControl>,
    form: Option<SetupForm>,
}

impl ScreenSection {
    pub fn new(settings: Rc<dyn SettingsStore>, control: Arc<dyn SetupControl>) -> Self {
        Self {
            settings,
            control,
            form: None,
        }
    }

    /// Connects the callbacks; the screens are read when the section is shown.
    pub fn connect(state: &Shared<Self>, ui: &DesktopWindow) {
        let page = ui.global::<ScreensPage>();
        let shared = Rc::clone(state);
        let weak = ui.as_weak();
        page.on_shown(move || {
            if let Some(ui) = weak.upgrade() {
                Self::detect(&shared, &ui);
            }
        });
        let (shared, weak) = (Rc::clone(state), ui.as_weak());
        page.on_toggle_screen(move |row, on| {
            if let (Some(ui), Ok(row)) = (weak.upgrade(), usize::try_from(row)) {
                shared.borrow_mut().edit(&ui, |form| form.toggle(row, on));
            }
        });
        page.on_main_changed(indexed(state, ui, |s, ui, i| {
            s.edit(ui, |form| form.set_main(i));
        }));
        page.on_mode_changed(indexed(state, ui, |s, ui, i| {
            s.edit(ui, |form| form.set_mode(i));
        }));
        page.on_sound_changed(indexed(state, ui, |s, ui, i| {
            s.edit(ui, |form| form.set_sound(i));
        }));
        page.on_save(action(state, ui, Self::save));
        page.on_test(action(state, ui, Self::test));
    }

    /// Reads the screens on a thread, then fills the form.
    fn detect(state: &Shared<Self>, ui: &DesktopWindow) {
        let page = ui.global::<ScreensPage>();
        // A running test has other screens on: read them when it is over.
        if page.get_status() == 3 {
            return;
        }
        page.set_status(0);
        if state.borrow().form.is_none() {
            page.set_state(0);
        }
        let control = Arc::clone(&state.borrow().control);
        // The section lives on the UI thread: the answer comes back through a channel.
        let (sender, answer) = std::sync::mpsc::channel();
        let state = Rc::clone(state);
        page.on_detected({
            let weak = ui.as_weak();
            move || {
                if let (Some(ui), Ok(found)) = (weak.upgrade(), answer.try_recv()) {
                    state.borrow_mut().fill(&ui, found);
                }
            }
        });
        let weak = ui.as_weak();
        run("lico-screens", move || {
            let _ = sender.send(control.detect());
            let _ = weak.upgrade_in_event_loop(|ui| ui.global::<ScreensPage>().invoke_detected());
        });
    }

    fn fill(&mut self, ui: &DesktopWindow, found: CoreResult<DetectedSetup>) {
        let page = ui.global::<ScreensPage>();
        let saved = self.settings.console_setup();
        page.set_enabled(saved.enabled);
        page.set_full_volume(saved.full_volume);
        match found {
            Ok(found) if !found.screens.is_empty() => {
                self.form = Some(SetupForm::new(saved, found));
                self.show(ui);
                page.set_state(1);
            }
            other => {
                let why = other.err().map(|e| detail(&e)).unwrap_or_default();
                tracing::warn!(why, "no screens for the settings");
                page.set_detail(why.into());
                page.set_state(2);
            }
        }
    }

    fn edit(&mut self, ui: &DesktopWindow, change: impl FnOnce(&mut SetupForm)) {
        if let Some(form) = &mut self.form {
            change(form);
            let page = ui.global::<ScreensPage>();
            if page.get_status() != 3 {
                page.set_status(0);
            }
            self.show(ui);
        }
    }

    fn show(&self, ui: &DesktopWindow) {
        let Some(form) = &self.form else { return };
        let page = ui.global::<ScreensPage>();
        page.set_screens(model(form.rows.iter().map(|r| row(form, r)).collect()));
        let name = |plug: &str, screen: bool| -> SharedString {
            let name = form.name(plug);
            if screen {
                name.into()
            } else {
                page.invoke_missing(name.into())
            }
        };
        let names = form
            .rows
            .iter()
            .map(|r| name(&r.connector, r.screen.is_some()))
            .collect();
        page.set_main_names(model(names));
        page.set_main_index(count(form.main_index()));
        let auto = form.auto_mode().map_or_else(|| "?".into(), mode_text);
        let mut modes = vec![page.invoke_auto_mode(auto.into())];
        modes.extend(form.modes().into_iter().map(|m| mode_text(m).into()));
        page.set_mode_names(model(modes));
        page.set_mode_index(count(form.mode_index()));
        let sounds = form
            .sounds
            .iter()
            .map(|(choice, label)| match choice {
                SoundChoice::Keep => page.invoke_keep_sound(),
                SoundChoice::Screen(plug) => page.invoke_screen_sound(form.name(plug).into()),
                SoundChoice::Output(_) => label.into(),
            })
            .collect();
        page.set_sound_names(model(sounds));
        page.set_sound_index(count(form.sound_index()));
    }

    /// The setup as shown.
    fn wanted(&self, ui: &DesktopWindow) -> Option<ConsoleSetup> {
        let page = ui.global::<ScreensPage>();
        Some(ConsoleSetup {
            enabled: page.get_enabled(),
            full_volume: page.get_full_volume(),
            ..self.form.as_ref()?.setup.clone()
        })
    }

    fn save(&mut self, ui: &DesktopWindow) {
        let Some(wanted) = self.wanted(ui) else {
            return;
        };
        let page = ui.global::<ScreensPage>();
        match self.settings.set_console_setup(&wanted) {
            Ok(()) => {
                tracing::info!(?wanted, "console setup saved");
                page.set_status(1);
            }
            Err(err) => {
                page.set_detail(err.into());
                page.set_status(2);
            }
        }
    }

    /// Shows the setup for a few seconds (saved or not, enabled or not).
    fn test(&mut self, ui: &DesktopWindow) {
        let Some(wanted) = self.wanted(ui) else {
            return;
        };
        ui.global::<ScreensPage>().set_status(3);
        let (control, weak) = (Arc::clone(&self.control), ui.as_weak());
        run("lico-setup-test", move || {
            let result = control.test(&wanted).map_err(|e| detail(&e));
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let page = ui.global::<ScreensPage>();
                match result {
                    Ok(()) => page.set_status(4),
                    Err(why) => {
                        page.set_detail(why.into());
                        page.set_status(5);
                    }
                }
            });
        });
    }
}

fn row(form: &SetupForm, row: &Row) -> ScreenRow {
    let screen = row.screen.as_ref();
    ScreenRow {
        name: form.name(&row.connector).into(),
        plug: row.connector.as_str().into(),
        desktop: match screen {
            None => 3,
            Some(_) if form.is_desktop_main(row) => 2,
            Some(s) => i32::from(s.enabled),
        },
        size: screen
            .and_then(|s| s.mode)
            .map(mode_text)
            .unwrap_or_default()
            .into(),
        on: form.is_on(row),
    }
}

/// `1920 × 1080, 60 Hz`.
fn mode_text(mode: ScreenMode) -> String {
    format!("{} × {}, {} Hz", mode.width, mode.height, mode.hz())
}

/// The error with its cause, on one line.
fn detail(err: &dyn std::error::Error) -> String {
    let cause = err.source().map(|s| format!(" ({s})")).unwrap_or_default();
    format!("{err}{cause}")
}

fn run(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(err) = std::thread::Builder::new().name(name.into()).spawn(work) {
        tracing::error!(%err, name, "cannot start a thread");
    }
}
