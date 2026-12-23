//! Wiring tests of the desktop window on Slint's headless backend: the callbacks of each section
//! reach the services and the answers come back to the Slint globals. File dialogs and NAS
//! events need an event loop and are not covered here.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

use lico_core::CoreResult;
use lico_core::model::setup::{ConsoleSetup, DetectedSetup};
use lico_core::model::{
    Game, GameArt, GameId, Installed, SaveLocation, SaveVersion, SnapshotKind, SourceId,
};
use lico_core::services::{NasEvent, NasJob, ProtonView, set_label};
use lico_core::testing::{FakeProton, MemoryProfiles, MemoryRepos, StaticScanner};
use slint::Model;

use super::*;
use crate::generated::{
    EmulatorPage, GameProton, GameSheet, LabelPage, LibraryPage, ModeSwitch, NasPage, ProtonPage,
    SavePage, StartupPage,
};
use crate::settings::{ApiKeys, BackgroundSettings, EmergencyExit, NasSettings};

#[derive(Default)]
struct Settings {
    saved: RefCell<Vec<&'static str>>,
}

impl SettingsStore for Settings {
    fn emergency_exit(&self) -> EmergencyExit {
        EmergencyExit {
            buttons: vec!["Select".into(), "Start".into()],
            hold_ms: 3000,
            keyboard: "Ctrl+Alt+Escape".into(),
        }
    }
    fn set_emergency_exit(&self, _: &[String], _: u64) -> Result<(), String> {
        self.saved.borrow_mut().push("combo");
        Ok(())
    }
    fn api_keys(&self) -> ApiKeys {
        ApiKeys::default()
    }
    fn set_api_keys(&self, _: &ApiKeys) -> Result<(), String> {
        self.saved.borrow_mut().push("keys");
        Ok(())
    }
    fn dedicated_session(&self) -> bool {
        true
    }
    fn set_dedicated_session(&self, _: bool) -> Result<(), String> {
        Err("read only".into())
    }
    fn nas(&self) -> NasSettings {
        NasSettings::default()
    }
    fn set_nas(&self, _: &NasSettings) -> Result<(), String> {
        self.saved.borrow_mut().push("nas");
        Ok(())
    }
    fn console_setup(&self) -> ConsoleSetup {
        ConsoleSetup::default()
    }
    fn set_console_setup(&self, _: &ConsoleSetup) -> Result<(), String> {
        self.saved.borrow_mut().push("setup");
        Ok(())
    }
    fn proton_auto(&self) -> bool {
        true
    }
    fn set_proton_auto(&self, on: bool) -> Result<(), String> {
        assert!(!on);
        self.saved.borrow_mut().push("proton");
        Ok(())
    }
    fn background(&self) -> BackgroundSettings {
        BackgroundSettings {
            buttons: vec!["Select".into(), "Start".into()],
            hold_ms: 2000,
            ..BackgroundSettings::default()
        }
    }
    fn set_background(&self, s: &BackgroundSettings) -> Result<(), String> {
        assert_eq!(s.buttons, ["Select", "Start"], "kept while turned off");
        self.saved.borrow_mut().push("background");
        Ok(())
    }
}

struct NoDialog;

impl FilePicker for NoDialog {
    fn pick(&self, _: &str, _: bool, _: Option<&Path>) -> Result<Option<PathBuf>, String> {
        Ok(None)
    }
}

/// No saves anywhere, no versions.
struct NoSaves;

impl SaveManager for NoSaves {
    fn locations(&self, _: &Game) -> Vec<SaveLocation> {
        Vec::new()
    }
    fn manual_paths(&self, _: &GameId) -> CoreResult<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    fn set_manual_paths(&self, _: &GameId, _: &[PathBuf]) -> CoreResult<()> {
        Ok(())
    }
    fn versions(&self, _: &GameId) -> CoreResult<Vec<SaveVersion>> {
        Ok(Vec::new())
    }
    fn snapshot_now(&self, _: &Game) -> CoreResult<SnapshotKind> {
        Ok(SnapshotKind::NoSaves)
    }
    fn restore(&self, _: &Game, _: &SaveVersion) -> CoreResult<()> {
        Ok(())
    }
    fn delete_version(&self, _: &SaveVersion) -> CoreResult<()> {
        Ok(())
    }
    fn versions_folder(&self, _: &GameId) -> PathBuf {
        PathBuf::new()
    }
    fn describe_versions(&self, _: &GameId) -> CoreResult<()> {
        Ok(())
    }
    fn import_versions(&self, _: &Game) -> CoreResult<usize> {
        Ok(0)
    }
}

#[derive(Default)]
struct Nas(Mutex<Vec<NasJob>>);

impl NasControl for Nas {
    fn request(&self, job: NasJob) {
        self.0.lock().unwrap().push(job);
    }
    fn listen(&self, _: Box<dyn Fn(NasEvent) + Send + Sync>) {}
}

/// No screens: they are read on a thread, which needs an event loop to answer.
struct NoScreens;

impl SetupControl for NoScreens {
    fn detect(&self) -> CoreResult<DetectedSetup> {
        Ok(DetectedSetup::default())
    }
    fn test(&self, _: &ConsoleSetup) -> CoreResult<()> {
        Ok(())
    }
}

struct Desktop {
    ui: DesktopWindow,
    repos: Arc<MemoryRepos>,
    settings: Rc<Settings>,
    nas: Arc<Nas>,
    proton: Arc<FakeProton>,
    console: Arc<AtomicBool>,
    /// How many times the library was said to have changed.
    lookups: Arc<AtomicUsize>,
    dedicated: Rc<Cell<DedicatedState>>,
}

/// A window over two known games (labels "Coop" on the first) and a scanner finding a third.
fn desktop() -> Desktop {
    i_slint_backend_testing::init_no_event_loop();
    let repos = Arc::new(MemoryRepos::default());
    for (id, title) in [("1", "Alba"), ("2", "Zelda")] {
        let game = Game::new(SourceId::NATIVE, id, title);
        repos.upsert_game(&game).unwrap();
    }
    let first = GameId::parse("native:1").unwrap();
    set_label(repos.as_ref(), &first, "Coop", true).unwrap();
    let mut scanners: Registry<dyn LibraryScanner> = Registry::default();
    scanners
        .register(Arc::new(StaticScanner {
            source: SourceId::STEAM,
            games: vec![Game::new(SourceId::STEAM, "3", "Portal")],
        }))
        .unwrap();
    let settings = Rc::new(Settings::default());
    let nas = Arc::new(Nas::default());
    let proton = Arc::new(FakeProton::recommending_11_19());
    let lookups = Arc::new(AtomicUsize::new(0));
    let services = DesktopServices {
        games: repos.clone(),
        filters: repos.clone(),
        scanners: Arc::new(scanners),
        settings: settings.clone(),
        picker: Arc::new(NoDialog),
        runners: Vec::new(),
        profiles: Arc::new(MemoryProfiles::default()),
        templates: Vec::new(),
        installed: Arc::new(|_| Installed::Missing),
        artwork: repos.clone(),
        art_preview: Arc::new(|game| GameArt {
            game: game.id.clone(),
            cover: None,
            hero: None,
            game_changed: false,
        }),
        library_changed: Arc::new({
            let lookups = lookups.clone();
            move || {
                lookups.fetch_add(1, Ordering::SeqCst);
            }
        }),
        saves: Arc::new(NoSaves),
        nas: Some(nas.clone()),
        nas_states: repos.clone(),
        setup: Arc::new(NoScreens),
        proton: Some(proton.clone()),
    };
    let dedicated = Rc::new(Cell::new(DedicatedState::Usable));
    let options = DesktopOptions {
        language: "en".into(),
        version: "1.2.3".into(),
        dedicated: Rc::new({
            let state = Rc::clone(&dedicated);
            move || state.get()
        }),
    };
    let ui = DesktopWindow::new().unwrap();
    let console = connect(&ui, &services, &options);
    Desktop {
        ui,
        repos,
        settings,
        nas,
        proton,
        console,
        lookups,
        dedicated,
    }
}

#[test]
fn library_lists_adds_edits_and_deletes_games() {
    let d = desktop();
    let page = d.ui.global::<LibraryPage>();
    assert_eq!(page.get_games().row_count(), 2);

    page.invoke_add();
    assert!(page.get_editing() && page.get_is_new());
    page.invoke_save();
    assert_eq!(page.get_status(), 1, "a name is required");
    page.set_title_text("Celeste".into());
    page.set_command("/games/celeste".into());
    page.invoke_save();
    assert!(!page.get_editing());
    assert_eq!(d.lookups.load(Ordering::SeqCst), 1, "new game looked up");
    assert_eq!(page.get_games().row_count(), 3);

    let row = page
        .get_games()
        .iter()
        .position(|g| g.title == "Celeste")
        .unwrap();
    page.invoke_open(i32::try_from(row).unwrap());
    d.ui.global::<GameSheet>().invoke_edit_launch();
    assert_eq!(page.get_command(), "/games/celeste");
    page.invoke_delete();
    assert_eq!(page.get_games().row_count(), 2);
}

#[test]
fn refresh_from_any_section_updates_the_library() {
    let d = desktop();
    let page = d.ui.global::<LibraryPage>();
    d.ui.global::<EmulatorPage>().invoke_refresh();
    assert_eq!(page.get_games().row_count(), 3);
    assert!(!page.get_refresh_failed());
    page.invoke_refresh();
    assert_eq!(page.get_games().row_count(), 3);
}

#[test]
fn sheet_changes_labels_in_the_library() {
    let d = desktop();
    let (page, sheet) = (d.ui.global::<LibraryPage>(), d.ui.global::<GameSheet>());
    page.invoke_open(1);
    assert!(sheet.get_open());
    assert_eq!(sheet.get_title(), "Zelda");
    sheet.set_new_label("RPG".into());
    sheet.invoke_add_label();
    assert_eq!(page.get_games().row_data(1).unwrap().labels, "RPG");
    sheet.invoke_remove_label(0);
    assert_eq!(page.get_games().row_data(1).unwrap().labels, "");
    sheet.invoke_close();
    assert!(!sheet.get_open());
}

#[test]
fn sheet_gamepad_choices_hide_and_show_the_game() {
    let d = desktop();
    let (page, sheet) = (d.ui.global::<LibraryPage>(), d.ui.global::<GameSheet>());
    let hidden = || page.get_games().row_data(1).unwrap().hidden;
    page.invoke_open(1);
    assert!(sheet.get_in_console() && !hidden(), "unknown: shown");
    sheet.invoke_support_changed(3);
    assert!(!sheet.get_in_console() && hidden(), "keyboard only");
    assert_eq!(sheet.get_support_index(), 3);
    sheet.invoke_play_with_changed(1);
    assert!(sheet.get_in_console() && !hidden(), "the player wins");
    sheet.invoke_support_changed(0);
    sheet.invoke_play_with_changed(2);
    assert!(!sheet.get_in_console() && hidden());
    page.invoke_open(0);
    assert_eq!(sheet.get_play_with_index(), 0);
}

#[test]
fn labels_are_renamed_and_filters_saved() {
    let d = desktop();
    let page = d.ui.global::<LabelPage>();
    page.invoke_shown();
    assert_eq!(page.get_labels().row_count(), 1);
    page.invoke_start_rename(0);
    page.set_rename_text("Together".into());
    page.invoke_rename();
    assert_eq!(page.get_labels().row_data(0).unwrap().name, "Together");

    page.invoke_add_filter();
    page.set_name("Never".into());
    page.invoke_tag_state(0, 1);
    page.invoke_save();
    assert_eq!(page.get_status(), 0);
    assert_eq!(d.repos.smart_filters().unwrap().len(), 1);
}

#[test]
fn saves_are_searched_and_opened() {
    let d = desktop();
    let page = d.ui.global::<SavePage>();
    page.invoke_shown();
    assert_eq!(page.get_games().row_count(), 2);
    page.set_search("zel".into());
    page.invoke_search_edited();
    assert_eq!(page.get_games().row_count(), 1);
    page.invoke_open_game(0);
    assert_eq!(page.get_title(), "Zelda");
    page.invoke_snapshot();
    assert_eq!(page.get_status(), 3, "no saves found");
    page.invoke_close_game();
    assert!(!page.get_open());
}

#[test]
fn nas_form_is_checked_saved_and_tested() {
    let d = desktop();
    let page = d.ui.global::<NasPage>();
    page.invoke_shown();
    page.set_enabled(true);
    page.invoke_test();
    assert_eq!(page.get_form_status(), 2, "a host is required");
    page.set_host("nas".into());
    page.invoke_test();
    assert_eq!(*d.nas.0.lock().unwrap(), [NasJob::Check]);
    assert_eq!(*d.settings.saved.borrow(), ["nas"]);
}

#[test]
fn settings_are_shown_and_saved() {
    let d = desktop();
    let page = d.ui.global::<SettingsPage>();
    assert_eq!(page.get_version(), "1.2.3");
    assert_eq!((page.get_button_1(), page.get_button_2()), (1, 2));
    page.invoke_save_combo();
    assert_eq!(page.get_combo_status(), 1);
    page.set_button_2(1);
    page.invoke_save_combo();
    assert_eq!(page.get_combo_status(), 2, "two different buttons");
    page.invoke_save_keys();
    assert_eq!(*d.settings.saved.borrow(), ["combo", "keys"]);

    let switch = d.ui.global::<ModeSwitch>();
    assert!(switch.get_closes_apps() && !switch.get_black_screen());
    // The TV was chosen in "Screens and sound" meanwhile.
    d.dedicated.set(DedicatedState::BlackScreen);
    switch.invoke_refresh();
    assert!(!switch.get_closes_apps() && switch.get_black_screen());
    switch.invoke_method_changed(1);
    assert!(!switch.get_closes_apps() && !switch.get_black_screen());
    assert_eq!(switch.get_method_status(), 2, "the store refused");
    assert!(!d.console.load(Ordering::SeqCst));
}

#[test]
fn startup_settings_are_checked_and_saved() {
    let d = desktop();
    let page = d.ui.global::<StartupPage>();
    assert!(!page.get_start_at_login() && !page.get_combo_enabled());
    assert_eq!((page.get_button_1(), page.get_button_2()), (1, 2));
    assert_eq!(page.get_hold_seconds(), 2);
    page.set_start_at_login(true);
    page.invoke_save();
    assert_eq!(page.get_status(), 1);
    page.set_combo_enabled(true);
    page.set_button_2(0);
    page.invoke_save();
    assert_eq!(page.get_status(), 2, "two different buttons");
    assert_eq!(*d.settings.saved.borrow(), ["background"]);
}

#[test]
fn proton_version_is_chosen_in_the_sheet_and_the_settings() {
    let d = desktop();
    let (page, block) = (d.ui.global::<LibraryPage>(), d.ui.global::<GameProton>());
    page.invoke_open(0);
    assert!(!block.get_shown(), "not a game lico manages Proton for");
    let recommended = d.proton.status.recommended.clone().unwrap();
    *d.proton.view.lock().unwrap() = Some(ProtonView {
        automatic: recommended.clone(),
        builds: vec![recommended],
        previous: Some("GE-Proton10-34".into()),
        ..ProtonView::default()
    });
    page.invoke_open(0);
    let lines: Vec<_> = block.get_options().iter().collect();
    // In the language of this PC.
    assert!(lines[0].ends_with(" (GE-Proton11-19)"), "{}", lines[0]);
    let day = |line: &str| line.contains("2026-12-14") || line.contains("14/12/2026");
    assert!(lines[1].starts_with("GE-Proton11-19 (") && day(&lines[1]));
    assert_eq!(block.get_previous(), "GE-Proton10-34");
    block.invoke_choose(1);
    assert_eq!(block.get_index(), 1);
    block.invoke_choose(0);
    assert_eq!(block.get_index(), 0);
    block.invoke_went_back("native:2".into(), 1, "".into());
    assert_eq!(block.get_status(), 0, "another game's answer");
    block.invoke_went_back("native:1".into(), 3, "why".into());
    assert_eq!(block.get_status(), 3);

    let settings = d.ui.global::<ProtonPage>();
    assert!(settings.get_available() && settings.get_auto());
    assert_eq!(settings.get_current().name, "GE-Proton11-19");
    settings.invoke_auto_changed(false);
    assert_eq!(*d.settings.saved.borrow(), ["proton"]);
    let calls = ["choose GE-Proton11-19", "choose automatic", "wake"];
    assert_eq!(d.proton.calls(), calls);
}
