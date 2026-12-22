//! `[input]` section: emergency exits (keyboard shortcut, gamepad hold combo), Guide buttons,
//! hold-to-repeat timing and keyboard/gamepad bindings per navigation action.
//! Key and button names are stored as text; the `input` crate maps them to real events.
//! Must not depend on gilrs or any input library.

use serde::{Deserialize, Serialize};

use super::Section;

/// Keyboard modifiers accepted in shortcuts.
const MODIFIERS: [&str; 4] = ["Ctrl", "Alt", "Shift", "Super"];

/// Accepted range for a held gamepad combo, in milliseconds.
pub(super) const HOLD_RANGE_MS: std::ops::RangeInclusive<u64> = 500..=10_000;
/// Accepted range for repeat delay and interval, in milliseconds.
const REPEAT_RANGE_MS: std::ops::RangeInclusive<u64> = 30..=2_000;

/// `[input]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    /// Keyboard shortcut that always leaves console mode (`Ctrl+Alt+Escape`).
    pub emergency_exit: String,
    /// Gamepad buttons held together to leave console mode (empty list = disabled).
    pub emergency_exit_gamepad: Vec<String>,
    /// How long the gamepad combo must be held, in milliseconds.
    pub emergency_exit_hold_ms: u64,
    /// Gamepad buttons opening the global menu, read even while a game runs.
    pub guide: Vec<String>,
    /// Delay before a held direction starts repeating, in milliseconds.
    pub repeat_delay_ms: u64,
    /// Time between two repeats of a held direction, in milliseconds.
    pub repeat_interval_ms: u64,
    #[serde(deserialize_with = "keyboard_bindings")]
    pub keyboard: Bindings,
    #[serde(deserialize_with = "gamepad_bindings")]
    pub gamepad: Bindings,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            emergency_exit: "Ctrl+Alt+Escape".into(),
            emergency_exit_gamepad: vec!["Select".into(), "Start".into()],
            emergency_exit_hold_ms: 3_000,
            guide: vec!["Mode".into()],
            repeat_delay_ms: 400,
            repeat_interval_ms: 90,
            keyboard: Bindings::keyboard(),
            gamepad: Bindings::gamepad(),
        }
    }
}

impl Section for Input {
    const NAME: &'static str = "input";

    fn validate(&self) -> Result<(), String> {
        validate_shortcut(&self.emergency_exit)?;
        if !HOLD_RANGE_MS.contains(&self.emergency_exit_hold_ms) {
            return Err(format!(
                "`emergency_exit_hold_ms` must be between {} and {}",
                HOLD_RANGE_MS.start(),
                HOLD_RANGE_MS.end()
            ));
        }
        for (name, value) in [
            ("repeat_delay_ms", self.repeat_delay_ms),
            ("repeat_interval_ms", self.repeat_interval_ms),
        ] {
            if !REPEAT_RANGE_MS.contains(&value) {
                return Err(format!(
                    "`{name}` must be between {} and {}",
                    REPEAT_RANGE_MS.start(),
                    REPEAT_RANGE_MS.end()
                ));
            }
        }
        let names = self.emergency_exit_gamepad.iter().chain(&self.guide);
        if names.into_iter().any(|n| n.trim().is_empty()) {
            return Err("gamepad button names must not be empty".into());
        }
        self.keyboard.validate("keyboard")?;
        self.gamepad.validate("gamepad")
    }
}

/// Keys or buttons bound to each navigation action. A missing action keeps its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bindings {
    pub up: Vec<String>,
    pub down: Vec<String>,
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub confirm: Vec<String>,
    pub back: Vec<String>,
    pub menu: Vec<String>,
    pub options: Vec<String>,
    pub filter: Vec<String>,
    pub previous: Vec<String>,
    pub next: Vec<String>,
}

/// Number of bindable navigation actions.
const ACTIONS: usize = 11;

impl Bindings {
    /// Default keyboard bindings.
    pub fn keyboard() -> Self {
        Self::from_lists([
            &["Up"],
            &["Down"],
            &["Left"],
            &["Right"],
            &["Return", "Space"],
            &["Escape", "Backspace"],
            &["Tab"],
            &["O"],
            &["F"],
            &["PageUp"],
            &["PageDown"],
        ])
    }

    /// Default gamepad bindings (gilrs button names, Xbox layout: South = A, East = B,
    /// West = X, North = Y; LeftTrigger = LB). `LeftStick*` are the left stick directions.
    pub fn gamepad() -> Self {
        Self::from_lists([
            &["DPadUp", "LeftStickUp"],
            &["DPadDown", "LeftStickDown"],
            &["DPadLeft", "LeftStickLeft"],
            &["DPadRight", "LeftStickRight"],
            &["South"],
            &["East"],
            &["Start"],
            &["West"],
            &["North"],
            &["LeftTrigger"],
            &["RightTrigger"],
        ])
    }

    fn from_lists(lists: [&[&str]; ACTIONS]) -> Self {
        let [
            up,
            down,
            left,
            right,
            confirm,
            back,
            menu,
            options,
            filter,
            previous,
            next,
        ] = lists.map(|l| l.iter().map(|s| (*s).to_owned()).collect());
        Self {
            up,
            down,
            left,
            right,
            confirm,
            back,
            menu,
            options,
            filter,
            previous,
            next,
        }
    }

    /// `(action, bound names)` pairs, in a stable order.
    pub fn actions(&self) -> [(&'static str, &[String]); ACTIONS] {
        [
            ("up", &self.up),
            ("down", &self.down),
            ("left", &self.left),
            ("right", &self.right),
            ("confirm", &self.confirm),
            ("back", &self.back),
            ("menu", &self.menu),
            ("options", &self.options),
            ("filter", &self.filter),
            ("previous", &self.previous),
            ("next", &self.next),
        ]
    }

    fn validate(&self, device: &str) -> Result<(), String> {
        for (action, names) in self.actions() {
            if names.is_empty() {
                return Err(format!("`{device}.{action}` needs at least one binding"));
            }
            if names.iter().any(|n| n.trim().is_empty()) {
                return Err(format!("`{device}.{action}` contains an empty name"));
            }
        }
        Ok(())
    }
}

/// User-written bindings table: actions left out keep the device default.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartialBindings {
    up: Option<Vec<String>>,
    down: Option<Vec<String>>,
    left: Option<Vec<String>>,
    right: Option<Vec<String>>,
    confirm: Option<Vec<String>>,
    back: Option<Vec<String>>,
    menu: Option<Vec<String>>,
    options: Option<Vec<String>>,
    filter: Option<Vec<String>>,
    previous: Option<Vec<String>>,
    next: Option<Vec<String>>,
}

impl PartialBindings {
    fn over(self, d: Bindings) -> Bindings {
        Bindings {
            up: self.up.unwrap_or(d.up),
            down: self.down.unwrap_or(d.down),
            left: self.left.unwrap_or(d.left),
            right: self.right.unwrap_or(d.right),
            confirm: self.confirm.unwrap_or(d.confirm),
            back: self.back.unwrap_or(d.back),
            menu: self.menu.unwrap_or(d.menu),
            options: self.options.unwrap_or(d.options),
            filter: self.filter.unwrap_or(d.filter),
            previous: self.previous.unwrap_or(d.previous),
            next: self.next.unwrap_or(d.next),
        }
    }
}

fn keyboard_bindings<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Bindings, D::Error> {
    PartialBindings::deserialize(d).map(|p| p.over(Bindings::keyboard()))
}

fn gamepad_bindings<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Bindings, D::Error> {
    PartialBindings::deserialize(d).map(|p| p.over(Bindings::gamepad()))
}

/// Checks `Mod+Mod+Key` syntax: known modifiers, exactly one final non-modifier key.
fn validate_shortcut(shortcut: &str) -> Result<(), String> {
    let parts: Vec<&str> = shortcut.split('+').map(str::trim).collect();
    let (key, mods) = parts.split_last().ok_or("empty shortcut")?;
    let bad = || format!("shortcut `{shortcut}` must look like `Ctrl+Alt+Escape`");
    if key.is_empty() || MODIFIERS.contains(key) {
        return Err(bad());
    }
    if mods.iter().any(|m| !MODIFIERS.contains(m)) {
        return Err(bad());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert!(Input::default().validate().is_ok());
    }

    #[test]
    fn shortcut_syntax() {
        for ok in ["Ctrl+Alt+Escape", "F12", "Super + Q"] {
            assert!(validate_shortcut(ok).is_ok(), "{ok}");
        }
        for bad in ["", "Ctrl+Alt", "Ctrl++", "Hyper+Q", "Ctrl+"] {
            assert!(validate_shortcut(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn hold_and_repeat_ranges() {
        let input = Input {
            emergency_exit_hold_ms: 100,
            ..Input::default()
        };
        assert!(input.validate().unwrap_err().contains("hold"));
        let input = Input {
            repeat_interval_ms: 0,
            ..Input::default()
        };
        assert!(input.validate().unwrap_err().contains("repeat_interval_ms"));
    }

    #[test]
    fn empty_gamepad_combo_disables_it() {
        let mut input = Input::default();
        input.emergency_exit_gamepad.clear();
        assert!(input.validate().is_ok());
        input.guide = vec![" ".into()];
        assert!(input.validate().is_err());
    }

    #[test]
    fn empty_binding_list_is_rejected() {
        let mut input = Input::default();
        input.gamepad.back.clear();
        assert!(input.validate().unwrap_err().contains("gamepad.back"));
    }
}
