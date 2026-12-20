//! Turns the text bindings of `storage::config::Input` into lookup tables.
//! Main types: `KeyboardMap`, `GamepadMap`, `Settings`. Unknown names are reported as
//! `BindingError` and skipped; an invalid emergency shortcut/combo falls back to its default.

use std::collections::HashMap;
use std::time::Duration;

use storage::config::Input;

use crate::action::NavAction;
use crate::keys::{Key, Modifiers, Shortcut};
use crate::pad::PadButton;

/// A binding name that could not be understood.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown {device} name `{name}` in `{setting}`")]
pub struct BindingError {
    pub device: &'static str,
    pub setting: String,
    pub name: String,
}

/// Keyboard key → actions, plus the emergency shortcut.
#[derive(Debug, Clone)]
pub struct KeyboardMap {
    keys: HashMap<Key, Vec<NavAction>>,
    emergency: Shortcut,
}

impl KeyboardMap {
    /// Builds the map; problems are returned for logging.
    pub fn new(input: &Input) -> (Self, Vec<BindingError>) {
        let mut errors = Vec::new();
        let keys = build(
            input.keyboard.actions(),
            "keyboard",
            Key::parse,
            &mut errors,
        );
        let emergency = Shortcut::parse(&input.emergency_exit).unwrap_or_else(|| {
            errors.push(error("keyboard", "emergency_exit", &input.emergency_exit));
            default_shortcut()
        });
        (Self { keys, emergency }, errors)
    }

    /// Actions for a key press. The emergency shortcut wins; bindings ignore presses with
    /// Ctrl/Alt/Super held (those belong to the desktop).
    pub fn actions(&self, key: Key, modifiers: Modifiers) -> Vec<NavAction> {
        if self.emergency.matches(key, modifiers) {
            return vec![NavAction::EmergencyExit];
        }
        if modifiers.any_command() {
            return Vec::new();
        }
        self.keys.get(&key).cloned().unwrap_or_default()
    }
}

/// Default emergency shortcut, used when the configured one is unreadable.
fn default_shortcut() -> Shortcut {
    Shortcut {
        modifiers: Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::default()
        },
        key: Key::Escape,
    }
}

/// Gamepad button → navigation actions (read through gilrs).
#[derive(Debug, Clone, Default)]
pub struct GamepadMap {
    buttons: HashMap<PadButton, Vec<NavAction>>,
}

impl GamepadMap {
    pub fn new(input: &Input) -> (Self, Vec<BindingError>) {
        let mut errors = Vec::new();
        let buttons = build(
            input.gamepad.actions(),
            "gamepad",
            PadButton::parse,
            &mut errors,
        );
        (Self { buttons }, errors)
    }

    pub fn actions(&self, button: PadButton) -> &[NavAction] {
        self.buttons.get(&button).map_or(&[], Vec::as_slice)
    }
}

/// Buttons read directly from the hardware (evdev), even while a game has focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemButtons {
    pub guide: Vec<PadButton>,
    /// Empty = gamepad emergency exit disabled.
    pub emergency_combo: Vec<PadButton>,
    pub emergency_hold: Duration,
}

impl SystemButtons {
    pub fn new(input: &Input) -> (Self, Vec<BindingError>) {
        let mut errors = Vec::new();
        let mut parse_list = |setting: &str, names: &[String]| -> Option<Vec<PadButton>> {
            let mut out = Vec::new();
            for name in names {
                match PadButton::parse(name).filter(|b| b.evdev_code().is_some()) {
                    Some(b) => out.push(b),
                    None => {
                        errors.push(error("gamepad", setting, name));
                        return None;
                    }
                }
            }
            Some(out)
        };
        let guide = parse_list("guide", &input.guide).unwrap_or_else(|| vec![PadButton::Mode]);
        let emergency_combo = parse_list("emergency_exit_gamepad", &input.emergency_exit_gamepad)
            .unwrap_or_else(|| vec![PadButton::Select, PadButton::Start]);
        let buttons = Self {
            guide,
            emergency_combo,
            emergency_hold: Duration::from_millis(input.emergency_exit_hold_ms),
        };
        (buttons, errors)
    }
}

/// Timing of hold-to-repeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepeatTiming {
    pub delay: Duration,
    pub interval: Duration,
}

impl RepeatTiming {
    pub fn new(input: &Input) -> Self {
        Self {
            delay: Duration::from_millis(input.repeat_delay_ms),
            interval: Duration::from_millis(input.repeat_interval_ms),
        }
    }
}

fn build<T: std::hash::Hash + Eq>(
    actions: [(&'static str, &[String]); 11],
    device: &'static str,
    parse: impl Fn(&str) -> Option<T>,
    errors: &mut Vec<BindingError>,
) -> HashMap<T, Vec<NavAction>> {
    let mut map: HashMap<T, Vec<NavAction>> = HashMap::new();
    for (name, bound) in actions {
        let Some(action) = NavAction::from_binding(name) else {
            continue;
        };
        for key_name in bound {
            match parse(key_name) {
                Some(key) => map.entry(key).or_default().push(action),
                None => errors.push(error(device, &format!("{device}.{name}"), key_name)),
            }
        }
    }
    map
}

fn error(device: &'static str, setting: &str, name: &str) -> BindingError {
    BindingError {
        device,
        setting: setting.to_owned(),
        name: name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctrl_alt() -> Modifiers {
        Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::default()
        }
    }

    #[test]
    fn defaults_parse_without_errors() {
        let input = Input::default();
        assert!(KeyboardMap::new(&input).1.is_empty());
        assert!(GamepadMap::new(&input).1.is_empty());
        let (system, errors) = SystemButtons::new(&input);
        assert!(errors.is_empty());
        assert_eq!(system.guide, [PadButton::Mode]);
        assert_eq!(
            system.emergency_combo,
            [PadButton::Select, PadButton::Start]
        );
        assert_eq!(system.emergency_hold, Duration::from_secs(3));
    }

    #[test]
    fn keyboard_defaults() {
        let (map, _) = KeyboardMap::new(&Input::default());
        let none = Modifiers::default();
        assert_eq!(map.actions(Key::Up, none), [NavAction::Up]);
        assert_eq!(map.actions(Key::Space, none), [NavAction::Confirm]);
        assert_eq!(map.actions(Key::Char('F'), none), [NavAction::Filter]);
        assert_eq!(map.actions(Key::Escape, none), [NavAction::Back]);
        assert_eq!(
            map.actions(Key::Escape, ctrl_alt()),
            [NavAction::EmergencyExit]
        );
        assert!(map.actions(Key::Up, ctrl_alt()).is_empty());
        let shift = Modifiers {
            shift: true,
            ..none
        };
        assert_eq!(map.actions(Key::Tab, shift), [NavAction::Menu]);
        assert!(map.actions(Key::F(9), none).is_empty());
    }

    #[test]
    fn gamepad_defaults() {
        let (map, _) = GamepadMap::new(&Input::default());
        assert_eq!(map.actions(PadButton::South), [NavAction::Confirm]);
        assert_eq!(map.actions(PadButton::LeftStickUp), [NavAction::Up]);
        assert_eq!(map.actions(PadButton::RightTrigger), [NavAction::Next]);
        assert!(map.actions(PadButton::Mode).is_empty()); // Guide comes from evdev
    }

    #[test]
    fn custom_bindings_and_errors() {
        let mut input = Input::default();
        input.keyboard.confirm = vec!["E".into(), "Nope".into()];
        input.gamepad.back = vec!["South".into()];
        input.emergency_exit = "Ctrl+Alt+Nope".into();
        let (keys, errors) = KeyboardMap::new(&input);
        assert_eq!(
            keys.actions(Key::Char('E'), Modifiers::default()),
            [NavAction::Confirm]
        );
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].setting, "keyboard.confirm");
        // Unreadable shortcut falls back to Ctrl+Alt+Escape.
        assert_eq!(
            keys.actions(Key::Escape, ctrl_alt()),
            [NavAction::EmergencyExit]
        );
        // One button may trigger several actions.
        let (pad, _) = GamepadMap::new(&input);
        assert_eq!(
            pad.actions(PadButton::South),
            [NavAction::Confirm, NavAction::Back]
        );
    }

    #[test]
    fn system_buttons_reject_axis_buttons() {
        let mut input = Input::default();
        input.emergency_exit_gamepad.clear();
        let (system, errors) = SystemButtons::new(&input);
        assert!(errors.is_empty());
        assert!(system.emergency_combo.is_empty()); // disabled
        input.emergency_exit_gamepad = vec!["Select".into(), "DPadUp".into()];
        let (system, errors) = SystemButtons::new(&input);
        assert_eq!(errors.len(), 1);
        assert_eq!(
            system.emergency_combo,
            [PadButton::Select, PadButton::Start]
        );
    }
}
