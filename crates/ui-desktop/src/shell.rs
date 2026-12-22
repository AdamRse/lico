//! Desktop shell: creates the window, fills the sections from the services, handles the
//! settings form and remote commands (`lico` started again → show the window).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use input::{InputEvent, RemoteCommand};
use lico_core::model::{DetectedRunner, EmulatorProfile};
use lico_core::services::{
    ArtworkRepository, EmulatorProfiles, FilterRepository, GameRepository, LibraryScanner,
    NasControl, Registry, SaveManager, SyncRepository,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::emulators::{EmulatorServices, Emulators, InstallCheck};
use crate::game_sheet::Sheet;
use crate::generated::{DesktopWindow, ModeSwitch, SettingsPage};
use crate::labels_page::LabelSection;
use crate::library::{FilePicker, Library};
use crate::nas_page::{NasSection, NasServices};
use crate::saves_page::SaveSection;
use crate::settings::{ApiKeys, BUTTONS, ComboForm, FormError, SettingsStore};
use crate::sheet_art::{ArtPreview, SheetArt};

/// Services the desktop window needs.
pub struct DesktopServices {
    pub games: Arc<dyn GameRepository>,
    /// Smart filters (Labels section).
    pub filters: Arc<dyn FilterRepository>,
    /// Scanners of the enabled stores ("Refresh" button).
    pub scanners: Arc<Registry<dyn LibraryScanner>>,
    pub settings: Rc<dyn SettingsStore>,
    pub picker: Arc<dyn FilePicker>,
    /// Wine/Proton builds found on the PC (store-less game editor).
    pub runners: Vec<DetectedRunner>,
    /// Emulator profiles (Emulators section).
    pub profiles: Arc<dyn EmulatorProfiles>,
    /// Ready-made emulator profiles offered when adding one.
    pub templates: Vec<EmulatorProfile>,
    /// How an emulator is installed here (program or Flatpak).
    pub installed: InstallCheck,
    /// Artwork chosen by the user (game sheet).
    pub artwork: Arc<dyn ArtworkRepository>,
    /// Artwork lico would show for a game (game sheet previews).
    pub art_preview: ArtPreview,
    /// Save locations and versions (Saves section).
    pub saves: Arc<dyn SaveManager>,
    /// NAS thread (NAS section, saves sync); `None` in demo.
    pub nas: Option<Arc<dyn NasControl>>,
    /// NAS state of each game's saves.
    pub nas_states: Arc<dyn SyncRepository>,
}

/// Desktop start options.
pub struct DesktopOptions {
    pub language: String,
    pub version: String,
    /// A dedicated session is installed and usable: choosing it makes switching close the desktop.
    pub dedicated_available: bool,
}

/// Errors that stop the desktop UI.
#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    #[error("cannot create the desktop window: {0}")]
    Platform(#[from] slint::PlatformError),
}

/// Why the desktop window ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopExit {
    /// The user closed it.
    Closed,
    /// Console mode was asked (`lico --action console`, the app menu action): the caller switches.
    Console,
}

/// Runs the desktop window until it is closed or console mode is asked.
pub fn run(
    services: DesktopServices,
    options: DesktopOptions,
    events: Receiver<InputEvent>,
) -> Result<DesktopExit, DesktopError> {
    let ui = DesktopWindow::new()?;
    ui_kit::set_app_id()?;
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
    let library = Rc::new(RefCell::new(library));
    Library::connect(&library, &ui);
    let sheet = Sheet::new(
        Arc::clone(&services.games),
        Arc::clone(&services.profiles),
        Rc::clone(&library),
        SheetArt {
            artwork: Arc::clone(&services.artwork),
            preview: Arc::clone(&services.art_preview),
            picker: Arc::clone(&services.picker),
        },
    );
    Sheet::connect(&Rc::new(RefCell::new(sheet)), &ui);
    let labels = LabelSection::new(
        Arc::clone(&services.games),
        Arc::clone(&services.filters),
        Rc::clone(&library),
    );
    LabelSection::connect(&Rc::new(RefCell::new(labels)), &ui);
    let emulators = Emulators::new(
        EmulatorServices {
            profiles: Arc::clone(&services.profiles),
            games: Arc::clone(&services.games),
            scanners: Arc::clone(&services.scanners),
            picker: Arc::clone(&services.picker),
            installed: Arc::clone(&services.installed),
            templates: services.templates.clone(),
        },
        Rc::clone(&library),
    );
    Emulators::connect(&Rc::new(RefCell::new(emulators)), &ui);
    let saves = SaveSection::new(
        Arc::clone(&services.games),
        Arc::clone(&services.saves),
        Arc::clone(&services.picker),
    );
    SaveSection::connect(&Rc::new(RefCell::new(saves)), &ui);
    let nas = NasSection::new(
        NasServices {
            settings: Rc::clone(&services.settings),
            nas: services.nas.clone(),
            states: Arc::clone(&services.nas_states),
            games: Arc::clone(&services.games),
            picker: Arc::clone(&services.picker),
            scanners: Arc::clone(&services.scanners),
        },
        Rc::clone(&library),
    );
    NasSection::connect(&Rc::new(RefCell::new(nas)), &ui);
    load_settings(&ui, services.settings.as_ref());

    let weak = ui.as_weak();
    let s = Rc::clone(&services);
    ui.on_save_settings(move || {
        if let Some(ui) = weak.upgrade() {
            save_settings(&ui, s.settings.as_ref());
        }
    });
    let weak = ui.as_weak();
    let s = Rc::clone(&services);
    ui.global::<SettingsPage>().on_save_keys(move || {
        if let Some(ui) = weak.upgrade() {
            save_keys(&ui, s.settings.as_ref());
        }
    });
    let console = Arc::new(AtomicBool::new(false));
    connect_mode_switch(&ui, &services, &options, Arc::clone(&console));
    forward_remote(&ui, events, Arc::clone(&console));
    ui.run()?;
    Ok(if console.load(Ordering::SeqCst) {
        DesktopExit::Console
    } else {
        DesktopExit::Closed
    })
}

/// The "switch to console mode" button (ends the window with `console` set) and the switch
/// method setting (saved at once).
fn connect_mode_switch(
    ui: &DesktopWindow,
    services: &Rc<DesktopServices>,
    options: &DesktopOptions,
    console: Arc<AtomicBool>,
) {
    let switch = ui.global::<ModeSwitch>();
    let available = options.dedicated_available;
    let dedicated = services.settings.dedicated_session();
    switch.set_closes_apps(available && dedicated);
    switch.set_method(if dedicated { 0 } else { 1 });
    switch.on_switch_now(move || {
        tracing::info!("switch to console mode asked from the desktop window");
        console.store(true, Ordering::SeqCst);
        let _ = slint::quit_event_loop();
    });
    let weak = ui.as_weak();
    let s = Rc::clone(services);
    switch.on_method_changed(move |method| {
        let Some(ui) = weak.upgrade() else { return };
        let switch = ui.global::<ModeSwitch>();
        switch.set_closes_apps(available && method == 0);
        match s.settings.set_dedicated_session(method == 0) {
            Ok(()) => {
                tracing::info!(dedicated = method == 0, "switch method saved");
                switch.set_method_status(1);
            }
            Err(err) => {
                switch.set_method_detail(err.as_str().into());
                switch.set_method_status(2);
            }
        }
    });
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
    let keys = store.api_keys();
    let page = ui.global::<SettingsPage>();
    page.set_steamgriddb_key(keys.steamgriddb.as_str().into());
    page.set_igdb_client_id(keys.igdb_client_id.as_str().into());
    page.set_igdb_client_secret(keys.igdb_client_secret.as_str().into());
}

fn save_keys(ui: &DesktopWindow, store: &dyn SettingsStore) {
    let page = ui.global::<SettingsPage>();
    let keys = ApiKeys {
        steamgriddb: page.get_steamgriddb_key().to_string(),
        igdb_client_id: page.get_igdb_client_id().to_string(),
        igdb_client_secret: page.get_igdb_client_secret().to_string(),
    };
    match store.set_api_keys(&keys) {
        Ok(()) => {
            tracing::info!("artwork API keys saved");
            page.set_keys_status(1);
        }
        Err(err) => {
            page.set_keys_detail(err.as_str().into());
            page.set_keys_status(2);
        }
    }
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

/// Shows the window when another `lico` asks for it, ends it (flag `console`) when console mode
/// is asked; other commands mean nothing here.
fn forward_remote(ui: &DesktopWindow, events: Receiver<InputEvent>, console: Arc<AtomicBool>) {
    let weak = ui.as_weak();
    let spawned = std::thread::Builder::new()
        .name("lico-ui-forward".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                let sent = match event {
                    InputEvent::Remote(RemoteCommand::Show) => weak.upgrade_in_event_loop(|ui| {
                        if let Err(err) = ui.show() {
                            tracing::warn!(%err, "cannot show the desktop window");
                        }
                    }),
                    InputEvent::Remote(RemoteCommand::Console) => {
                        console.store(true, Ordering::SeqCst);
                        weak.upgrade_in_event_loop(|_| {
                            let _ = slint::quit_event_loop();
                        })
                    }
                    _ => continue,
                };
                if sent.is_err() {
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
