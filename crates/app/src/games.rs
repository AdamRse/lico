//! Game wiring: library scanners of the enabled stores and emulators (refresh at start), launcher registry,
//! real process runner (systemd scopes when available), game supervisor, and the Steam and
//! Heroic folders used by the stores, Proton and runner detection.
//! Must not hold business logic: it only assembles `launchers`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use anyhow::Result;
use launchers::builds::BuildChoice;
use launchers::heroic::{self, Store};
use launchers::install::InstallerParts;
use launchers::steam::{self, ProcFs};
use launchers::{
    EmulatorLauncher, EmulatorScanner, GameInstaller, GameSupervisor, HeroicLauncher,
    HeroicScanner, NativeLauncher, Scopes, SteamLauncher, SteamScanner, SystemRunner, proton,
    runners,
};
use lico_core::model::{DetectedRunner, SourceId};
use lico_core::services::{
    GameEvent, Launcher, LibraryScanner, Registry, SaveManager, SystemClock, refresh_library,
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

/// Config key of the Heroic stores (Epic, GOG, Amazon): `[sources.heroic]`.
pub const HEROIC: &str = "heroic";

/// Heroic folders to look at: `[sources.heroic] path` first, then the native and Flatpak ones.
pub fn heroic_dirs(startup: &Startup) -> Vec<PathBuf> {
    let custom = startup
        .config
        .source(HEROIC)
        .path
        .map(|p| startup.paths.expand(&p));
    heroic::default_config_dirs(custom, startup.paths.home.as_deref())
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
    if startup.config.source(HEROIC).enabled {
        for store in Store::ALL {
            let scanner = HeroicScanner {
                store,
                config_dirs: heroic_dirs(startup),
            };
            // Invariant: one scanner per store source, none registered before.
            let _ = registry.register(Arc::new(scanner));
        }
    }
    if enabled(&SourceId::EMULATOR) {
        let roms = EmulatorScanner {
            profiles: startup.profiles.clone(),
            home: startup.paths.home.clone(),
        };
        // Invariant: only one emulator scanner.
        let _ = registry.register(Arc::new(roms));
    }
    registry
}

/// Rescans the stores so the UI starts with an up-to-date library (failures are logged).
pub fn refresh(startup: &Startup, scanners: &Registry<dyn LibraryScanner>) {
    refresh_library(scanners, startup.database.as_ref());
}

fn detect_scopes() -> Option<Scopes> {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    Scopes::detect(std::env::var_os("PATH").as_deref(), runtime_dir.as_deref())
}

/// Default Wine/Proton prefixes of the store-less games.
fn prefixes_dir(startup: &Startup) -> PathBuf {
    startup.paths.data.join("prefixes")
}

/// What adds and installs store-less games; `None` in demo. `saves`: those of games installed again.
pub fn game_installer(
    startup: &Startup,
    saves: Arc<dyn SaveManager>,
) -> Option<Arc<GameInstaller>> {
    if startup.demo {
        return None;
    }
    let paths = startup.paths.clone();
    let games_dir = move || {
        let config = storage::config::load_or_init(&paths.config_file()).config;
        paths.expand(&config.nas.games_dir)
    };
    Some(Arc::new(GameInstaller::new(InstallerParts {
        runner: Arc::new(SystemRunner {
            output: Some(startup.paths.cache.join("last-install.log")),
            scopes: detect_scopes(),
        }),
        games: startup.database.clone(),
        archives: Arc::new(sync::ArchiveInstaller {
            games: startup.database.clone(),
            runner: Arc::new(sync::SystemRunner::default()),
        }),
        prefixes: prefixes_dir(startup),
        steam_root: runners::find_steam_root(&steam_roots(startup)),
        saves: Some(saves),
        home: startup.paths.home.clone(),
        logs: startup.paths.cache.clone(),
        games_dir: Box::new(games_dir),
    })))
}

/// The supervisor launching games for the console.
/// `builds`: lico's Proton builds for the Heroic games.
pub fn supervisor(
    startup: &Startup,
    events: Sender<GameEvent>,
    builds: Option<Arc<dyn BuildChoice>>,
) -> Result<GameSupervisor> {
    let scopes = detect_scopes();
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
    if startup.config.source(HEROIC).enabled {
        for store in Store::ALL {
            registry.register(Arc::new(HeroicLauncher {
                store,
                runner: runner.clone(),
                installs: heroic::default_installs(startup.paths.home.as_deref()),
                path_var: std::env::var_os("PATH"),
                steam_root: runners::find_steam_root(&steam_roots(startup)),
                host_xkbcommon: proton::host_xkbcommon(),
                builds: builds.clone(),
            }))?;
        }
    }
    if startup.config.source(SourceId::EMULATOR.as_str()).enabled {
        registry.register(Arc::new(EmulatorLauncher {
            runner: runner.clone(),
            profiles: startup.profiles.clone(),
            home: startup.paths.home.clone(),
        }))?;
    }
    registry.register(Arc::new(NativeLauncher {
        runner,
        prefixes: prefixes_dir(startup),
        steam_root: runners::find_steam_root(&steam_roots(startup)),
        host_xkbcommon: proton::host_xkbcommon(),
    }))?;
    Ok(GameSupervisor::new(
        registry,
        startup.database.clone(),
        Arc::new(SystemClock),
        events,
        Duration::from_secs(startup.config.general.quit_game_timeout_s),
    ))
}

/// How an emulator profile's program is installed (system `PATH` or Flatpak).
pub fn install_check(startup: &Startup) -> ui_desktop::InstallCheck {
    let path_var = std::env::var_os("PATH");
    let home = startup.paths.home.clone();
    Arc::new(move |profile| {
        launchers::emulator::detect_install(profile, path_var.as_deref(), home.as_deref())
    })
}

/// Folder of the emulators fetched from the NAS.
pub fn apps_dir(startup: &Startup) -> PathBuf {
    startup.paths.data.join("emulators")
}

/// Finds the program of an emulator fetched from the NAS.
pub fn own_program(startup: &Startup) -> ui_desktop::OwnProgram {
    let dir = apps_dir(startup);
    Arc::new(move |profile| sync::app_program(&dir, profile))
}

/// Finds the Wine/Proton builds of this PC, each time it is called.
pub fn runners_finder(startup: &Startup) -> impl Fn() -> Vec<DetectedRunner> + Send + Sync + use<> {
    let roots = steam_roots(startup);
    let own = crate::proton::builds_dir(startup);
    move || runners::detect(std::env::var_os("PATH").as_deref(), &roots, Some(&own))
}

/// Wine/Proton builds offered by the store-less game editor.
pub fn detect_runners(startup: &Startup) -> Vec<DetectedRunner> {
    let found = runners_finder(startup)();
    tracing::info!(count = found.len(), "Wine/Proton builds detected");
    found
}
