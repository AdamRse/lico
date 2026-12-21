//! Game launching wiring: launcher registry (native for now), real process runner, game
//! supervisor, and the Steam folders used by Proton and runner detection.
//! Must not hold business logic: it only assembles `launchers`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use anyhow::Result;
use launchers::{GameSupervisor, NativeLauncher, SystemRunner, runners};
use lico_core::model::SourceId;
use lico_core::services::{GameEvent, Launcher, Registry, SystemClock};

use crate::startup::Startup;

/// Steam folders to look at: `[sources.steam] path` first, then the usual places.
pub fn steam_roots(startup: &Startup) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = startup
        .config
        .source(SourceId::STEAM.as_str())
        .path
        .map(|p| startup.paths.expand(&p))
        .into_iter()
        .collect();
    if let Some(home) = &startup.paths.home {
        roots.extend(runners::default_steam_roots(home));
    }
    roots
}

/// The supervisor launching games for the console.
pub fn supervisor(startup: &Startup, events: Sender<GameEvent>) -> Result<GameSupervisor> {
    if let Err(err) = launchers::adopt_orphans() {
        tracing::warn!(%err, "games whose launcher exits early may look finished too soon");
    }
    let runner = Arc::new(SystemRunner {
        output: Some(startup.paths.cache.join("last-game.log")),
    });
    let mut registry: Registry<dyn Launcher> = Registry::new();
    registry.register(Arc::new(NativeLauncher {
        runner,
        prefixes: startup.paths.data.join("prefixes"),
        steam_root: runners::find_steam_root(&steam_roots(startup)),
    }))?;
    Ok(GameSupervisor::new(
        registry,
        startup.database.clone(),
        Arc::new(SystemClock),
        events,
        Duration::from_secs(startup.config.general.quit_game_timeout_s),
    ))
}

/// Wine/Proton builds offered by the store-less game editor.
pub fn detect_runners(startup: &Startup) -> Vec<lico_core::model::DetectedRunner> {
    let found = runners::detect(std::env::var_os("PATH").as_deref(), &steam_roots(startup));
    tracing::info!(count = found.len(), "Wine/Proton builds detected");
    found
}
