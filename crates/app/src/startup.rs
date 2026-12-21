//! Startup wiring: resolves XDG paths, loads config and emulator profiles, claims the single
//! instance, opens the database, picks the start mode and starts gamepad input in console mode.
//! Main types: `Startup`. Config problems are logged and never stop lico;
//! a database that cannot be opened (or is from a newer lico) does.
//! Must not hold business logic: it only maps CLI/config values to core types.

use anyhow::{Context, Result};
use input::ipc::IpcServer;
use input::{InputEvent, InputService};
use lico_core::model::Mode;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use lico_core::model::EmulatorProfile;
use storage::config::{self, Config, StartMode};
use storage::{Database, Paths};

use crate::cli;
use crate::demo;
use crate::instance::{self, Instance};

/// Everything loaded before the UI starts.
#[derive(Debug)]
pub struct Startup {
    pub paths: Paths,
    pub config: Config,
    #[expect(dead_code, reason = "used by the emulator launcher (step 14)")]
    pub emulators: Vec<EmulatorProfile>,
    pub database: Arc<Database>,
    pub mode: Mode,
    /// Demo run: fake games in memory, the stores are not scanned.
    pub demo: bool,
    /// Input and remote-command events for the UI.
    pub events: Receiver<InputEvent>,
    /// Gamepad/keyboard mapping; started in console mode only.
    pub input: Option<InputService>,
    /// Keeps the single-instance socket alive.
    pub ipc: Option<IpcServer>,
}

/// Loads everything; `None` when another lico is already running (it was asked to show itself).
/// `demo` uses an in-memory database seeded with fake games instead of the user's one.
pub fn load(cli_mode: Option<cli::Mode>, demo: bool) -> Result<Option<Startup>> {
    let paths = Paths::from_env().context("cannot locate lico folders")?;
    let config = config::load_or_init(&paths.config_file()).config;
    let (sender, events) = mpsc::channel();
    let ipc = match instance::claim(sender.clone())? {
        Instance::Primary(server) => server,
        Instance::AlreadyRunning => return Ok(None),
    };
    let emulators = config::load_or_init_profiles(&paths.profiles_dir(&config.emulators)).profiles;
    let database = if demo {
        let db = Database::open_in_memory().context("cannot create the demo database")?;
        demo::seed(&db).context("cannot fill the demo database")?;
        db
    } else {
        let db_file = paths.database_file();
        Database::open(&db_file)
            .with_context(|| format!("cannot open the database {}", db_file.display()))?
    };
    let mode = start_mode(cli_mode, config.general.start_mode);
    let input = (mode == Mode::Console).then(|| InputService::start(&config.input, sender));
    tracing::info!(
        config = %paths.config.display(),
        data = %paths.data.display(),
        emulators = emulators.len(),
        ?mode,
        "configuration loaded"
    );
    Ok(Some(Startup {
        paths,
        config,
        emulators,
        database: Arc::new(database),
        mode,
        demo,
        events,
        input,
        ipc,
    }))
}

/// `--mode` wins over the `start_mode` setting.
fn start_mode(cli_mode: Option<cli::Mode>, setting: StartMode) -> Mode {
    match (cli_mode, setting) {
        (Some(cli::Mode::Console), _) | (None, StartMode::Console) => Mode::Console,
        (Some(cli::Mode::Desktop), _) | (None, StartMode::Desktop) => Mode::Desktop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_mode_wins_over_setting() {
        assert_eq!(
            start_mode(Some(cli::Mode::Console), StartMode::Desktop),
            Mode::Console
        );
        assert_eq!(
            start_mode(Some(cli::Mode::Desktop), StartMode::Console),
            Mode::Desktop
        );
    }

    #[test]
    fn setting_used_without_cli_mode() {
        assert_eq!(start_mode(None, StartMode::Console), Mode::Console);
        assert_eq!(start_mode(None, StartMode::Desktop), Mode::Desktop);
    }
}
