//! Desktop shell: creates the window, builds the sections from the services, handles remote
//! commands (`lico` started again → show the window) and tells why the window ended.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use input::{InputEvent, RemoteCommand};
use lico_core::model::programs::windows_runner;
use lico_core::model::{DetectedRunner, EmulatorProfile};
use lico_core::services::{
    ArtworkRepository, EmulatorProfiles, FilterRepository, GameBackup, GameInstall, GameRepository,
    LibraryScanner, NasControl, ProtonControl, Registry, SaveManager, SetupControl, SyncRepository,
};
use slint::ComponentHandle;

use crate::emulators::{EmulatorServices, Emulators, InstallCheck, OwnProgram};
use crate::generated::{DesktopWindow, GameSheet, InstallPage, LibraryPage, SettingsPage};
use crate::labels::LabelSection;
use crate::library::{
    ArtPreview, BackupPanel, InfoFound, InstallPanel, InstallServices, Library, LibraryChanged,
    Sheet, SheetArt, SheetProton,
};
use crate::nas::{NasSection, NasServices};
use crate::picker::FilePicker;
use crate::saves::SaveSection;
use crate::screens::ScreenSection;
use crate::settings::{self, DedicatedState, SettingsStore};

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
    /// The program of an emulator fetched from the NAS.
    pub own_program: OwnProgram,
    /// How an emulator is installed here (program or Flatpak).
    pub installed: InstallCheck,
    /// Artwork chosen by the user (game sheet).
    pub artwork: Arc<dyn ArtworkRepository>,
    /// Artwork lico would show for a game (game sheet previews).
    pub art_preview: ArtPreview,
    /// Called when games were added or rescanned (looks up their images and gamepad support).
    pub library_changed: LibraryChanged,
    /// Tells when these lookups found something.
    pub info_found: InfoFound,
    /// Save locations and versions (Saves section).
    pub saves: Arc<dyn SaveManager>,
    /// NAS thread (NAS section, saves sync); `None` in demo.
    pub nas: Option<Arc<dyn NasControl>>,
    /// NAS state of each game's saves.
    pub nas_states: Arc<dyn SyncRepository>,
    /// Screens and sound outputs of the PC (Screens and sound section).
    pub setup: Arc<dyn SetupControl>,
    /// Proton builds of the Heroic games; `None` in demo or without Heroic.
    pub proton: Option<Arc<dyn ProtonControl>>,
    /// Installer of downloaded games; `None` in demo.
    pub installer: Option<Arc<dyn GameInstall>>,
    /// Saves downloaded games on the NAS; `None` in demo.
    pub backup: Option<Arc<dyn GameBackup>>,
}

/// Desktop start options.
pub struct DesktopOptions {
    pub language: String,
    pub version: String,
    /// What choosing the dedicated session would do now; asked again before each switch.
    pub dedicated: Rc<dyn Fn() -> DedicatedState>,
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
    let console = connect(&ui, &services, &options);
    forward_remote(&ui, events, Arc::clone(&console));
    ui.run()?;
    Ok(if console.load(Ordering::SeqCst) {
        DesktopExit::Console
    } else {
        DesktopExit::Closed
    })
}

/// Builds every section and connects it to the services. The returned flag is set when console
/// mode is asked.
fn connect(
    ui: &DesktopWindow,
    services: &DesktopServices,
    options: &DesktopOptions,
) -> Arc<AtomicBool> {
    ui.global::<SettingsPage>()
        .set_version(options.version.as_str().into());
    let library = Library::new(
        Arc::clone(&services.games),
        Arc::clone(&services.scanners),
        Arc::clone(&services.picker),
        &services.runners,
        Arc::clone(&services.library_changed),
    );
    let library = Rc::new(RefCell::new(library));
    Library::connect(&library, ui);
    let installer = InstallPanel::new(
        InstallServices {
            installer: services.installer.clone(),
            backup: services.backup.clone(),
            picker: Arc::clone(&services.picker),
            settings: Rc::clone(&services.settings),
            games: Arc::clone(&services.games),
            art: Arc::clone(&services.art_preview),
        },
        Rc::clone(&library),
        &services.runners,
    );
    BackupPanel::connect(ui, services.backup.clone());
    InstallPanel::connect(&Rc::new(RefCell::new(installer)), ui);
    let sheet = Sheet::new(
        Arc::clone(&services.games),
        Arc::clone(&services.profiles),
        Rc::clone(&library),
        SheetArt {
            artwork: Arc::clone(&services.artwork),
            preview: Arc::clone(&services.art_preview),
            picker: Arc::clone(&services.picker),
        },
        SheetProton::connect(ui, Arc::clone(&services.games), services.proton.clone()),
    );
    Sheet::connect(&Rc::new(RefCell::new(sheet)), ui);
    let weak = ui.as_weak();
    (services.info_found)(Box::new(move || {
        // Fails only when the window is closing.
        let _ = weak.upgrade_in_event_loop(|ui| show_found(&ui));
    }));
    let labels = LabelSection::new(Arc::clone(&services.games), Arc::clone(&services.filters));
    LabelSection::connect(&Rc::new(RefCell::new(labels)), ui);
    let emulators = Emulators::new(
        EmulatorServices {
            profiles: Arc::clone(&services.profiles),
            games: Arc::clone(&services.games),
            picker: Arc::clone(&services.picker),
            installed: Arc::clone(&services.installed),
            templates: services.templates.clone(),
            own_program: Arc::clone(&services.own_program),
        },
        Rc::clone(&library),
    );
    Emulators::connect(&Rc::new(RefCell::new(emulators)), ui);
    let saves = SaveSection::new(
        Arc::clone(&services.games),
        Arc::clone(&services.saves),
        Arc::clone(&services.picker),
    );
    SaveSection::connect(&Rc::new(RefCell::new(saves)), ui);
    let nas = NasSection::new(
        NasServices {
            settings: Rc::clone(&services.settings),
            nas: services.nas.clone(),
            states: Arc::clone(&services.nas_states),
            games: Arc::clone(&services.games),
            picker: Arc::clone(&services.picker),
            runner: windows_runner(&services.runners),
        },
        Rc::clone(&library),
    );
    NasSection::connect(&Rc::new(RefCell::new(nas)), ui);
    let screens = ScreenSection::new(Rc::clone(&services.settings), Arc::clone(&services.setup));
    ScreenSection::connect(&Rc::new(RefCell::new(screens)), ui);
    settings::connect(ui, &services.settings, services.proton.as_ref());
    let console = Arc::new(AtomicBool::new(false));
    settings::connect_mode_switch(
        ui,
        &services.settings,
        Rc::clone(&options.dedicated),
        Arc::clone(&console),
    );
    console
}

/// Images, labels or gamepad support of games were found: shows them where they are visible.
fn show_found(ui: &DesktopWindow) {
    ui.global::<LibraryPage>().invoke_shown();
    let sheet = ui.global::<GameSheet>();
    if sheet.get_open() {
        sheet.invoke_art_changed();
    }
    ui.global::<InstallPage>().invoke_art_found();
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
                    InputEvent::Remote(RemoteCommand::Console | RemoteCommand::GamepadConsole) => {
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

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;
