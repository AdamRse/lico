//! `NativeLauncher`: store-less games (source `native`) run directly, through Wine or through
//! Proton outside Steam. Builds the `LaunchSpec` from `NativeGame` settings (pure,
//! `launch_spec`), creates the default Wine/Proton prefix folder, then spawns.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lico_core::model::{Game, LaunchSpec, NativeGame, RunnerKind, SourceId};
use lico_core::services::{Launcher, ProcessRunner, RunningProcess, Sourced};
use lico_core::{CoreError, CoreResult};

use crate::proton::use_host_libraries;

/// Program used for Wine games without a chosen Wine build.
const DEFAULT_WINE: &str = "wine";

/// Launches store-less games.
pub struct NativeLauncher {
    pub runner: Arc<dyn ProcessRunner>,
    /// Folder of the default prefixes (`<data>/prefixes`), one sub-folder per game.
    pub prefixes: PathBuf,
    /// Steam install folder, given to Proton (`STEAM_COMPAT_CLIENT_INSTALL_PATH`) if found.
    pub steam_root: Option<PathBuf>,
    /// The system's library given to Proton (`proton::host_xkbcommon`).
    pub host_xkbcommon: Option<PathBuf>,
}

impl Sourced for NativeLauncher {
    fn source(&self) -> SourceId {
        SourceId::NATIVE
    }
}

impl Launcher for NativeLauncher {
    fn launch(&self, game: &Game) -> CoreResult<Box<dyn RunningProcess>> {
        let mut spec = launch_spec(game, &self.prefixes, self.steam_root.as_deref())?;
        use_host_libraries(&mut spec, self.host_xkbcommon.as_deref());
        for key in ["WINEPREFIX", "STEAM_COMPAT_DATA_PATH"] {
            if let Some(dir) = spec.env.get(key) {
                std::fs::create_dir_all(dir).map_err(|e| {
                    CoreError::backend(format!("cannot create the prefix folder {dir}"), e)
                })?;
            }
        }
        self.runner.spawn(&spec)
    }
}

/// The command for `game`: rules for each runner kind. Pure (no file access).
pub fn launch_spec(
    game: &Game,
    prefixes: &Path,
    steam_root: Option<&Path>,
) -> CoreResult<LaunchSpec> {
    let unsupported = |reason: String| CoreError::Unsupported {
        game: game.id.to_string(),
        reason,
    };
    if game.source != SourceId::NATIVE {
        return Err(unsupported(format!("not a `{}` game", SourceId::NATIVE)));
    }
    let native = NativeGame::from_game(game);
    let command = native.command.trim();
    if command.is_empty() {
        return Err(unsupported("no executable set".into()));
    }
    let args = native
        .arg_list()
        .map_err(|e| unsupported(format!("arguments: {e}")))?;
    let user_env = native
        .env_map()
        .map_err(|e| unsupported(format!("environment: {e}")))?;
    let prefix = || {
        native.prefix.clone().unwrap_or_else(|| {
            prefixes
                .join(&game.external_id)
                .to_string_lossy()
                .into_owned()
        })
    };

    let mut spec = match native.runner {
        RunnerKind::Native => LaunchSpec::new(command),
        RunnerKind::Wine => {
            let wine = native.runner_path.as_deref().unwrap_or(DEFAULT_WINE);
            let mut spec = LaunchSpec::new(wine).arg(command);
            spec.env.insert("WINEPREFIX".into(), prefix());
            spec
        }
        RunnerKind::Proton => {
            let path = native
                .runner_path
                .as_deref()
                .ok_or_else(|| unsupported("choose a Proton version".into()))?;
            // A Proton folder may be given instead of its `proton` script.
            let script = if path.ends_with("/proton") || path == "proton" {
                path.to_owned()
            } else {
                Path::new(path)
                    .join("proton")
                    .to_string_lossy()
                    .into_owned()
            };
            let mut spec = LaunchSpec::new(script).arg("run").arg(command);
            let data = prefix();
            let client =
                steam_root.map_or_else(|| data.clone(), |p| p.to_string_lossy().into_owned());
            spec.env.insert("STEAM_COMPAT_DATA_PATH".into(), data);
            spec.env
                .insert("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), client);
            spec
        }
    };
    spec.args.extend(args);
    // The user's variables win over lico's.
    spec.env.extend(user_env);
    spec.working_dir = native.working_dir.map(PathBuf::from).or_else(|| {
        Path::new(command)
            .parent()
            .filter(|p| p.is_absolute())
            .map(Path::to_path_buf)
    });
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::native::attr;

    fn game(pairs: &[(&str, &str)]) -> Game {
        let mut g = Game::new(SourceId::NATIVE, "my-game", "My game");
        for (k, v) in pairs {
            g.attributes.insert((*k).into(), (*v).into());
        }
        g
    }

    fn spec(pairs: &[(&str, &str)]) -> CoreResult<LaunchSpec> {
        launch_spec(
            &game(pairs),
            Path::new("/data/prefixes"),
            Some(Path::new("/steam")),
        )
    }

    #[test]
    fn native_runs_the_command_in_its_folder() {
        let s = spec(&[
            (attr::COMMAND, "/games/x/run.sh"),
            (attr::ARGS, "-w \"a b\""),
        ])
        .unwrap();
        assert_eq!(s.program, "/games/x/run.sh");
        assert_eq!(s.args, vec!["-w", "a b"]);
        assert_eq!(s.working_dir, Some(PathBuf::from("/games/x")));
        assert!(s.env.is_empty());
        let bare = spec(&[(attr::COMMAND, "sleep")]).unwrap();
        assert_eq!(bare.working_dir, None);
    }

    #[test]
    fn wine_uses_default_prefix_and_user_env_wins() {
        let s = spec(&[
            (attr::COMMAND, "C:/x/game.exe"),
            (attr::RUNNER, "wine"),
            (attr::ENV, "DXVK_HUD=fps WINEPREFIX=/mine"),
            (attr::WORKING_DIR, "/games/x"),
        ])
        .unwrap();
        assert_eq!(s.program, "wine");
        assert_eq!(s.args, vec!["C:/x/game.exe"]);
        assert_eq!(s.env["WINEPREFIX"], "/mine");
        assert_eq!(s.env["DXVK_HUD"], "fps");
        assert_eq!(s.working_dir, Some(PathBuf::from("/games/x")));
        let default = spec(&[(attr::COMMAND, "g.exe"), (attr::RUNNER, "wine")]).unwrap();
        assert_eq!(default.env["WINEPREFIX"], "/data/prefixes/my-game");
    }

    #[test]
    fn proton_runs_its_script_with_compat_paths() {
        let s = spec(&[
            (attr::COMMAND, "/games/x/game.exe"),
            (attr::ARGS, "-dx11"),
            (attr::RUNNER, "proton"),
            (attr::RUNNER_PATH, "/compat/GE-Proton10-34"),
            (attr::PREFIX, "/pfx"),
        ])
        .unwrap();
        assert_eq!(s.program, "/compat/GE-Proton10-34/proton");
        assert_eq!(s.args, vec!["run", "/games/x/game.exe", "-dx11"]);
        assert_eq!(s.env["STEAM_COMPAT_DATA_PATH"], "/pfx");
        assert_eq!(s.env["STEAM_COMPAT_CLIENT_INSTALL_PATH"], "/steam");
        let no_steam = launch_spec(
            &game(&[
                (attr::COMMAND, "g.exe"),
                (attr::RUNNER, "proton"),
                (attr::RUNNER_PATH, "/p/proton"),
            ]),
            Path::new("/data/prefixes"),
            None,
        )
        .unwrap();
        assert_eq!(no_steam.program, "/p/proton");
        assert_eq!(
            no_steam.env["STEAM_COMPAT_CLIENT_INSTALL_PATH"],
            "/data/prefixes/my-game"
        );
    }

    #[test]
    fn refuses_incomplete_settings() {
        assert!(spec(&[]).is_err());
        assert!(spec(&[(attr::COMMAND, "g.exe"), (attr::RUNNER, "proton")]).is_err());
        assert!(spec(&[(attr::COMMAND, "x"), (attr::ARGS, "\"open")]).is_err());
        let steam = Game::new(SourceId::STEAM, "1", "S");
        assert!(launch_spec(&steam, Path::new("/p"), None).is_err());
    }
}
