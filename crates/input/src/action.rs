//! Navigation actions and the events the input layer sends to the UI.
//! Main types: `NavAction`, `InputEvent`, `Origin`, `Battery`, `RemoteCommand`.
//! Pure data: no device access here.

/// What the user asked for, whatever the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavAction {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Menu,
    Options,
    Filter,
    /// Previous tab/page (LB, PageUp).
    Previous,
    /// Next tab/page (RB, PageDown).
    Next,
    /// Global menu; read from the hardware even while a game runs.
    Guide,
    /// Leave console mode now (keyboard shortcut or gamepad hold combo).
    EmergencyExit,
}

impl NavAction {
    /// Maps a binding name of `config.toml` (`up`, `confirm`...) to its action.
    pub fn from_binding(name: &str) -> Option<Self> {
        Some(match name {
            "up" => Self::Up,
            "down" => Self::Down,
            "left" => Self::Left,
            "right" => Self::Right,
            "confirm" => Self::Confirm,
            "back" => Self::Back,
            "menu" => Self::Menu,
            "options" => Self::Options,
            "filter" => Self::Filter,
            "previous" => Self::Previous,
            "next" => Self::Next,
            _ => return None,
        })
    }

    /// Directions repeat while held; other actions fire once per press.
    pub fn repeats(self) -> bool {
        matches!(self, Self::Up | Self::Down | Self::Left | Self::Right)
    }
}

/// Device an action came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Keyboard,
    Gamepad,
    /// `lico --action ...` sent to the running instance.
    Remote,
}

/// Gamepad power state (when the driver reports it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Battery {
    Unknown,
    Wired,
    /// Percentage left, on battery.
    Discharging(u8),
    Charging(u8),
    Charged,
}

/// Commands accepted from another `lico` process (see `ipc`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteCommand {
    /// Leave console mode (e.g. bound to a KDE shortcut).
    ExitConsole,
    /// Bring the running window to the front (a second `lico` was started).
    Show,
    /// Open the global menu.
    Menu,
    /// Switch to console mode (the running desktop lico hands over).
    Console,
    /// Same from the gamepad combo: ignored in console mode (no window raised over a game).
    GamepadConsole,
    /// End the background helper (`background_path`); means nothing to a lico window.
    Stop,
}

impl RemoteCommand {
    /// Every command, for help texts.
    pub const ALL: [Self; 6] = [
        Self::ExitConsole,
        Self::Show,
        Self::Menu,
        Self::Console,
        Self::GamepadConsole,
        Self::Stop,
    ];

    /// Name used on the command line and on the socket.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExitConsole => "exit-console",
            Self::Show => "show",
            Self::Menu => "menu",
            Self::Console => "console",
            Self::GamepadConsole => "gamepad-console",
            Self::Stop => "stop",
        }
    }

    /// Parses a command name.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == name.trim())
    }
}

/// Everything the input layer delivers to the UI, through one channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    Action {
        action: NavAction,
        origin: Origin,
        /// True for automatic repeats of a held direction.
        repeat: bool,
    },
    GamepadConnected {
        id: usize,
        name: String,
        battery: Battery,
    },
    GamepadDisconnected {
        id: usize,
    },
    BatteryChanged {
        id: usize,
        battery: Battery,
    },
    Remote(RemoteCommand),
}

impl InputEvent {
    /// A first press (not a repeat) of `action`.
    pub fn press(action: NavAction, origin: Origin) -> Self {
        Self::Action {
            action,
            origin,
            repeat: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_names_cover_config_actions() {
        let names = storage::config::Bindings::keyboard();
        for (name, _) in names.actions() {
            assert!(NavAction::from_binding(name).is_some(), "{name}");
        }
        assert_eq!(NavAction::from_binding("jump"), None);
    }

    #[test]
    fn only_directions_repeat() {
        assert!(NavAction::Left.repeats());
        assert!(!NavAction::Confirm.repeats());
        assert!(!NavAction::Next.repeats());
    }

    #[test]
    fn remote_commands_round_trip() {
        for cmd in RemoteCommand::ALL {
            assert_eq!(RemoteCommand::parse(cmd.as_str()), Some(cmd));
        }
        assert_eq!(RemoteCommand::parse(" show\n"), Some(RemoteCommand::Show));
        assert_eq!(RemoteCommand::parse("reboot"), None);
    }
}
