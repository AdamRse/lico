//! Console shell: creates the window, forwards input and game events to the UI thread, runs
//! `State::handle` and applies its effects through the services (launch, quit, power).
//! Events from other threads go through a channel; `invoke_pump` wakes the event loop (no polling).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use input::{InputEvent, InputService, Modifiers, RemoteCommand};
use lico_core::model::{GameId, PlayStats};
use lico_core::services::{
    Clock, GameControl, GameEvent, GameRepository, PlayHistory, PowerControl,
};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::generated::ConsoleWindow;
use crate::library::{Entry, Library};
use crate::state::{Effect, State, Zone};
use crate::view;

/// How long a toast stays on screen.
const TOAST_DURATION: Duration = Duration::from_secs(5);

/// Services the console needs.
pub struct ConsoleServices {
    pub games: Arc<dyn GameRepository>,
    pub history: Arc<dyn PlayHistory>,
    pub control: Arc<dyn GameControl>,
    pub power: Arc<dyn PowerControl>,
    pub clock: Arc<dyn Clock>,
}

/// Console start options.
pub struct ConsoleOptions {
    /// Normal window instead of fullscreen (development).
    pub windowed: bool,
    /// UI language code from config.
    pub language: String,
    /// lico version shown in settings.
    pub version: String,
}

/// Errors that stop the console UI.
#[derive(Debug, thiserror::Error)]
pub enum ConsoleError {
    #[error("cannot create the console window: {0}")]
    Platform(#[from] slint::PlatformError),
}

/// Something for the UI thread.
enum UiEvent {
    Input(InputEvent),
    Game(GameEvent),
}

/// Runs the console UI until the user leaves console mode.
pub fn run(
    services: ConsoleServices,
    options: ConsoleOptions,
    input: InputService,
    input_events: Receiver<InputEvent>,
    game_events: Receiver<GameEvent>,
) -> Result<(), ConsoleError> {
    let ui = ConsoleWindow::new()?;
    if let Err(err) = ui_kit::select_language(&options.language) {
        tracing::warn!(%err, "UI stays in English");
    }
    ui.set_version(options.version.as_str().into());
    ui.window().set_fullscreen(!options.windowed);

    let (sender, receiver) = mpsc::channel();
    forward(&ui, input_events, sender.clone(), UiEvent::Input);
    forward(&ui, game_events, sender, UiEvent::Game);

    let library = load_library(&services);
    let shell = Rc::new(RefCell::new(Shell {
        ui: ui.as_weak(),
        state: State::new(library),
        services,
        input,
        events: receiver,
        toast_timer: Timer::default(),
    }));
    shell.borrow().render(true);
    connect_callbacks(&ui, &shell);
    ui.run()?;
    Ok(())
}

/// Moves events of `source` to the UI thread, one thread per source (blocked on `recv`).
fn forward<T: Send + 'static>(
    ui: &ConsoleWindow,
    source: Receiver<T>,
    sender: Sender<UiEvent>,
    wrap: fn(T) -> UiEvent,
) {
    let weak = ui.as_weak();
    let spawned = std::thread::Builder::new()
        .name("lico-ui-forward".into())
        .spawn(move || {
            while let Ok(event) = source.recv() {
                if sender.send(wrap(event)).is_err() {
                    break;
                }
                // Fails once the event loop has stopped: nothing left to wake.
                if weak.upgrade_in_event_loop(|ui| ui.invoke_pump()).is_err() {
                    break;
                }
            }
        });
    if let Err(err) = spawned {
        tracing::error!(%err, "cannot start the UI event forwarder");
    }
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
            let effects = shell.state.handle(*action);
            shell.apply(effects);
        }
        shell.render(false);
        !actions.is_empty()
    });
    let s = Rc::clone(shell);
    ui.on_clicked(move |zone, index| {
        let zone = match zone {
            0 => Zone::Filters,
            1 => Zone::Recents,
            _ => Zone::Grid,
        };
        let mut shell = s.borrow_mut();
        let filters_before = shell.state.library.active_filter;
        let effects = shell.state.click(zone, usize::try_from(index).unwrap_or(0));
        shell.apply(effects);
        let changed = filters_before != shell.state.library.active_filter;
        shell.render(changed);
    });
    let s = Rc::clone(shell);
    ui.on_play_clicked(move || s.borrow_mut().nav(input::NavAction::Confirm));
    let s = Rc::clone(shell);
    ui.on_menu_clicked(move |index| {
        let mut shell = s.borrow_mut();
        if let Some(menu) = &mut shell.state.menu {
            menu.index = usize::try_from(index)
                .unwrap_or(0)
                .min(menu.items.len() - 1);
        }
        shell.nav(input::NavAction::Confirm);
    });
    let s = Rc::clone(shell);
    ui.on_menu_close_clicked(move || s.borrow_mut().nav(input::NavAction::Back));
    let s = Rc::clone(shell);
    ui.on_dialog_clicked(move |confirm| {
        let mut shell = s.borrow_mut();
        if let Some(dialog) = &mut shell.state.dialog {
            dialog.confirm_focused = confirm;
        }
        shell.nav(input::NavAction::Confirm);
    });
}

/// UI-thread state: the window, the navigation state and the services.
struct Shell {
    ui: slint::Weak<ConsoleWindow>,
    state: State,
    services: ConsoleServices,
    input: InputService,
    events: Receiver<UiEvent>,
    toast_timer: Timer,
}

impl Shell {
    /// Processes every queued event.
    fn drain(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                UiEvent::Input(event) => self.on_input(event),
                UiEvent::Game(event) => self.on_game(event),
            }
        }
    }

    fn nav(&mut self, action: input::NavAction) {
        let filter = self.state.library.active_filter;
        let effects = self.state.handle(action);
        self.apply(effects);
        let changed = filter != self.state.library.active_filter;
        self.render(changed);
    }

    fn on_input(&mut self, event: InputEvent) {
        match event {
            InputEvent::Action { action, .. } => self.nav(action),
            InputEvent::Remote(RemoteCommand::ExitConsole) => self.apply(vec![Effect::Exit]),
            InputEvent::Remote(RemoteCommand::Menu) => {
                self.state.open_menu();
                self.render(false);
            }
            InputEvent::Remote(RemoteCommand::Show) => {
                if let Some(ui) = self.ui.upgrade()
                    && let Err(err) = ui.show()
                {
                    tracing::warn!(%err, "cannot show the console window");
                }
            }
            InputEvent::GamepadConnected { name, battery, .. } => {
                tracing::info!(name, ?battery, "gamepad connected");
            }
            InputEvent::GamepadDisconnected { id } => tracing::info!(id, "gamepad disconnected"),
            InputEvent::BatteryChanged { .. } => {}
        }
    }

    fn on_game(&mut self, event: GameEvent) {
        match event {
            GameEvent::Started(id) => self.state.set_running(Some(id)),
            GameEvent::Ended { game, played, code } => {
                tracing::info!(%game, ?played, ?code, "game ended");
                self.state.set_running(None);
                if code.is_some_and(|c| c != 0) && played < Duration::from_secs(10) {
                    self.toast(4, &code.unwrap_or_default().to_string());
                }
                self.reload();
            }
            GameEvent::Failed { game, error } => {
                tracing::warn!(%game, error, "game failed");
                self.state.set_running(None);
                self.toast(2, &error);
                self.reload();
            }
        }
        self.render(false);
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Launch(id) => self.launch(&id),
                Effect::QuitGame => {
                    if let Err(err) = self.services.control.quit() {
                        self.toast(3, &err.to_string());
                    }
                }
                Effect::Power(action) => {
                    if let Err(err) = self.services.power.request(action) {
                        self.toast(3, &err.to_string());
                    }
                }
                Effect::Exit => {
                    if self.state.running.is_some()
                        && let Err(err) = self.services.control.quit()
                    {
                        tracing::warn!(%err, "cannot quit the running game");
                    }
                    tracing::info!("leaving console mode");
                    if let Err(err) = slint::quit_event_loop() {
                        tracing::error!(%err, "cannot stop the event loop");
                    }
                }
                Effect::AnotherGameRunning => self.toast(1, ""),
            }
        }
        self.input
            .set_navigation_paused(self.state.navigation_paused());
    }

    fn launch(&mut self, id: &GameId) {
        let Some(entry) = self.state.library.position(id) else {
            return;
        };
        let game = self.state.library.entries[entry].game.clone();
        tracing::info!(game = %game.id, title = game.title, "launching");
        match self.services.control.launch(&game) {
            Ok(()) => self.state.set_running(Some(game.id)),
            Err(err) => self.toast(2, &err.to_string()),
        }
    }

    fn reload(&mut self) {
        let library = load_library(&self.services);
        self.state.reload(library);
        self.render(true);
    }

    fn toast(&mut self, kind: i32, detail: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_toast_kind(kind);
        ui.set_toast_detail(detail.into());
        ui.set_toast_shown(true);
        let weak = self.ui.clone();
        self.toast_timer
            .start(TimerMode::SingleShot, TOAST_DURATION, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast_shown(false);
                }
            });
    }

    fn render(&self, library_changed: bool) {
        if let Some(ui) = self.ui.upgrade() {
            view::render(&ui, &self.state, library_changed, self.services.clock.now());
        }
        self.input
            .set_navigation_paused(self.state.navigation_paused());
    }
}

/// Reads installed games and their play stats. Errors leave an empty library (logged).
fn load_library(services: &ConsoleServices) -> Library {
    let games = services.games.games().unwrap_or_else(|err| {
        tracing::error!(%err, "cannot read the library");
        Vec::new()
    });
    let entries = games
        .into_iter()
        .filter(|g| g.installed)
        .map(|game| {
            let stats = services.history.play_stats(&game.id).unwrap_or_else(|err| {
                tracing::warn!(%err, game = %game.id, "cannot read play stats");
                PlayStats::default()
            });
            Entry { game, stats }
        })
        .collect();
    Library::new(entries)
}
