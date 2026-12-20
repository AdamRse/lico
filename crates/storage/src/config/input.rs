//! `[input]` section: emergency exit shortcut and keyboard/gamepad bindings per navigation action.
//! Key and button names are stored as text; the `input` crate maps them to real events.
//! Must not depend on gilrs or any input library.

use serde::{Deserialize, Serialize};

use super::Section;

/// Keyboard modifiers accepted in shortcuts.
const MODIFIERS: [&str; 4] = ["Ctrl", "Alt", "Shift", "Super"];

/// `[input]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    /// Keyboard shortcut that always leaves console mode (`Ctrl+Alt+Escape`).
    pub emergency_exit: String,
    #[serde(deserialize_with = "keyboard_bindings")]
    pub keyboard: Bindings,
    #[serde(deserialize_with = "gamepad_bindings")]
    pub gamepad: Bindings,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            emergency_exit: "Ctrl+Alt+Escape".into(),
            keyboard: Bindings::keyboard(),
            gamepad: Bindings::gamepad(),
        }
    }
}

impl Section for Input {
    const NAME: &'static str = "input";

    fn validate(&self) -> Result<(), String> {
        validate_shortcut(&self.emergency_exit)?;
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
}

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
        ])
    }

    /// Default gamepad bindings (gilrs button names, Xbox layout: South = A, East = B).
    pub fn gamepad() -> Self {
        Self::from_lists([
            &["DPadUp"],
            &["DPadDown"],
            &["DPadLeft"],
            &["DPadRight"],
            &["South"],
            &["East"],
            &["Start"],
        ])
    }

    fn from_lists(lists: [&[&str]; 7]) -> Self {
        let [up, down, left, right, confirm, back, menu] =
            lists.map(|l| l.iter().map(|s| (*s).to_owned()).collect());
        Self {
            up,
            down,
            left,
            right,
            confirm,
            back,
            menu,
        }
    }

    /// `(action, bound names)` pairs, in a stable order.
    pub fn actions(&self) -> [(&'static str, &[String]); 7] {
        [
            ("up", &self.up),
            ("down", &self.down),
            ("left", &self.left),
            ("right", &self.right),
            ("confirm", &self.confirm),
            ("back", &self.back),
            ("menu", &self.menu),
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
    fn empty_binding_list_is_rejected() {
        let mut input = Input::default();
        input.gamepad.back.clear();
        assert!(input.validate().unwrap_err().contains("gamepad.back"));
    }
}
