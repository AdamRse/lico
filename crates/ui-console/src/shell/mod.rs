//! Console shell: creates the window, forwards input and game events to `State::handle` and shows
//! the result. `events` = channel to the UI thread, `effects` = what actions do, `launch` = start
//! and end of games, `data` = what is
//! read from the repositories, `window` + `overlay` = window placement over a running game, `sounds` = what
//! is heard.

mod data;
mod effects;
mod events;
mod launch;
mod overlay;
mod sounds;
mod window;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use input::{InputEvent, InputService, Modifiers, NavAction, RemoteCommand};
use lico_core::model::GameArt;
use lico_core::services::{
    Clock, Cue, FilterRepository, GameControl, GameEvent, GameRepository, NasControl, PlayHistory,
    PowerControl, SaveManager, SoundPlayer, SyncRepository, WindowStacking,
};
use slint::{ComponentHandle, Timer};

use crate::art::ArtStore;
use crate::generated::ConsoleWindow;
use crate::library::Library;
use crate::state::{Effect, State, Zone};
use crate::view;
use data::{load_entries, nas_states, views};
use events::{UiEvent, forward, listen_nas};
use launch::LaunchTimers;
use overlay::Placement;
use sounds::{Focus, Scene};

/// Services the console needs.
pub struct ConsoleServices {
    pub games: Arc<dyn GameRepository>,
    pub history: Arc<dyn PlayHistory>,
    /// Smart filters and the remembered sort order.
    pub filters: Arc<dyn FilterRepository>,
    pub control: Arc<dyn GameControl>,
    pub power: Arc<dyn PowerControl>,
    pub clock: Arc<dyn Clock>,
    /// Compositor help to put the window over a game (KWin); `None` = hide/show the window.
    pub stacking: Option<Arc<dyn WindowStacking>>,
    pub settings: Rc<dyn ConsoleSettings>,
    /// Save versions shown and restored from the game page.
    pub saves: Arc<dyn SaveManager>,
    /// NAS thread (its save states shown on the game page); `None` when not running.
    pub nas: Option<Arc<dyn NasControl>>,
    /// NAS state of each game's saves, read at start.
    pub nas_states: Arc<dyn SyncRepository>,
    /// Sounds of the console; `None` = silent.
    pub sounds: Option<Arc<dyn SoundPlayer>>,
}

/// Settings the console can change (implemented by the app on `config.toml`).
pub trait ConsoleSettings {
    /// Saves the switch method (`true` = dedicated session); the error is shown to the user.
    fn set_dedicated_session(&self, on: bool) -> Result<(), String>;
}

/// Console start options.
pub struct ConsoleOptions {
    /// Normal window instead of fullscreen (development).
    pub windowed: bool,
    /// UI language code from config.
    pub language: String,
    /// lico version shown in settings.
    pub version: String,
    /// How far back "recently played" goes.
    pub recent: Duration,
    /// Switch method from config (`true` = dedicated session).
    pub dedicated_session: bool,
    /// Longest time the loading screen stays without seeing the game's window.
    pub start_timeout: Duration,
    /// Play the intro animation first.
    pub intro: bool,
}

/// Errors that stop the console UI.
#[derive(Debug, thiserror::Error)]
pub enum ConsoleError {
    #[error("cannot create the console window: {0}")]
    Platform(#[from] slint::PlatformError),
}

/// Runs the console UI until the user leaves console mode.
pub fn run(
    services: ConsoleServices,
    options: ConsoleOptions,
    input: InputService,
    input_events: Receiver<InputEvent>,
    game_events: Receiver<GameEvent>,
    art_events: Receiver<Vec<GameArt>>,
) -> Result<(), ConsoleError> {
    let ui = ConsoleWindow::new()?;
    ui_kit::set_app_id()?;
    if let Err(err) = ui_kit::select_language(&options.language) {
        tracing::warn!(%err, "UI stays in English");
    }
    ui.set_version(options.version.as_str().into());
    ui.window().set_fullscreen(!options.windowed);

    let (sender, receiver) = mpsc::channel();
    forward(&ui, input_events, sender.clone(), UiEvent::Input);
    forward(&ui, game_events, sender.clone(), UiEvent::Game);
    forward(&ui, art_events, sender.clone(), UiEvent::Art);
    listen_nas(&ui, &services, sender.clone());

    let library = Library::with_views(
        load_entries(&services),
        views(&services, options.recent, true),
    );
    let mut state = State::new(library);
    state.dedicated_session = options.dedicated_session;
    state.nas = nas_states(&services);
    state.intro = options.intro;
    let shell = Rc::new(RefCell::new(Shell {
        recent: options.recent,
        ui: ui.as_weak(),
        state,
        services,
        input,
        events: receiver,
        sender,
        launch_timers: LaunchTimers::new(options.start_timeout),
        toast_timer: Timer::default(),
        art: ArtStore::default(),
        placement: Rc::new(Cell::new(Placement::Normal)),
        raise_timer: Timer::default(),
        quitting: false,
        scene: Cell::new(Scene::default()),
        fullscreen: !options.windowed,
    }));
    shell.borrow().render(true);
    connect_callbacks(&ui, &shell);
    ui.show()?;
    // Not `run_event_loop`: the window is hidden while a game has the screen, and that must
    // not end the loop.
    slint::run_event_loop_until_quit()?;
    ui.hide()?;
    Ok(())
}

fn connect_callbacks(ui: &ConsoleWindow, shell: &Rc<RefCell<Shell>>) {
    let s = Rc::clone(shell);
    ui.on_pump(move || s.borrow_mut().drain());
    let s = Rc::clone(shell);
    ui.on_key(move |text, ctrl, alt, shift, meta| {
        let modifiers = Modifiers {
            ctrl,
            alt,
            shift,
            meta,
        };
        let mut shell = s.borrow_mut();
        let actions = shell.input.keyboard_actions(&text, modifiers);
        for action in &actions {
            shell.nav(*action);
        }
        !actions.is_empty()
    });
    let s = Rc::clone(shell);
    ui.on_window_active(move |active| s.borrow_mut().on_window_active(active));
    let s = Rc::clone(shell);
    ui.on_game_shown(move || s.borrow_mut().on_game_shown());
    let s = Rc::clone(shell);
    ui.on_intro_started(move || s.borrow().cue(Cue::IntroStarted));
    let s = Rc::clone(shell);
    ui.on_intro_ended(move || s.borrow_mut().on_intro_ended());
    let s = Rc::clone(shell);
    ui.on_clicked(move |zone, index| {
        let zone = match zone {
            0 => Zone::Filters,
            1 => Zone::Recents,
            _ => Zone::Grid,
        };
        let index = usize::try_from(index).unwrap_or(0);
        s.borrow_mut().update(|state| state.click(zone, index));
    });
    let s = Rc::clone(shell);
    ui.on_panel_clicked(move |line| {
        let line = usize::try_from(line).ok();
        s.borrow_mut().update(|state| state.click_panel(line));
    });
    let s = Rc::clone(shell);
    ui.on_setting_clicked(move || s.borrow_mut().update(State::click_setting));
    let s = Rc::clone(shell);
    ui.on_play_clicked(move || s.borrow_mut().nav(NavAction::Confirm));
    let s = Rc::clone(shell);
    ui.on_menu_clicked(move |index| {
        let mut shell = s.borrow_mut();
        if let Some(menu) = &mut shell.state.menu {
            menu.index = usize::try_from(index)
                .unwrap_or(0)
                .min(menu.items.len() - 1);
        }
        shell.nav(NavAction::Confirm);
    });
    let s = Rc::clone(shell);
    ui.on_menu_close_clicked(move || s.borrow_mut().nav(NavAction::Back));
    let s = Rc::clone(shell);
    ui.on_dialog_clicked(move |confirm| {
        let mut shell = s.borrow_mut();
        if let Some(dialog) = &mut shell.state.dialog {
            dialog.confirm_focused = confirm;
        }
        shell.nav(NavAction::Confirm);
    });
}

/// UI-thread state: the window, the navigation state and the services.
struct Shell {
    recent: Duration,
    ui: slint::Weak<ConsoleWindow>,
    state: State,
    services: ConsoleServices,
    input: InputService,
    events: Receiver<UiEvent>,
    /// For work done in other threads (starting a game).
    sender: Sender<UiEvent>,
    launch_timers: LaunchTimers,
    toast_timer: Timer,
    art: ArtStore,
    /// Window placement relative to the running game (see `overlay`).
    placement: Rc<Cell<Placement>>,
    raise_timer: Timer,
    /// What the sounds followed at the last render.
    scene: Cell<Scene>,
    fullscreen: bool,
    /// "Quit game" was confirmed: stay over the game until it has ended.
    quitting: bool,
}

impl Shell {
    /// Processes every queued event.
    fn drain(&mut self) {
        // Artwork batches are merged: one render for everything queued.
        let (mut art, mut rebuild, mut reload) = (false, false, false);
        while let Ok(event) = self.events.try_recv() {
            match event {
                UiEvent::Input(event) => self.on_input(event),
                UiEvent::Game(event) => self.on_game(event),
                UiEvent::Nas(sync) => {
                    if let Some(states) = &mut self.state.nas {
                        states.insert(sync.game, sync.state);
                    }
                }
                UiEvent::Art(batch) => {
                    art = true;
                    for found in batch {
                        reload |= found.game_changed;
                        rebuild |= self.art.update(found);
                    }
                }
            }
        }
        if reload {
            self.reload();
        } else if art {
            // New covers only fill empty cards; replaced ones need fresh models.
            self.render(rebuild || self.recents_lack_art());
        }
    }

    /// Whether a recent game has a cover file not shown yet (recents are not windowed).
    fn recents_lack_art(&self) -> bool {
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        let lib = &self.state.library;
        let shown = ui.get_recents();
        lib.recents.iter().enumerate().any(|(row, i)| {
            use slint::Model;
            let empty = shown
                .row_data(row)
                .is_some_and(|item| item.artwork.size().width == 0);
            empty && self.art.has_cover(&lib.entries[*i].game.id)
        })
    }

    fn nav(&mut self, action: NavAction) {
        self.update(|state| state.handle(action));
    }

    /// Changes the state, carries out the effects, then renders (card models only if needed).
    fn update(&mut self, change: impl FnOnce(&mut State) -> Vec<Effect>) {
        let before = self.grid_signature();
        let focus = Focus::of(&self.state);
        let effects = change(&mut self.state);
        if let Some(cue) = focus.cue_to(&Focus::of(&self.state)) {
            self.cue(cue);
        }
        self.apply(effects);
        let changed = before != self.grid_signature();
        self.render(changed);
    }

    /// What the card and chip models show: when it changes, they are rebuilt.
    fn grid_signature(&self) -> (usize, Vec<usize>, usize, bool) {
        let lib = &self.state.library;
        (
            lib.active_filter,
            lib.visible.clone(),
            lib.selected.len(),
            lib.show_hidden,
        )
    }

    fn on_input(&mut self, event: InputEvent) {
        match event {
            InputEvent::Action { action, .. } => self.nav(action),
            InputEvent::Remote(RemoteCommand::ExitConsole) => self.apply(vec![Effect::Exit]),
            InputEvent::Remote(RemoteCommand::Menu) => {
                self.state.open_menu();
                self.render(false);
            }
            // Already in console mode: "switch to console" just brings the window forward.
            InputEvent::Remote(RemoteCommand::Show | RemoteCommand::Console) => {
                if let Some(ui) = self.ui.upgrade()
                    && let Err(err) = ui.show()
                {
                    tracing::warn!(%err, "cannot show the console window");
                }
            }
            InputEvent::Remote(RemoteCommand::GamepadConsole | RemoteCommand::Stop) => {}
            InputEvent::GamepadConnected { name, battery, .. } => {
                tracing::info!(name, ?battery, "gamepad connected");
            }
            InputEvent::GamepadDisconnected { id } => tracing::info!(id, "gamepad disconnected"),
            InputEvent::BatteryChanged { .. } => {}
        }
    }

    fn reload(&mut self) {
        let mut library = self.state.library.clone();
        let entries = load_entries(&self.services);
        library.reload(entries, views(&self.services, self.recent, false));
        self.state.reload(library);
        self.render(true);
    }

    fn render(&self, library_changed: bool) {
        if let Some(ui) = self.ui.upgrade() {
            view::render(
                &ui,
                &self.state,
                &self.art,
                library_changed,
                self.services.clock.now(),
            );
        }
        self.input
            .set_navigation_paused(self.state.navigation_paused());
        self.follow_scene();
        self.place_window();
    }
}
