//! Startup wiring: resolves XDG paths, loads config and emulator profiles, picks the start mode.
//! Main types: `Startup`. Config problems are logged by `storage` and never stop lico.
//! Must not hold business logic: it only maps CLI/config values to core types.

use anyhow::{Context, Result};
use lico_core::model::Mode;
use storage::Paths;
use storage::config::{self, Config, EmulatorProfile, StartMode};

use crate::cli;

/// Everything loaded before the UI starts.
#[expect(dead_code, reason = "read by the UI shells (steps 09-10)")]
#[derive(Debug)]
pub struct Startup {
    pub paths: Paths,
    pub config: Config,
    pub emulators: Vec<EmulatorProfile>,
    pub mode: Mode,
}

/// Loads paths, config and profiles; only a missing home directory is fatal.
pub fn load(cli_mode: Option<cli::Mode>) -> Result<Startup> {
    let paths = Paths::from_env().context("cannot locate lico folders")?;
    let config = config::load_or_init(&paths.config_file()).config;
    let emulators = config::load_or_init_profiles(&paths.profiles_dir(&config.emulators)).profiles;
    let mode = start_mode(cli_mode, config.general.start_mode);
    tracing::info!(
        config = %paths.config.display(),
        data = %paths.data.display(),
        emulators = emulators.len(),
        ?mode,
        "configuration loaded"
    );
    Ok(Startup {
        paths,
        config,
        emulators,
        mode,
    })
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
