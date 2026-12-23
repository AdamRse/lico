//! Tests of `HeroicLauncher`: command lines per store, Proton/Wine settings, offline retry.

use std::collections::BTreeMap;

use lico_core::testing::RecordingRunner;

use super::*;
use crate::heroic::fixtures::heroic_tree;
use crate::heroic::library::HeroicScanner;
use crate::heroic::settings::{EnvOption, WineVersion, WrapperOption};
use lico_core::services::LibraryScanner;

fn game(store: Store, app: &str, platform: &str) -> Game {
    let mut g = Game::new(store.source(), app, "A Game");
    g.install_dir = Some("/games/A Game".into());
    g.attributes.insert(ATTR_PLATFORM.into(), platform.into());
    g
}

fn proton_settings() -> GameSettings {
    GameSettings {
        wine_version: WineVersion {
            bin: "/tools/GE Proton/proton".into(),
            name: "GE-Proton".into(),
            kind: "proton".into(),
        },
        wine_prefix: "/prefixes/A Game".into(),
        ..GameSettings::default()
    }
}

fn ctx<'a>(settings: &'a GameSettings, tool: &'a Path) -> LaunchContext<'a> {
    LaunchContext {
        tool,
        config_dir: Path::new("/heroic"),
        settings,
        steam_root: Some(Path::new("/steam")),
        gamemode: None,
        umu_id: "umu-0",
        offline: false,
    }
}

fn env(spec: &LaunchSpec, key: &str) -> Option<String> {
    spec.env.get(key).cloned()
}

#[test]
fn epic_windows_game_runs_through_proton() {
    let mut settings = proton_settings();
    settings.language = "fr".into();
    settings.wrappers = vec![WrapperOption {
        exe: "/usr/bin/mango hud".into(),
        args: "--dlsym".into(),
    }];
    settings.environment = vec![EnvOption {
        key: "PROTON_NO_FSYNC".into(),
        value: "0".into(),
    }];
    settings.enable_fsync = false;
    let mut c = ctx(&settings, Path::new("/bin/legendary"));
    c.gamemode = Some(Path::new("/usr/bin/gamemoderun"));
    let spec = launch_spec(Store::Epic, &game(Store::Epic, "abc", "windows"), &c).unwrap();
    assert_eq!(spec.program, "/bin/legendary");
    assert_eq!(
        spec.args,
        [
            "launch",
            "abc",
            "--skip-version-check",
            "--language",
            "fr",
            "--no-wine",
            "--wrapper",
            "/usr/bin/gamemoderun '/usr/bin/mango hud' --dlsym '/tools/GE Proton/proton' run",
        ]
    );
    assert_eq!(
        env(&spec, "LEGENDARY_CONFIG_PATH").as_deref(),
        Some("/heroic/legendaryConfig/legendary")
    );
    assert_eq!(
        env(&spec, "STEAM_COMPAT_DATA_PATH").as_deref(),
        Some("/prefixes/A Game")
    );
    assert_eq!(
        env(&spec, "STEAM_COMPAT_CLIENT_INSTALL_PATH").as_deref(),
        Some("/steam")
    );
    assert_eq!(
        env(&spec, "STEAM_COMPAT_INSTALL_PATH").as_deref(),
        Some("/games/A Game")
    );
    assert_eq!(env(&spec, "STORE").as_deref(), Some("egs"));
    assert_eq!(env(&spec, "UMU_ID").as_deref(), Some("umu-0"));
    assert_eq!(
        env(&spec, "PROTON_NO_FSYNC").as_deref(),
        Some("0"),
        "the user's variables win"
    );
    assert_eq!(env(&spec, "WINEPREFIX"), None);

    c.offline = true;
    let spec = launch_spec(Store::Epic, &game(Store::Epic, "abc", "windows"), &c).unwrap();
    assert_eq!(
        spec.args[..4],
        ["launch", "abc", "--skip-version-check", "--offline"]
    );
}

#[test]
fn gog_games_native_and_with_wine() {
    let settings = GameSettings {
        target_exe: "/games/A Game/alt.exe".into(),
        launcher_args: "-windowed \"two words\"".into(),
        ..proton_settings()
    };
    let tool = Path::new("/bin/gogdl");
    let linux = launch_spec(
        Store::Gog,
        &game(Store::Gog, "12", "linux"),
        &ctx(&settings, tool),
    )
    .unwrap();
    assert_eq!(
        linux.args,
        [
            "--auth-config-path",
            "/heroic/gog_store/auth.json",
            "launch",
            "/games/A Game",
            "12",
            "--platform",
            "linux",
            "--override-exe",
            "/games/A Game/alt.exe",
            "-windowed",
            "two words",
        ]
    );
    assert_eq!(
        env(&linux, "STEAM_COMPAT_DATA_PATH"),
        None,
        "no Proton for Linux games"
    );
    assert_eq!(
        env(&linux, "GOGDL_CONFIG_PATH").as_deref(),
        Some("/heroic/gogdlConfig")
    );

    let wine = GameSettings {
        wine_version: WineVersion {
            bin: "/usr/bin/wine".into(),
            name: "Wine".into(),
            kind: "wine".into(),
        },
        ..proton_settings()
    };
    let spec = launch_spec(
        Store::Gog,
        &game(Store::Gog, "12", "windows"),
        &ctx(&wine, tool),
    )
    .unwrap();
    assert!(
        spec.args.ends_with(
            &[
                "--wine",
                "/usr/bin/wine",
                "--wine-prefix",
                "/prefixes/A Game"
            ]
            .map(String::from)
        )
    );
    assert_eq!(
        env(&spec, "WINEPREFIX").as_deref(),
        Some("/prefixes/A Game")
    );
    assert!(!spec.args.contains(&"--wrapper".to_owned()));
}

#[test]
fn amazon_game_command() {
    let settings = proton_settings();
    let spec = launch_spec(
        Store::Amazon,
        &game(Store::Amazon, "amzn1.x", "windows"),
        &ctx(&settings, Path::new("/bin/nile")),
    )
    .unwrap();
    assert_eq!(spec.args[..3], ["launch", "amzn1.x", "--no-wine"]);
    assert_eq!(
        env(&spec, "NILE_CONFIG_PATH").as_deref(),
        Some("/heroic/nile_config")
    );
    assert_eq!(env(&spec, "STORE").as_deref(), Some("amazon"));
}

#[test]
fn unusable_settings_are_refused() {
    let tool = Path::new("/bin/legendary");
    let g = game(Store::Epic, "abc", "windows");
    let no_prefix = GameSettings {
        wine_prefix: " ".into(),
        ..proton_settings()
    };
    let crossover = GameSettings {
        wine_version: WineVersion {
            bin: "/x".into(),
            name: "CrossOver".into(),
            kind: "crossover".into(),
        },
        ..proton_settings()
    };
    let bad_args = GameSettings {
        launcher_args: "\"open".into(),
        ..proton_settings()
    };
    for settings in [no_prefix, crossover, bad_args] {
        assert!(matches!(
            launch_spec(Store::Epic, &g, &ctx(&settings, tool)),
            Err(CoreError::Unsupported { .. })
        ));
    }
}

/// A Heroic folder, its scanned games, a fake `legendary`/`gogdl` and a Proton build.
struct Setup {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    installs: Vec<PathBuf>,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let root = heroic_tree(tmp.path());
    let install = tmp.path().join("opt/Heroic");
    let tools = install.join(super::super::TOOLS_DIR);
    std::fs::create_dir_all(&tools).unwrap();
    for t in ["legendary", "gogdl", "nile"] {
        std::fs::write(tools.join(t), "").unwrap();
    }
    // Proton build named in the fixture settings, made to exist under the temp folder.
    let proton = tmp.path().join("proton");
    std::fs::write(&proton, "").unwrap();
    for file in [
        "config.json",
        "GamesConfig/8a0173bbe3ac48ac903f5bc7277e7b4e.json",
    ] {
        let path = root.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text
            .replace(
                "/heroic/tools/proton/GE-Proton-latest/proton",
                &proton.to_string_lossy(),
            )
            .replace(
                "/games/Prefixes",
                &tmp.path().join("Prefixes").to_string_lossy(),
            );
        std::fs::write(path, text).unwrap();
    }
    Setup {
        root,
        installs: vec![install],
        _tmp: tmp,
    }
}

fn scanned(setup: &Setup, store: Store, app: &str) -> Game {
    HeroicScanner {
        store,
        config_dirs: vec![setup.root.clone()],
    }
    .scan()
    .unwrap()
    .into_iter()
    .find(|g| g.external_id == app)
    .unwrap()
}

fn launcher(setup: &Setup, store: Store, runner: Arc<RecordingRunner>) -> HeroicLauncher {
    HeroicLauncher {
        store,
        runner,
        installs: setup.installs.clone(),
        path_var: None,
        steam_root: None,
        host_xkbcommon: Some("/lib/xkb.so".into()),
        builds: None,
    }
}

const ALBA: &str = "8a0173bbe3ac48ac903f5bc7277e7b4e";

#[test]
fn launches_a_scanned_game_and_creates_its_prefix() {
    let setup = setup();
    let runner = Arc::new(RecordingRunner::exiting(0));
    let alba = scanned(&setup, Store::Epic, ALBA);
    let mut p = launcher(&setup, Store::Epic, runner.clone())
        .launch(&alba)
        .unwrap();
    assert_eq!(p.wait().unwrap().code, Some(0));
    let spawned = runner.spawned();
    assert_eq!(spawned.len(), 1, "no retry after a success");
    assert!(spawned[0].program.ends_with("/legendary"));
    let prefix = env(&spawned[0], "STEAM_COMPAT_DATA_PATH").unwrap();
    assert!(Path::new(&prefix).is_dir());
    assert!(prefix.ends_with("Prefixes/Alba - A Wildlife Adventure"));
    assert_eq!(env(&spawned[0], "DXVK_HUD").as_deref(), Some("fps"));
    // `useGameMode` is set but `gamemoderun` is not installed (no PATH): no wrapper for it.
    let wrapper = &spawned[0].args[spawned[0].args.len() - 1];
    assert!(
        wrapper.starts_with("/usr/bin/mangohud --dlsym "),
        "{wrapper}"
    );
}

#[test]
fn licos_own_proton_build_replaces_heroics() {
    struct Own(PathBuf);
    impl BuildChoice for Own {
        fn script(&self, _: &Game) -> Option<PathBuf> {
            Some(self.0.clone())
        }
    }
    let setup = setup();
    let own = setup.root.join("own build/proton");
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(&own, "").unwrap();
    let runner = Arc::new(RecordingRunner::exiting(0));
    let epic = HeroicLauncher {
        builds: Some(Arc::new(Own(own.clone()))),
        ..launcher(&setup, Store::Epic, runner.clone())
    };
    epic.launch(&scanned(&setup, Store::Epic, ALBA)).unwrap();
    let wrapper = runner.spawned()[0].args.last().cloned().unwrap();
    let wanted = format!("--dlsym '{}' run", own.display());
    assert!(wrapper.ends_with(&wanted), "{wrapper}");
}

#[test]
fn failed_online_epic_launch_is_retried_offline_once() {
    let setup = setup();
    let runner = Arc::new(RecordingRunner::exiting(1));
    let alba = scanned(&setup, Store::Epic, ALBA);
    let mut p = launcher(&setup, Store::Epic, runner.clone())
        .launch(&alba)
        .unwrap();
    assert_eq!(p.wait().unwrap().code, Some(1));
    let spawned = runner.spawned();
    assert_eq!(spawned.len(), 2);
    assert!(!spawned[0].args.contains(&"--offline".to_owned()));
    assert!(spawned[1].args.contains(&"--offline".to_owned()));
    for spec in &spawned {
        assert_eq!(env(spec, "LD_PRELOAD").as_deref(), Some("/lib/xkb.so"));
    }
}

#[test]
fn quitting_stops_the_attempt_and_prevents_the_retry() {
    let setup = setup();
    let runner = Arc::new(RecordingRunner::blocking());
    let alba = scanned(&setup, Store::Epic, ALBA);
    let mut p = launcher(&setup, Store::Epic, runner.clone())
        .launch(&alba)
        .unwrap();
    p.control().terminate().unwrap();
    assert_eq!(p.wait().unwrap().code, None);
    assert_eq!(runner.spawned().len(), 1);
    assert!(runner.control(0).unwrap().terminated());
}

#[test]
fn games_that_need_epic_online_are_not_retried() {
    let setup = setup();
    let runner = Arc::new(RecordingRunner::exiting(1));
    let mut alba = scanned(&setup, Store::Epic, ALBA);
    alba.attributes
        .insert(ATTR_CAN_RUN_OFFLINE.into(), "false".into());
    let mut p = launcher(&setup, Store::Epic, runner.clone())
        .launch(&alba)
        .unwrap();
    assert_eq!(p.wait().unwrap().code, Some(1));
    assert_eq!(runner.spawned().len(), 1);
}

#[test]
fn gog_linux_game_and_umu_id_from_heroic() {
    let setup = setup();
    let runner = Arc::new(RecordingRunner::exiting(0));
    let gog = launcher(&setup, Store::Gog, runner.clone());
    let desperados = scanned(&setup, Store::Gog, "1207658926");
    gog.launch(&desperados).unwrap().wait().unwrap();
    let ixion = scanned(&setup, Store::Gog, "2014295976");
    gog.launch(&ixion).unwrap().wait().unwrap();
    let spawned = runner.spawned();
    assert!(spawned[0].args.contains(&"linux".to_owned()));
    assert_eq!(env(&spawned[1], "UMU_ID").as_deref(), Some("umu-1004640"));
}

#[test]
fn launch_errors_are_explained() {
    let setup = setup();
    let runner = Arc::new(RecordingRunner::exiting(0));
    let epic = launcher(&setup, Store::Epic, runner.clone());
    // Wrong source, unknown Heroic folder, tool not found, Proton build missing.
    let steam = Game::new(SourceId::STEAM, "620", "Portal 2");
    assert!(epic.launch(&steam).is_err());
    let mut alba = scanned(&setup, Store::Epic, ALBA);
    let mut no_dir = alba.clone();
    no_dir.attributes = BTreeMap::new();
    assert!(epic.launch(&no_dir).is_err());
    let no_tools = HeroicLauncher {
        installs: vec![],
        ..launcher(&setup, Store::Epic, runner.clone())
    };
    assert!(no_tools.launch(&alba).is_err());
    std::fs::write(
        setup.root.join("GamesConfig/old.json"),
        r#"{"old": {"wineVersion": {"bin": "/gone/proton", "name": "Old-Proton", "type": "proton"}}}"#,
    )
    .unwrap();
    alba.external_id = "old".into();
    let err = epic.launch(&alba).err().unwrap().to_string();
    assert!(err.contains("Old-Proton"), "{err}");
    assert!(runner.spawned().is_empty());
}
