//! Background helper (`lico --background`): a lico without window, started at login, showing the
//! icon next to the clock (`tray`) and starting console mode on the gamepad combo while lico is
//! closed. `apply` puts changed settings into effect (login entry, helper restarted).
//! Every thread sleeps until something happens. Must not load the library, nor open a window.

mod tray;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use anyhow::{Context, Result};
use input::{InputError, InputEvent, NavAction, RemoteCommand, ipc};
use session::SystemProbe;
use session::autostart::{Lifetime, spawn_detached, write_entry};
use storage::Paths;
use storage::config::{self, Background};

use crate::instance::{self, Instance};
use tray::Tray;

/// Name shown by `ps`: `pkill -x lico` (emergency help of the README) must not kill the helper.
const PROCESS_NAME: &str = "lico-background";

/// What wakes the helper.
enum Msg {
    /// Open the lico window (icon). Holds the click's activation token.
    Open(Option<String>),
    /// Switch to console mode (icon). Same.
    Console(Option<String>),
    /// The gamepad combo was held.
    Combo,
    /// "Quit" of the icon.
    Quit,
    /// Another helper takes over, or the settings turned everything off.
    Stop,
}

/// Puts `settings` into effect now and for the next logins.
pub fn apply(settings: &Background) -> Result<()> {
    let program = program()?;
    let entry = settings.needed().then_some(program.as_path());
    write_entry(&autostart_dir()?, entry).context("cannot change the login entry")?;
    if let Some(path) = ipc::background_path() {
        match ipc::send(&path, RemoteCommand::Stop) {
            Ok(()) | Err(InputError::NotRunning) => {}
            Err(err) => tracing::warn!(%err, "cannot stop the background helper"),
        }
    }
    if settings.needed() {
        spawn_detached(
            &program,
            &["--background", "--replace"],
            Lifetime::DesktopSession,
            None,
        )
        .context("cannot start the background helper")?;
    }
    tracing::info!(?settings, "background settings applied");
    Ok(())
}

/// `lico --background`: runs until told to stop.
pub fn run(replace: bool) -> Result<()> {
    let _ = std::fs::write("/proc/self/comm", PROCESS_NAME);
    let paths = Paths::from_env().context("cannot locate lico folders")?;
    let (input_tx, input_rx) = mpsc::channel();
    let ipc = match instance::claim_background(input_tx.clone(), replace)? {
        Instance::Primary(ipc) => ipc,
        Instance::AlreadyRunning => return Ok(()),
    };
    // Read once we are alone: the previous helper was stopped because the settings changed.
    let config = config::load_or_init(&paths.config_file()).config;
    let settings = config.background;
    if !settings.needed() {
        tracing::info!("nothing to do in the background");
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    let mut combo = false;
    if settings.gamepad_start {
        match input::launch::listen(
            &settings.gamepad_buttons,
            Duration::from_millis(settings.gamepad_hold_ms),
            input_tx,
            input::guide::default_dev_dir().into(),
        ) {
            Ok(()) => combo = true,
            Err(err) => tracing::error!(%err, "the gamepad cannot start console mode"),
        }
    }
    let messages = tx.clone();
    std::thread::Builder::new()
        .name("lico-bg-input".into())
        .spawn(move || forward(&input_rx, &messages))?;
    let mut icon = settings
        .start_at_login
        .then(|| Tray::show(&config.general.language, tx))
        .flatten();
    if icon.is_none() && !combo {
        anyhow::bail!("neither the icon nor the gamepad combo could be started");
    }
    tracing::info!(icon = icon.is_some(), combo, "running in the background");
    let program = program()?;
    while let Ok(msg) = rx.recv() {
        match msg {
            Msg::Open(token) => start(&program, "desktop", token.as_deref()),
            Msg::Console(token) => start(&program, "console", token.as_deref()),
            Msg::Combo => combo_held(&program),
            Msg::Quit => {
                if let Some(icon) = icon.take() {
                    icon.hide();
                }
                // The gamepad must still work once lico is closed.
                if !combo {
                    break;
                }
            }
            Msg::Stop => break,
        }
    }
    drop(ipc);
    Ok(())
}

/// Input events and commands of the socket → messages of the helper.
fn forward(events: &mpsc::Receiver<InputEvent>, messages: &Sender<Msg>) {
    while let Ok(event) = events.recv() {
        let msg = match event {
            InputEvent::Action {
                action: NavAction::EmergencyExit,
                ..
            } => Msg::Combo,
            InputEvent::Remote(RemoteCommand::Stop) => Msg::Stop,
            _ => continue,
        };
        if messages.send(msg).is_err() {
            return;
        }
    }
}

/// Asks the running lico to switch (a console ignores it), or starts one.
fn combo_held(program: &Path) {
    if !session::lock::unlocked(&SystemProbe, &session::detect(&SystemProbe)) {
        tracing::warn!("gamepad combo ignored: the session is locked or not in front");
        return;
    }
    let sent = ipc::socket_path().map(|path| ipc::send(&path, RemoteCommand::GamepadConsole));
    match sent {
        Some(Ok(())) => {}
        None | Some(Err(InputError::NotRunning)) => start(program, "console", None),
        Some(Err(err)) => tracing::error!(%err, "the running lico cannot switch"),
    }
}

/// A lico already running is woken up by the new one, which then ends.
fn start(program: &Path, mode: &str, activation: Option<&str>) {
    tracing::info!(mode, "starting lico");
    if let Err(err) = spawn_detached(program, &["--mode", mode], Lifetime::Own, activation) {
        tracing::error!(%err, "cannot start lico");
    }
}

/// This binary. After an upgrade the kernel names the old file `<path> (deleted)`.
fn program() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("cannot locate the lico program")?;
    Ok(match exe.to_string_lossy().strip_suffix(" (deleted)") {
        Some(path) => path.into(),
        None => exe,
    })
}

/// `$XDG_CONFIG_HOME/autostart`.
fn autostart_dir() -> Result<PathBuf> {
    let paths = Paths::from_env().context("cannot locate lico folders")?;
    let root = paths.config.parent().context("no config folder")?;
    Ok(root.join("autostart"))
}
