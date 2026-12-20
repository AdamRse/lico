//! Gamepad button names (gilrs naming, as in `config.toml`), conversions from gilrs and evdev,
//! and the left stick seen as four virtual buttons. Main types: `PadButton`, `StickState`.
//! Pure mapping: no device access here.

use evdev::KeyCode;

/// A gamepad button lico can bind (Xbox layout: South = A, East = B, West = X, North = Y).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadButton {
    South,
    East,
    North,
    West,
    LeftTrigger,
    LeftTrigger2,
    RightTrigger,
    RightTrigger2,
    Select,
    Start,
    Mode,
    LeftThumb,
    RightThumb,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    LeftStickUp,
    LeftStickDown,
    LeftStickLeft,
    LeftStickRight,
}

/// Config name of each button.
const NAMES: [(PadButton, &str); 21] = [
    (PadButton::South, "South"),
    (PadButton::East, "East"),
    (PadButton::North, "North"),
    (PadButton::West, "West"),
    (PadButton::LeftTrigger, "LeftTrigger"),
    (PadButton::LeftTrigger2, "LeftTrigger2"),
    (PadButton::RightTrigger, "RightTrigger"),
    (PadButton::RightTrigger2, "RightTrigger2"),
    (PadButton::Select, "Select"),
    (PadButton::Start, "Start"),
    (PadButton::Mode, "Mode"),
    (PadButton::LeftThumb, "LeftThumb"),
    (PadButton::RightThumb, "RightThumb"),
    (PadButton::DPadUp, "DPadUp"),
    (PadButton::DPadDown, "DPadDown"),
    (PadButton::DPadLeft, "DPadLeft"),
    (PadButton::DPadRight, "DPadRight"),
    (PadButton::LeftStickUp, "LeftStickUp"),
    (PadButton::LeftStickDown, "LeftStickDown"),
    (PadButton::LeftStickLeft, "LeftStickLeft"),
    (PadButton::LeftStickRight, "LeftStickRight"),
];

impl PadButton {
    /// Parses a config name (case-insensitive).
    pub fn parse(name: &str) -> Option<Self> {
        NAMES
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(name.trim()))
            .map(|(b, _)| *b)
    }

    /// Config name.
    pub fn name(self) -> &'static str {
        NAMES
            .iter()
            .find(|(b, _)| *b == self)
            .map_or("?", |(_, n)| n)
    }

    /// Converts a gilrs button (`None` for buttons lico doesn't know).
    pub fn from_gilrs(button: gilrs::Button) -> Option<Self> {
        use gilrs::Button as G;
        Some(match button {
            G::South => Self::South,
            G::East => Self::East,
            G::North => Self::North,
            G::West => Self::West,
            G::LeftTrigger => Self::LeftTrigger,
            G::LeftTrigger2 => Self::LeftTrigger2,
            G::RightTrigger => Self::RightTrigger,
            G::RightTrigger2 => Self::RightTrigger2,
            G::Select => Self::Select,
            G::Start => Self::Start,
            G::Mode => Self::Mode,
            G::LeftThumb => Self::LeftThumb,
            G::RightThumb => Self::RightThumb,
            G::DPadUp => Self::DPadUp,
            G::DPadDown => Self::DPadDown,
            G::DPadLeft => Self::DPadLeft,
            G::DPadRight => Self::DPadRight,
            _ => return None,
        })
    }

    /// Linux key code of the button, for the evdev listener. `None` for buttons that are axes
    /// on most pads (d-pad on Xbox pads, stick directions): they can't be read that way.
    pub fn evdev_code(self) -> Option<KeyCode> {
        Some(match self {
            Self::South => KeyCode::BTN_SOUTH,
            Self::East => KeyCode::BTN_EAST,
            Self::North => KeyCode::BTN_NORTH,
            Self::West => KeyCode::BTN_WEST,
            Self::LeftTrigger => KeyCode::BTN_TL,
            Self::LeftTrigger2 => KeyCode::BTN_TL2,
            Self::RightTrigger => KeyCode::BTN_TR,
            Self::RightTrigger2 => KeyCode::BTN_TR2,
            Self::Select => KeyCode::BTN_SELECT,
            Self::Start => KeyCode::BTN_START,
            Self::Mode => KeyCode::BTN_MODE,
            Self::LeftThumb => KeyCode::BTN_THUMBL,
            Self::RightThumb => KeyCode::BTN_THUMBR,
            _ => return None,
        })
    }
}

/// USB ids of the virtual pad Steam Input creates as a copy of the real one. It is ignored,
/// otherwise every press would arrive twice while Steam runs.
const STEAM_VIRTUAL_PAD: (u16, u16) = (0x28de, 0x11ff);

/// True for Steam Input's virtual copy of a pad.
pub fn is_steam_virtual(vendor: u16, product: u16) -> bool {
    (vendor, product) == STEAM_VIRTUAL_PAD
}

/// Stick position past which a direction counts as pressed, and below which it is released
/// again (hysteresis avoids flicker around the threshold).
const STICK_PRESS: f32 = 0.6;
const STICK_RELEASE: f32 = 0.4;

/// Left stick of one pad, turned into the four `LeftStick*` virtual buttons.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StickState {
    /// -1 left, 0 centered, 1 right.
    x: i8,
    /// -1 down, 0 centered, 1 up (gilrs: positive Y is up).
    y: i8,
}

impl StickState {
    /// Feeds a new axis value; returns the virtual button changes `(button, pressed)`.
    pub fn update(&mut self, axis: gilrs::Axis, value: f32) -> Vec<(PadButton, bool)> {
        let (slot, negative, positive) = match axis {
            gilrs::Axis::LeftStickX => (
                &mut self.x,
                PadButton::LeftStickLeft,
                PadButton::LeftStickRight,
            ),
            gilrs::Axis::LeftStickY => (
                &mut self.y,
                PadButton::LeftStickDown,
                PadButton::LeftStickUp,
            ),
            _ => return Vec::new(),
        };
        let held =
            (*slot == 1 && value >= STICK_RELEASE) || (*slot == -1 && value <= -STICK_RELEASE);
        let new = if value >= STICK_PRESS {
            1
        } else if value <= -STICK_PRESS {
            -1
        } else if held {
            *slot
        } else {
            0
        };
        if new == *slot {
            return Vec::new();
        }
        let button = |dir: i8| if dir > 0 { positive } else { negative };
        let mut changes = Vec::new();
        if *slot != 0 {
            changes.push((button(*slot), false));
        }
        if new != 0 {
            changes.push((button(new), true));
        }
        *slot = new;
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gilrs::Axis;

    #[test]
    fn names_round_trip() {
        for (button, name) in NAMES {
            assert_eq!(PadButton::parse(name), Some(button));
            assert_eq!(button.name(), name);
        }
        assert_eq!(PadButton::parse("south"), Some(PadButton::South));
        assert_eq!(PadButton::parse("A"), None);
    }

    #[test]
    fn default_gamepad_bindings_are_known_buttons() {
        let input = storage::config::Input::default();
        let names = input
            .gamepad
            .actions()
            .into_iter()
            .flat_map(|(_, n)| n.iter());
        for name in names
            .chain(&input.guide)
            .chain(&input.emergency_exit_gamepad)
        {
            assert!(PadButton::parse(name).is_some(), "{name}");
        }
    }

    #[test]
    fn guide_and_combo_buttons_have_evdev_codes() {
        assert_eq!(PadButton::Mode.evdev_code(), Some(KeyCode::BTN_MODE));
        assert_eq!(PadButton::Select.evdev_code(), Some(KeyCode::BTN_SELECT));
        assert_eq!(PadButton::DPadUp.evdev_code(), None);
    }

    #[test]
    fn steam_virtual_pad_is_recognised() {
        assert!(is_steam_virtual(0x28de, 0x11ff));
        assert!(!is_steam_virtual(0x045e, 0x028e));
    }

    #[test]
    fn gilrs_conversion() {
        assert_eq!(
            PadButton::from_gilrs(gilrs::Button::South),
            Some(PadButton::South)
        );
        assert_eq!(PadButton::from_gilrs(gilrs::Button::Unknown), None);
    }

    #[test]
    fn stick_has_hysteresis() {
        let mut stick = StickState::default();
        assert!(stick.update(Axis::LeftStickX, 0.5).is_empty());
        assert_eq!(
            stick.update(Axis::LeftStickX, 0.7),
            [(PadButton::LeftStickRight, true)]
        );
        assert!(stick.update(Axis::LeftStickX, 0.5).is_empty()); // still held
        assert_eq!(
            stick.update(Axis::LeftStickX, 0.1),
            [(PadButton::LeftStickRight, false)]
        );
        assert_eq!(
            stick.update(Axis::LeftStickY, 0.9),
            [(PadButton::LeftStickUp, true)]
        );
        assert!(stick.update(Axis::RightStickX, 1.0).is_empty());
    }

    #[test]
    fn stick_flip_releases_then_presses() {
        let mut stick = StickState::default();
        stick.update(Axis::LeftStickX, -0.9);
        assert_eq!(
            stick.update(Axis::LeftStickX, 0.9),
            [
                (PadButton::LeftStickLeft, false),
                (PadButton::LeftStickRight, true)
            ]
        );
    }
}
