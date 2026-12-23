//! `HeroicLauncher`: runs an Epic, GOG or Amazon game with its store tool (legendary, gogdl,
//! nile) and Heroic's settings, Heroic itself not started. Windows games go through the Proton
//! (`proton run`, like Steam outside Steam) or Wine build chosen in Heroic. Epic games that may
//! run offline are started again with `--offline` when the online login fails.
//! The command is built by the pure `launch_spec`; following the game is the runner's job.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lico_core::model::{Game, LaunchSpec, SourceId};
use lico_core::services::{
    ExitStatus, Launcher, ProcessControl, ProcessRunner, RunningProcess, Sourced,
};
use lico_core::{CoreError, CoreResult};
use serde_json::Value;

use super::library::{ATTR_CAN_RUN_OFFLINE, ATTR_CONFIG, ATTR_PLATFORM};
use super::settings::{GameSettings, read_json};
use super::{Store, find_tool, shell_quote};
use crate::builds::BuildChoice;
use crate::proton::use_host_libraries;

/// Proton game-fix id used when Heroic knows none (generic fixes only).
const DEFAULT_UMU_ID: &str = "umu-0";

/// Launches the games of one Heroic store.
pub struct HeroicLauncher {
    pub store: Store,
    pub runner: Arc<dyn ProcessRunner>,
    /// Heroic installs whose bundled tools may be used (`heroic::default_installs`).
    pub installs: Vec<PathBuf>,
    /// `$PATH`, to find the tools and `gamemoderun`.
    pub path_var: Option<OsString>,
    /// Steam install folder, given to Proton (`STEAM_COMPAT_CLIENT_INSTALL_PATH`) if found.
    pub steam_root: Option<PathBuf>,
    /// The system's library given to Proton (`proton::host_xkbcommon`).
    pub host_xkbcommon: Option<PathBuf>,
    /// lico's own Proton builds, used instead of Heroic's `GE-Proton-latest`.
    pub builds: Option<Arc<dyn BuildChoice>>,
}

impl Sourced for HeroicLauncher {
    fn source(&self) -> SourceId {
        self.store.source()
    }
}

impl Launcher for HeroicLauncher {
    fn launch(&self, game: &Game) -> CoreResult<Box<dyn RunningProcess>> {
        let unsupported = |reason: String| CoreError::Unsupported {
            game: game.id.to_string(),
            reason,
        };
        if game.source != self.store.source() {
            return Err(unsupported(format!("not a `{}` game", self.store.source())));
        }
        let config_dir = PathBuf::from(
            game.attribute(ATTR_CONFIG)
                .ok_or_else(|| unsupported("unknown Heroic folder (rescan the library)".into()))?,
        );
        let tool = find_tool(
            self.store,
            &config_dir,
            &self.installs,
            self.path_var.as_deref(),
        )
        .ok_or_else(|| {
            unsupported(format!(
                "`{}` not found (is Heroic installed?)",
                self.store.tool()
            ))
        })?;
        let mut settings = GameSettings::load(&config_dir, &game.external_id);
        if let Some(script) = self.builds.as_ref().and_then(|b| b.script(game)) {
            settings.wine_version.bin = script.to_string_lossy().into_owned();
        }
        let gamemode = settings
            .use_game_mode
            .then(|| {
                self.path_var
                    .as_deref()
                    .and_then(|p| crate::runners::find_in_path(p, "gamemoderun"))
            })
            .flatten();
        let umu_id = umu_id(&config_dir, self.store, &game.external_id);
        let mut ctx = LaunchContext {
            tool: &tool,
            config_dir: &config_dir,
            settings: &settings,
            steam_root: self.steam_root.as_deref(),
            gamemode: gamemode.as_deref(),
            umu_id: &umu_id,
            offline: settings.offline_mode,
        };
        let mut spec = launch_spec(self.store, game, &ctx)?;
        use_host_libraries(&mut spec, self.host_xkbcommon.as_deref());
        prepare(game, &spec, &settings)?;
        let first = self.runner.spawn(&spec)?;
        let retry = self.store == Store::Epic
            && !ctx.offline
            && game.attribute(ATTR_CAN_RUN_OFFLINE) == Some("true");
        if !retry {
            return Ok(first);
        }
        ctx.offline = true;
        let mut offline = launch_spec(self.store, game, &ctx)?;
        use_host_libraries(&mut offline, self.host_xkbcommon.as_deref());
        Ok(Box::new(OfflineRetry::new(
            first,
            Arc::clone(&self.runner),
            offline,
        )))
    }
}

/// Checks the Wine/Proton build exists and creates the prefix folder (Windows games).
fn prepare(game: &Game, spec: &LaunchSpec, settings: &GameSettings) -> CoreResult<()> {
    if game.attribute(ATTR_PLATFORM) != Some("windows") {
        return Ok(());
    }
    let bin = Path::new(&settings.wine_version.bin);
    if !bin.is_file() {
        return Err(CoreError::Unsupported {
            game: game.id.to_string(),
            reason: format!(
                "the Wine/Proton build `{}` chosen in Heroic is missing ({})",
                settings.wine_version.name,
                bin.display()
            ),
        });
    }
    for key in ["WINEPREFIX", "STEAM_COMPAT_DATA_PATH"] {
        if let Some(dir) = spec.env.get(key) {
            std::fs::create_dir_all(dir).map_err(|e| {
                CoreError::backend(format!("cannot create the prefix folder {dir}"), e)
            })?;
        }
    }
    Ok(())
}

/// Proton's game-fix id Heroic found for the game (`store_cache/umu.json`), else generic.
fn umu_id(config_dir: &Path, store: Store, app: &str) -> String {
    read_json(&config_dir.join("store_cache/umu.json"))
        .ok()
        .and_then(|doc| {
            doc.get(format!("{}_{app}", store.runner()))
                .and_then(Value::as_str)
                .map(String::from)
        })
        .unwrap_or_else(|| DEFAULT_UMU_ID.into())
}

/// Everything `launch_spec` needs besides the game.
#[derive(Debug, Clone)]
pub struct LaunchContext<'a> {
    /// The store tool (legendary, gogdl, nile).
    pub tool: &'a Path,
    /// The Heroic folder the game belongs to.
    pub config_dir: &'a Path,
    pub settings: &'a GameSettings,
    pub steam_root: Option<&'a Path>,
    /// `gamemoderun`, when Heroic asks for it and it is installed.
    pub gamemode: Option<&'a Path>,
    pub umu_id: &'a str,
    /// Epic: start without logging in.
    pub offline: bool,
}

/// The store tool command for `game`. Pure (no file access).
pub fn launch_spec(store: Store, game: &Game, ctx: &LaunchContext) -> CoreResult<LaunchSpec> {
    let unsupported = |reason: String| CoreError::Unsupported {
        game: game.id.to_string(),
        reason,
    };
    let app = game.external_id.as_str();
    let s = ctx.settings;
    let mut spec = LaunchSpec::new(ctx.tool.to_string_lossy());
    let config = |rel: &str| ctx.config_dir.join(rel).to_string_lossy().into_owned();
    match store {
        Store::Epic => {
            spec.env.insert(
                "LEGENDARY_CONFIG_PATH".into(),
                config("legendaryConfig/legendary"),
            );
            spec = spec.arg("launch").arg(app).arg("--skip-version-check");
            if ctx.offline {
                spec = spec.arg("--offline");
            }
            if !s.language.trim().is_empty() {
                spec = spec.arg("--language").arg(s.language.trim());
            }
        }
        Store::Gog => {
            let install = game
                .install_dir
                .as_ref()
                .ok_or_else(|| unsupported("no install folder".into()))?;
            spec.env
                .insert("GOGDL_CONFIG_PATH".into(), config("gogdlConfig"));
            spec = spec
                .arg("--auth-config-path")
                .arg(config("gog_store/auth.json"))
                .arg("launch")
                .arg(install.to_string_lossy())
                .arg(app)
                .arg("--platform")
                .arg(game.attribute(ATTR_PLATFORM).unwrap_or("windows"));
        }
        Store::Amazon => {
            spec.env
                .insert("NILE_CONFIG_PATH".into(), config("nile_config"));
            spec = spec.arg("launch").arg(app);
        }
    }
    if store != Store::Amazon && !s.target_exe.trim().is_empty() {
        spec = spec.arg("--override-exe").arg(s.target_exe.trim());
    }

    let mut wrapper: Vec<String> = Vec::new();
    if let Some(gamemode) = ctx.gamemode {
        wrapper.push(shell_quote(&gamemode.to_string_lossy()));
    }
    for w in s.wrappers.iter().filter(|w| !w.exe.trim().is_empty()) {
        wrapper.push(shell_quote(w.exe.trim()));
        if !w.args.trim().is_empty() {
            // Already shell-like in Heroic; the tool splits the whole wrapper the same way.
            wrapper.push(w.args.trim().to_owned());
        }
    }
    if game.attribute(ATTR_PLATFORM) == Some("windows") {
        let prefix = s.wine_prefix.trim();
        if prefix.is_empty() {
            return Err(unsupported("no Wine prefix in Heroic's settings".into()));
        }
        let bin = s.wine_version.bin.trim();
        match s.wine_version.kind.as_str() {
            "proton" if !bin.is_empty() => {
                wrapper.push(shell_quote(bin));
                wrapper.push("run".into());
                spec = spec.arg("--no-wine");
                let env = &mut spec.env;
                env.insert("STEAM_COMPAT_DATA_PATH".into(), prefix.into());
                let client = ctx
                    .steam_root
                    .map_or_else(|| prefix.to_owned(), |p| p.to_string_lossy().into_owned());
                env.insert("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), client);
                if let Some(dir) = &game.install_dir {
                    env.insert(
                        "STEAM_COMPAT_INSTALL_PATH".into(),
                        dir.to_string_lossy().into_owned(),
                    );
                }
                // Proton's game fixes (bundled with GE-Proton) pick fixes by id and store.
                env.insert("UMU_ID".into(), ctx.umu_id.into());
                env.insert("GAMEID".into(), ctx.umu_id.into());
                env.insert("STORE".into(), store.fixes_store().into());
            }
            "wine" if !bin.is_empty() => {
                spec = spec.arg("--wine").arg(bin).arg("--wine-prefix").arg(prefix);
                spec.env.insert("WINEPREFIX".into(), prefix.into());
            }
            other => {
                return Err(unsupported(format!(
                    "the Wine/Proton build `{}` ({other}) cannot be used outside Heroic: \
                     choose a Wine or Proton build in Heroic",
                    s.wine_version.name
                )));
            }
        }
    }
    if !wrapper.is_empty() {
        spec = spec.arg("--wrapper").arg(wrapper.join(" "));
    }
    spec.env.extend(s.env());
    if store != Store::Amazon && !s.launcher_args.trim().is_empty() {
        let extra = lico_core::model::split_args(&s.launcher_args)
            .map_err(|e| unsupported(format!("game arguments in Heroic: {e}")))?;
        spec.args.extend(extra);
    }
    Ok(spec)
}

/// An Epic game started online, started again offline if the store tool fails (login).
struct OfflineRetry {
    current: Box<dyn RunningProcess>,
    retry: Option<(Arc<dyn ProcessRunner>, LaunchSpec)>,
    control: Arc<SwitchControl>,
}

impl OfflineRetry {
    fn new(
        first: Box<dyn RunningProcess>,
        runner: Arc<dyn ProcessRunner>,
        spec: LaunchSpec,
    ) -> Self {
        let control = Arc::new(SwitchControl {
            state: Mutex::new((first.control(), false)),
        });
        Self {
            current: first,
            retry: Some((runner, spec)),
            control,
        }
    }
}

impl RunningProcess for OfflineRetry {
    fn pid(&self) -> Option<u32> {
        self.current.pid()
    }

    fn wait(&mut self) -> CoreResult<ExitStatus> {
        loop {
            let status = self.current.wait()?;
            let stopped = self.control.state().1;
            let Some((runner, spec)) = (!status.success() && !stopped)
                .then(|| self.retry.take())
                .flatten()
            else {
                return Ok(status);
            };
            tracing::warn!(code = ?status.code, "Epic launch failed (offline?), retrying offline");
            let next = runner.spawn(&spec)?;
            let mut state = self.control.state();
            state.0 = next.control();
            if state.1 {
                // "Quit game" arrived while starting again.
                let _ = state.0.terminate();
            }
            drop(state);
            self.current = next;
        }
    }

    fn control(&self) -> Arc<dyn ProcessControl> {
        self.control.clone()
    }
}

/// Stops whichever attempt is running; after a stop, no new attempt is made.
struct SwitchControl {
    /// Control of the current attempt, and whether "quit game" was asked.
    state: Mutex<(Arc<dyn ProcessControl>, bool)>,
}

impl SwitchControl {
    fn state(&self) -> MutexGuard<'_, (Arc<dyn ProcessControl>, bool)> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ProcessControl for SwitchControl {
    fn terminate(&self) -> CoreResult<()> {
        let mut state = self.state();
        state.1 = true;
        state.0.terminate()
    }

    fn kill(&self) -> CoreResult<()> {
        let mut state = self.state();
        state.1 = true;
        state.0.kill()
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
