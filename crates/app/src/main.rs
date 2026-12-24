//! Binary `lico`: entry point. Parses the CLI, initialises logging and wires services together.
//! Must not contain business logic: it only assembles crates.

mod art;
mod askpass;
mod background;
mod cli;
mod demo;
mod gamepad;
mod games;
mod instance;
mod logging;
mod modes;
mod nas;
mod picker;
mod proton;
mod saves;
mod settings;
mod setup;
mod sound;
mod startup;

use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc;

use anyhow::{Context, Result};
use clap::Parser;
use lico_core::model::Mode;
use lico_core::services::SystemClock;

fn main() -> Result<()> {
    // Started by ssh, whose question is not one of lico's options.
    if let Some(dir) = std::env::var_os(askpass::SECRETS_DIR) {
        return askpass::answer(&dir);
    }
    let cli = cli::Cli::parse();
    logging::init(cli.log_level.as_deref())?;
    if let Some(action) = cli.action {
        return instance::send(action.command());
    }
    if cli.background {
        return background::run(cli.replace);
    }
    if cli.restore_setup {
        return setup::restore_and_exit(cli.wait_parent);
    }
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        mode = ?cli.mode,
        windowed = cli.windowed,
        demo = cli.demo,
        "lico starting"
    );
    let Some(startup) = startup::load(cli.mode, cli.demo, cli.replace)? else {
        tracing::info!("lico is already running: woke it up");
        return Ok(());
    };
    let sessions =
        modes::Sessions::detect(&startup, cli.forwarded_args(), cli.windowed || cli.demo);
    let backend = sessions.pick(startup.config.general.switch_mode);
    // Console mode asked from the desktop session while a dedicated session exists: switch to
    // it instead of running fullscreen on top of the desktop.
    if startup.mode == Mode::Console && backend.current_mode()? == Mode::Desktop {
        tracing::info!(backend = backend.name(), "starting the console session");
        drop(startup);
        return Ok(backend.switch_to(Mode::Console)?);
    }
    let dev = cli.windowed || cli.demo;
    let desktop_setup = Arc::new(setup::service(&startup.paths, &sessions.env));
    if startup.mode == Mode::Desktop && !dev {
        // Left changed by a console that ended badly.
        if let Err(err) = desktop_setup.restore() {
            tracing::error!(%err, "cannot put the desktop's screens and sound back");
        }
    }
    let scanners = games::scanners(&startup);
    games::refresh(&startup, &scanners);
    saves::start_manifest_update(&startup);
    match startup.mode {
        Mode::Console => {
            let active = (!dev)
                .then(|| setup::enter(&startup.config, desktop_setup))
                .flatten();
            let performance = session::performance::hold_performance(
                startup.config.general.performance_mode && !cli.demo,
                &session::performance::PowerProfilesDaemon,
            );
            let hide_cursor_s = startup.config.general.hide_cursor_s;
            run_console(
                startup,
                cli.windowed,
                modes::stacking(&sessions.env),
                // `--windowed` keeps the desktop usable: games there may be windows too.
                (!dev)
                    .then(|| modes::game_help(&sessions.env, hide_cursor_s))
                    .flatten()
                    .map(Arc::new),
                active,
            )?;
            drop(performance);
            // Leaving console mode (menu or emergency exit) always goes back to the desktop.
            backend.switch_to(Mode::Desktop)?;
        }
        Mode::Desktop => {
            let config_file = startup.paths.config_file();
            let dedicated = Rc::new(sessions.dedicated_state());
            if run_desktop(startup, scanners, dedicated, desktop_setup)?
                == ui_desktop::DesktopExit::Console
            {
                // The switch method may have been changed in the window.
                let method = storage::config::load_or_init(&config_file)
                    .config
                    .general
                    .switch_mode;
                sessions.pick(method).switch_to(Mode::Console)?;
            }
        }
    }
    Ok(())
}

fn run_console(
    mut startup: startup::Startup,
    windowed: bool,
    stacking: Option<Arc<dyn lico_core::services::WindowStacking>>,
    help: Option<Arc<session::GameHelp>>,
    active: Option<Arc<session::setup::Active>>,
) -> Result<()> {
    let input = startup
        .input
        .take()
        .context("gamepad input is not started in console mode")?;
    let (game_sender, game_events) = mpsc::channel();
    let save_service = Arc::new(saves::service(&startup));
    // Kept alive while the UI runs; dropping it ends its thread.
    let proton = proton::start(&startup, save_service.clone(), Some(game_sender.clone()));
    let choice = proton
        .as_ref()
        .map(|p| p.builds.clone() as Arc<dyn launchers::builds::BuildChoice>);
    let control = games::supervisor(&startup, game_sender, choice)?;
    let nas = nas::start(&startup, save_service.clone());
    // The compositor's help, versions before and after each game, its Windows files copied before
    // a new Proton build, then the versions sent to the NAS (not in demo: its
    // games are not real).
    if !startup.demo {
        let mut hooks: Vec<Arc<dyn lico_core::services::GameHooks>> = Vec::new();
        if let Some(help) = &help {
            hooks.push(help.clone());
        }
        hooks.push(save_service.clone());
        if let Some(proton) = &proton {
            hooks.push(proton.builds.clone());
        }
        if let Some(worker) = &nas {
            hooks.push(worker.clone());
        }
        control.set_hooks(Arc::new(lico_core::services::HookChain(hooks)));
    }
    let (art_sender, art_events) = mpsc::channel();
    // Kept alive while the UI runs; dropping it ends the metadata thread.
    let _art = art::start(&startup, art_sender);
    let services = ui_console::ConsoleServices {
        games: startup.database.clone(),
        history: startup.database.clone(),
        filters: startup.database.clone(),
        control: Arc::new(control),
        power: Arc::new(setup::RestoringPower {
            active: active.clone(),
            inner: session::SystemdPower,
        }),
        clock: Arc::new(SystemClock),
        stacking,
        settings: Rc::new(settings::ConfigSettings {
            file: startup.paths.config_file(),
            secrets: storage::Secrets::new(startup.paths.secrets_dir()),
            background: None,
        }),
        saves: save_service,
        nas: nas.map(|w| w as Arc<dyn lico_core::services::NasControl>),
        nas_states: startup.database.clone(),
        sounds: sound::player(&startup.config.ambience),
    };
    let options = ui_console::ConsoleOptions {
        windowed,
        language: startup.config.general.language.clone(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        recent: std::time::Duration::from_secs(
            startup.config.general.recently_played_days * 86_400,
        ),
        dedicated_session: startup.config.general.switch_mode
            == storage::config::SwitchMode::DedicatedSession,
        start_timeout: std::time::Duration::from_secs(startup.config.general.game_start_timeout_s),
        intro: startup.config.ambience.intro,
    };
    ui_console::run(
        services,
        options,
        input,
        startup.events,
        game_events,
        art_events,
    )?;
    if let Some(help) = help {
        help.stop();
    }
    if let Some(active) = active {
        active.leave();
    }
    // Keep the IPC socket until the UI is gone and the desktop is back.
    drop(startup.ipc);
    Ok(())
}

fn run_desktop(
    startup: startup::Startup,
    scanners: lico_core::services::Registry<dyn lico_core::services::LibraryScanner>,
    dedicated: Rc<dyn Fn() -> ui_desktop::DedicatedState>,
    setup: Arc<session::setup::DesktopSetup>,
) -> Result<ui_desktop::DesktopExit> {
    let save_service = Arc::new(saves::service(&startup));
    let nas = nas::start(&startup, save_service.clone());
    // Kept alive while the window is open; dropping it ends its thread.
    let proton = proton::start(&startup, save_service.clone(), None);
    let installer = games::game_installer(&startup, save_service.clone());
    let (library_changed, info_found) = art::start_desktop(&startup);
    let services = ui_desktop::DesktopServices {
        games: startup.database.clone(),
        filters: startup.database.clone(),
        scanners: Arc::new(scanners),
        settings: Rc::new(settings::ConfigSettings {
            file: startup.paths.config_file(),
            secrets: storage::Secrets::new(startup.paths.secrets_dir()),
            // Demo: the user's login entry stays as it is.
            background: (!startup.demo).then_some(background::apply as settings::ApplyBackground),
        }),
        picker: Arc::new(picker::DialogPicker),
        runners: games::detect_runners(&startup),
        profiles: startup.profiles.clone(),
        templates: storage::config::templates(),
        own_program: games::own_program(&startup),
        installed: games::install_check(&startup),
        artwork: startup.database.clone(),
        art_preview: art::preview(&startup),
        library_changed,
        info_found,
        saves: save_service.clone(),
        nas: nas.map(|w| w as Arc<dyn lico_core::services::NasControl>),
        nas_states: startup.database.clone(),
        setup,
        proton: proton
            .as_ref()
            .map(|p| p.builds.clone() as Arc<dyn lico_core::services::ProtonControl>),
        installer: installer
            .clone()
            .map(|g| g as Arc<dyn lico_core::services::GameInstall>),
        backup: nas::start_backup(&startup).map(|b| b as Arc<dyn lico_core::services::GameBackup>),
    };
    let options = ui_desktop::DesktopOptions {
        language: startup.config.general.language.clone(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        dedicated,
    };
    let exit = ui_desktop::run(services, options, startup.events);
    // Its files are removed before lico ends.
    if let Some(installer) = installer {
        installer.stop();
    }
    let exit = exit?;
    // Free the socket now: the console lico started by the switch waits for it.
    drop(startup.ipc);
    Ok(exit)
}
