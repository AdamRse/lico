//! Desktop shell: creates the window, fills the sections from the services, handles the
//! settings form and remote commands (`lico` started again → show the window).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use input::{InputEvent, RemoteCommand};
use lico_core::model::DetectedRunner;
use lico_core::services::{GameRepository, LibraryScanner, Registry};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::generated::DesktopWindow;
use crate::library::{FilePicker, Library};
use crate::settings::{BUTTONS, ComboForm, FormError, SettingsStore};

/// Services the desktop window needs.
pub struct DesktopServices {
    pub games: Arc<dyn GameRepository>,
    /// Scanners of the enabled stores ("Refresh" button).
    pub scanners: Arc<Registry<dyn LibraryScanner>>,
    pub settings: Rc<dyn SettingsStore>,
    pub picker: Arc<dyn FilePicker>,
    /// Wine/Proton builds found on the PC (store-less game editor).
    pub runners: Vec<DetectedRunner>,
}

/// Desktop start options.
pub struct DesktopOptions {
    pub language: String,
    pub version: String,
}

/// Errors that stop the desktop UI.
#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    #[error("cannot create the desktop window: {0}")]
    Platform(#[from] slint::PlatformError),
}

/// Runs the desktop window until it is closed.
pub fn run(
    services: DesktopServices,
    options: DesktopOptions,
    events: Receiver<InputEvent>,
) -> Result<(), DesktopError> {
    let ui = DesktopWindow::new()?;
    if let Err(err) = ui_kit::select_language(&options.language) {
        tracing::warn!(%err, "UI stays in English");
    }
    ui.set_version(options.version.as_str().into());
    let services = Rc::new(services);
    let library = Library::new(
        Arc::clone(&services.games),
        Arc::clone(&services.scanners),
        Arc::clone(&services.picker),
        &services.runners,
    );
    Library::connect(&Rc::new(RefCell::new(library)), &ui);
    load_settings(&ui, services.settings.as_ref());

    let weak = ui.as_weak();
    let s = Rc::clone(&services);
    ui.on_save_settings(move || {
        if let Some(ui) = weak.upgrade() {
            save_settings(&ui, s.settings.as_ref());
        }
    });
    forward_remote(&ui, events);
    ui.run()?;
    Ok(())
}

fn load_settings(ui: &DesktopWindow, store: &dyn SettingsStore) {
    let settings = store.emergency_exit();
    let names: Vec<SharedString> = BUTTONS.iter().map(|(_, label)| (*label).into()).collect();
    ui.set_button_names(ModelRc::from(Rc::new(VecModel::from(names))));
    let form = ComboForm::from_settings(&settings);
    ui.set_combo_enabled(form.enabled);
    ui.set_button_1(index(form.indexes[0]));
    ui.set_button_2(index(form.indexes[1]));
    ui.set_button_3(index(form.indexes[2]));
    ui.set_hold_seconds(i32::try_from(form.hold_seconds).unwrap_or(3));
    ui.set_keyboard_shortcut(settings.keyboard.as_str().into());
}

fn save_settings(ui: &DesktopWindow, store: &dyn SettingsStore) {
    let slot = |i: i32| usize::try_from(i).unwrap_or(0);
    let form = ComboForm {
        enabled: ui.get_combo_enabled(),
        indexes: [
            slot(ui.get_button_1()),
            slot(ui.get_button_2()),
            slot(ui.get_button_3()),
        ],
        hold_seconds: u64::try_from(ui.get_hold_seconds()).unwrap_or(3),
    };
    let status = match form.to_settings() {
        Err(FormError::TooFewButtons) => 2,
        Ok((buttons, hold_ms)) => match store.set_emergency_exit(&buttons, hold_ms) {
            Ok(()) => {
                tracing::info!(?buttons, hold_ms, "emergency exit saved");
                1
            }
            Err(err) => {
                ui.set_settings_status_detail(err.as_str().into());
                3
            }
        },
    };
    ui.set_settings_status(status);
}

/// Shows the window when another `lico` asks for it; other commands mean nothing here.
fn forward_remote(ui: &DesktopWindow, events: Receiver<InputEvent>) {
    let weak = ui.as_weak();
    let spawned = std::thread::Builder::new()
        .name("lico-ui-forward".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                if event != InputEvent::Remote(RemoteCommand::Show) {
                    continue;
                }
                let shown = weak.upgrade_in_event_loop(|ui| {
                    if let Err(err) = ui.show() {
                        tracing::warn!(%err, "cannot show the desktop window");
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        });
    if let Err(err) = spawned {
        tracing::error!(%err, "cannot start the UI event forwarder");
    }
}

fn index(i: usize) -> i32 {
    i32::try_from(i).unwrap_or(0)
}
