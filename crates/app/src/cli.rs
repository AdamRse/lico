//! Command-line interface of `lico` (clap): `--windowed`, `--mode`, `--demo`, `--log-level`,
//! `--action`, `--replace`, `--background`, and the internal `--restore-setup`.
//! Main types: `Cli`, `Mode`, `Action`. Only parses arguments; must not act on them.

use clap::{Parser, ValueEnum};

/// UI mode lico starts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Mode {
    /// Fullscreen, gamepad-driven game launcher.
    Console,
    /// Small management window for the normal desktop.
    Desktop,
}

/// Command sent to the running lico with `--action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Action {
    /// Leave console mode (bind it to a desktop shortcut).
    ExitConsole,
    /// Bring the lico window to the front.
    Show,
    /// Open the global menu.
    Menu,
    /// Switch the running lico to console mode.
    Console,
}

impl Action {
    /// The IPC command for this action.
    pub fn command(self) -> input::RemoteCommand {
        match self {
            Self::ExitConsole => input::RemoteCommand::ExitConsole,
            Self::Show => input::RemoteCommand::Show,
            Self::Menu => input::RemoteCommand::Menu,
            Self::Console => input::RemoteCommand::Console,
        }
    }
}

/// Parsed command-line arguments.
#[derive(Debug, Parser)]
#[command(
    name = "lico",
    version,
    about = "Console mode and game launcher for Linux"
)]
pub struct Cli {
    /// Run in a normal window instead of fullscreen (development).
    #[arg(long)]
    pub windowed: bool,

    /// Mode to start in (default: the one chosen in settings).
    #[arg(long, value_enum)]
    pub mode: Option<Mode>,

    /// Log filter, e.g. `info`, `debug` or `lico=trace` (default: $RUST_LOG, else `info`).
    #[arg(long, value_name = "FILTER")]
    pub log_level: Option<String>,

    /// Use a temporary database filled with fake games (development, nothing is saved).
    #[arg(long)]
    pub demo: bool,

    /// Send a command to the running lico and exit.
    #[arg(long, value_enum, value_name = "ACTION")]
    pub action: Option<Action>,

    /// Wait for the running lico to quit instead of waking it (used when switching modes).
    #[arg(long)]
    pub replace: bool,

    /// Run without any window: the icon next to the clock and the gamepad combo chosen in the
    /// settings (started at login; ends at once when both are off).
    #[arg(long, conflicts_with_all = ["mode", "windowed", "demo", "action"])]
    pub background: bool,

    /// Put back the desktop's screens and sound if console mode left them changed, and exit
    /// (run at login, and by lico itself).
    #[arg(long, hide = true)]
    pub restore_setup: bool,

    /// With `--restore-setup`: first wait until the lico that started this one has ended.
    #[arg(long, hide = true, requires = "restore_setup")]
    pub wait_parent: bool,
}

impl Cli {
    /// Options to keep when lico starts itself again in another mode.
    pub fn forwarded_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if self.windowed {
            args.push("--windowed".to_owned());
        }
        if let Some(level) = &self.log_level {
            args.extend(["--log-level".to_owned(), level.clone()]);
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn defaults_without_arguments() {
        let cli = Cli::try_parse_from(["lico"]).unwrap();
        assert!(!cli.windowed);
        assert!(!cli.demo);
        assert_eq!(cli.mode, None);
        assert_eq!(cli.log_level, None);
        assert_eq!(cli.action, None);
    }

    #[test]
    fn parses_actions() {
        let cli = Cli::try_parse_from(["lico", "--action", "exit-console"]).unwrap();
        assert_eq!(cli.action, Some(Action::ExitConsole));
        for action in [
            Action::ExitConsole,
            Action::Show,
            Action::Menu,
            Action::Console,
        ] {
            let name = action.to_possible_value().unwrap().get_name().to_owned();
            assert_eq!(action.command().as_str(), name);
        }
        assert!(Cli::try_parse_from(["lico", "--action", "reboot"]).is_err());
    }

    #[test]
    fn parses_all_options() {
        let cli = Cli::try_parse_from([
            "lico",
            "--windowed",
            "--demo",
            "--mode",
            "desktop",
            "--log-level",
            "debug",
        ])
        .unwrap();
        assert!(cli.windowed);
        assert!(cli.demo);
        assert_eq!(cli.mode, Some(Mode::Desktop));
        assert_eq!(cli.log_level.as_deref(), Some("debug"));
    }

    #[test]
    fn rejects_unknown_mode() {
        assert!(Cli::try_parse_from(["lico", "--mode", "tablet"]).is_err());
    }
}
