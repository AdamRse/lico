//! Console shell: creates the window, forwards input and game events to the UI thread, runs
//! `State::handle` and applies its effects through the services (launch, quit, power).
//! Events from other threads go through a channel; `invoke_pump` wakes the event loop (no polling).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use input::{InputEvent, InputService, Modifiers, RemoteCommand};
use lico_core::model::{GameArt, GameId, GameSync, SyncState, TagContext};
use lico_core::services::{
    Clock, FilterRepository, GameControl, GameEvent, GameRepository, NasControl, NasEvent,
    PlayHistory, PowerControl, SaveManager, SyncRepository, WindowStacking, set_label,
};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::art::ArtStore;
use crate::generated::ConsoleWindow;
use crate::library::{Entry, Library, Views};
use crate::overlay::{Placement, WindowOp};
use crate::state::{Effect, State, Zone};
use crate::view;

/// Second raise over a game: Steam puts its own window on top when it sees the Guide button
/// (its "Guide button focuses Steam" setting), shortly after lico raised itself.
const RERAISE_DELAY: Duration = Duration::from_millis(700);

/// How long a toast stays on screen.
const TOAST_DURATION: Duration = Duration::from_secs(5);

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
    Art(Vec<GameArt>),
    /// A game's NAS state changed.
    Nas(GameSync),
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
    listen_nas(&ui, &services, sender);

    let library = Library::with_views(
        load_entries(&services),
        views(&services, options.recent, true),
    );
    let mut state = State::new(library);
    state.dedicated_session = options.dedicated_session;
    state.nas = nas_states(&services);
    let shell = Rc::new(RefCell::new(Shell {
        recent: options.recent,
        ui: ui.as_weak(),
        state,
        services,
        input,
        events: receiver,
        toast_timer: Timer::default(),
        art: ArtStore::default(),
        placement: Rc::new(Cell::new(Placement::Normal)),
        raise_timer: Timer::default(),
        quitting: false,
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

/// NAS states known at start (`None` when the NAS thread does not run).
fn nas_states(services: &ConsoleServices) -> Option<BTreeMap<GameId, SyncState>> {
    services.nas.as_ref()?;
    let states = services.nas_states.sync_states().unwrap_or_else(|err| {
        tracing::warn!(%err, "cannot read the NAS states");
        Vec::new()
    });
    Some(states.into_iter().map(|s| (s.game, s.state)).collect())
}

/// Moves NAS state changes to the UI thread (the NAS thread calls the listener).
fn listen_nas(ui: &ConsoleWindow, services: &ConsoleServices, sender: Sender<UiEvent>) {
    let Some(nas) = &services.nas else {
        return;
    };
    let weak = ui.as_weak();
    nas.listen(Box::new(move |event| {
        if let NasEvent::State(sync) = event
            && sender.send(UiEvent::Nas(sync)).is_ok()
        {
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_pump());
        }
    }));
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
        let before = shell.grid_signature();
        for action in &actions {
            let effects = shell.state.handle(*action);
            shell.apply(effects);
        }
        let changed = before != shell.grid_signature();
        shell.render(changed);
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
        let before = shell.grid_signature();
        let effects = shell.state.click(zone, usize::try_from(index).unwrap_or(0));
        shell.apply(effects);
        let changed = before != shell.grid_signature();
        shell.render(changed);
    });
    let s = Rc::clone(shell);
    ui.on_panel_clicked(move |line| {
        let mut shell = s.borrow_mut();
        let before = shell.grid_signature();
        let effects = shell.state.click_panel(usize::try_from(line).ok());
        shell.apply(effects);
        let changed = before != shell.grid_signature();
        shell.render(changed);
    });
    let s = Rc::clone(shell);
    ui.on_setting_clicked(move || {
        let mut shell = s.borrow_mut();
        let effects = shell.state.click_setting();
        shell.apply(effects);
        shell.render(false);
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
    recent: Duration,
    ui: slint::Weak<ConsoleWindow>,
    state: State,
    services: ConsoleServices,
    input: InputService,
    events: Receiver<UiEvent>,
    toast_timer: Timer,
    art: ArtStore,
    /// Window placement relative to the running game (see `overlay`).
    placement: Rc<Cell<Placement>>,
    raise_timer: Timer,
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

    fn nav(&mut self, action: input::NavAction) {
        let before = self.grid_signature();
        let effects = self.state.handle(action);
        self.apply(effects);
        let changed = before != self.grid_signature();
        self.render(changed);
    }

    /// What the card and chip models show: when it changes, they are rebuilt.
    fn grid_signature(&self) -> (usize, Vec<usize>, usize) {
        let lib = &self.state.library;
        (lib.active_filter, lib.visible.clone(), lib.selected.len())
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
            InputEvent::GamepadConnected { name, battery, .. } => {
                tracing::info!(name, ?battery, "gamepad connected");
            }
            InputEvent::GamepadDisconnected { id } => tracing::info!(id, "gamepad disconnected"),
            InputEvent::BatteryChanged { .. } => {}
        }
    }

    fn on_game(&mut self, event: GameEvent) {
        if !matches!(event, GameEvent::Started(_)) {
            self.quitting = false;
        }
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
                Effect::QuitGame => match self.services.control.quit() {
                    Ok(()) => self.quitting = true,
                    Err(err) => self.toast(3, &err.to_string()),
                },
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
                Effect::SetSwitchMode(on) => match self.services.settings.set_dedicated_session(on)
                {
                    Ok(()) => tracing::info!(dedicated = on, "switch method saved"),
                    Err(err) => {
                        self.state.dedicated_session = !on;
                        self.toast(3, &err);
                    }
                },
                Effect::SaveSort(order) => {
                    if let Err(err) = self.services.filters.set_sort_order(order) {
                        tracing::warn!(%err, "cannot remember the sort order");
                    }
                }
                Effect::OpenVersions(game) => match self.services.saves.versions(&game) {
                    Ok(versions) => self.state.show_versions(versions),
                    Err(err) => self.toast(6, &err.to_string()),
                },
                Effect::Restore { game, version } => self.restore(&game, version),
                Effect::SetLabel { game, name, on } => {
                    match set_label(self.services.games.as_ref(), &game, &name, on) {
                        Ok(_) => tracing::info!(%game, name, on, "label changed"),
                        Err(err) => self.toast(3, &err.to_string()),
                    }
                    self.reload();
                }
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

    /// Puts a save version back, unless the game is running (it would overwrite it).
    fn restore(&mut self, id: &GameId, version: i64) {
        if self.state.running.as_ref() == Some(id) {
            self.toast(7, "");
            return;
        }
        let (Some(entry), Some(version)) = (
            self.state.library.position(id),
            self.state
                .versions
                .iter()
                .find(|v| v.id == version)
                .cloned(),
        ) else {
            return;
        };
        let game = self.state.library.entries[entry].game.clone();
        match self.services.saves.restore(&game, &version) {
            Ok(()) => {
                tracing::info!(game = %game.id, version = version.id, "save version restored");
                self.toast(5, "");
            }
            Err(err) => {
                tracing::warn!(game = %game.id, %err, "restore failed");
                self.toast(6, &err.to_string());
            }
        }
    }

    fn reload(&mut self) {
        let mut library = self.state.library.clone();
        let entries = load_entries(&self.services);
        library.reload(entries, views(&self.services, self.recent, false));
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
        self.place_window();
    }

    /// Raises the window once more after `RERAISE_DELAY` if the menu is still open over the game.
    fn reraise_later(&self, stacking: Arc<dyn WindowStacking>) {
        let placement = Rc::clone(&self.placement);
        self.raise_timer
            .start(TimerMode::SingleShot, RERAISE_DELAY, move || {
                if placement.get() == Placement::Raised
                    && let Err(err) = stacking.raise()
                {
                    tracing::warn!(%err, "cannot raise the window again");
                }
            });
    }

    /// Brings the window over the running game when the menu or a dialog opens, hides it when
    /// they close, shows it again when the game ends.
    fn place_window(&self) {
        let overlay = self.state.menu.is_some() || self.state.dialog.is_some() || self.quitting;
        let (placement, op) = self
            .placement
            .get()
            .update(self.state.running.is_some(), overlay);
        self.placement.set(placement);
        let (Some(op), Some(ui)) = (op, self.ui.upgrade()) else {
            return;
        };
        tracing::debug!(?op, "console window placement");
        if let Some(stacking) = &self.services.stacking {
            let asked = match op {
                WindowOp::Raise | WindowOp::Show => stacking.raise(),
                WindowOp::Hide => stacking.lower(),
            };
            match asked {
                Ok(()) => {
                    if op == WindowOp::Raise {
                        self.reraise_later(Arc::clone(stacking));
                    }
                    return;
                }
                Err(err) => tracing::warn!(%err, via = stacking.name(), "cannot move the window"),
            }
        }
        // Mapping the window again puts it on top (gamescope focuses the newest window).
        let show = || {
            ui.show()
                .map(|()| ui.window().set_fullscreen(self.fullscreen))
        };
        let result = match op {
            WindowOp::Raise => ui.hide().and_then(|()| show()),
            WindowOp::Hide => ui.hide(),
            WindowOp::Show => show(),
        };
        if let Err(err) = result {
            tracing::warn!(%err, ?op, "cannot move the console window");
        }
    }
}

/// Smart filters, sort order (only read at start: then the console keeps its own) and tag time.
fn views(services: &ConsoleServices, recent: Duration, with_sort: bool) -> Views {
    let smart = services.filters.smart_filters().unwrap_or_else(|err| {
        tracing::warn!(%err, "cannot read smart filters");
        Vec::new()
    });
    let sort = if with_sort {
        services.filters.sort_order().unwrap_or_else(|err| {
            tracing::warn!(%err, "cannot read the sort order");
            Default::default()
        })
    } else {
        Default::default()
    };
    Views {
        smart,
        sort,
        tags: TagContext {
            now: services.clock.now(),
            recent,
        },
    }
}

/// Reads installed games and their play stats (one query). Errors leave an empty library
/// (logged).
fn load_entries(services: &ConsoleServices) -> Vec<Entry> {
    let games = services.games.games().unwrap_or_else(|err| {
        tracing::error!(%err, "cannot read the library");
        Vec::new()
    });
    let mut stats = services.history.all_play_stats().unwrap_or_else(|err| {
        tracing::warn!(%err, "cannot read play stats");
        Default::default()
    });
    games
        .into_iter()
        .filter(|g| g.installed)
        .map(|game| {
            let stats = stats.remove(&game.id).unwrap_or_default();
            Entry { game, stats }
        })
        .collect()
}
