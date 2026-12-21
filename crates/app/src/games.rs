//! Game wiring: library scanners of the enabled stores (refresh at start), launcher registry,
//! real process runner, game supervisor, and the Steam folders used by Steam, Proton and
//! runner detection.
//! Must not hold business logic: it only assembles `launchers`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use anyhow::Result;
use launchers::steam::{self, ProcFs};
use launchers::{
    GameSupervisor, NativeLauncher, Scopes, SteamLauncher, SteamScanner, SystemRunner, runners,
};
use lico_core::model::SourceId;
use lico_core::services::{
    GameEvent, Launcher, LibraryScanner, Registry, SystemClock, refresh_library,
};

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

/// Scanners of the enabled stores; none in demo mode (the demo library is fake).
pub fn scanners(startup: &Startup) -> Registry<dyn LibraryScanner> {
    let mut registry: Registry<dyn LibraryScanner> = Registry::new();
    if startup.demo {
        return registry;
    }
    let enabled = |source: &SourceId| startup.config.source(source.as_str()).enabled;
    if enabled(&SourceId::STEAM) {
        let steam = SteamScanner {
            roots: steam_roots(startup),
        };
        // Invariant: the registry is empty, a first registration cannot clash.
        let _ = registry.register(Arc::new(steam));
    }
    registry
}

/// Rescans the stores so the UI starts with an up-to-date library (failures are logged).
pub fn refresh(startup: &Startup, scanners: &Registry<dyn LibraryScanner>) {
    refresh_library(scanners, startup.database.as_ref());
}

/// The supervisor launching games for the console.
pub fn supervisor(startup: &Startup, events: Sender<GameEvent>) -> Result<GameSupervisor> {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let scopes = Scopes::detect(std::env::var_os("PATH").as_deref(), runtime_dir.as_deref());
    if scopes.is_some() {
        tracing::info!("games run in systemd scopes");
    } else {
        tracing::warn!("no systemd user session: games are followed by process group only");
        if let Err(err) = launchers::adopt_orphans() {
            tracing::warn!(%err, "games whose launcher exits early may look finished too soon");
        }
    }
    let runner = Arc::new(SystemRunner {
        output: Some(startup.paths.cache.join("last-game.log")),
        scopes: scopes.clone(),
    });
    let mut registry: Registry<dyn Launcher> = Registry::new();
    if startup.config.source(SourceId::STEAM.as_str()).enabled {
        registry.register(Arc::new(SteamLauncher {
            // When lico starts Steam itself, Steam's (very chatty) output is not kept.
            runner: Arc::new(SystemRunner::default()),
            procs: Arc::new(ProcFs),
            command: steam::steam_command(
                std::env::var_os("PATH").as_deref(),
                startup.paths.home.as_deref(),
            ),
            start_timeout: Duration::from_secs(startup.config.general.game_start_timeout_s),
            poll_interval: steam::launch::DEFAULT_POLL_INTERVAL,
        }))?;
    }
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
