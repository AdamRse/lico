//! Settings section logic: emergency exit combo <-> combo box indexes, and the validation rule
//! (enabled combo = at least two different buttons). Pure; the store is a trait implemented by
//! the app (config file).

pub use crate::nas_form::NasSettings;

/// Config names of the selectable buttons with their label (index 0 = none).
pub const BUTTONS: [(&str, &str); 14] = [
    ("", "—"),
    ("Select", "View"),
    ("Start", "Menu"),
    ("Mode", "Xbox"),
    ("LeftTrigger", "LB"),
    ("RightTrigger", "RB"),
    ("LeftTrigger2", "LT"),
    ("RightTrigger2", "RT"),
    ("LeftThumb", "L3"),
    ("RightThumb", "R3"),
    ("South", "A"),
    ("East", "B"),
    ("West", "X"),
    ("North", "Y"),
];

/// Emergency exit settings as stored in `[input]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmergencyExit {
    /// Gamepad buttons held together; empty = disabled.
    pub buttons: Vec<String>,
    pub hold_ms: u64,
    /// Keyboard shortcut (shown, not edited here).
    pub keyboard: String,
}

/// API keys of the online artwork sources as stored in `[metadata]` (empty = not set).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiKeys {
    pub steamgriddb: String,
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
}

/// Reads and writes lico settings (implemented by the app on `config.toml`).
pub trait SettingsStore {
    /// Current emergency exit settings.
    fn emergency_exit(&self) -> EmergencyExit;
    /// Saves the gamepad combo and hold time; the error is shown to the user.
    fn set_emergency_exit(&self, buttons: &[String], hold_ms: u64) -> Result<(), String>;
    /// Current artwork API keys.
    fn api_keys(&self) -> ApiKeys;
    /// Saves the artwork API keys (trimmed); the error is shown to the user.
    fn set_api_keys(&self, keys: &ApiKeys) -> Result<(), String>;
    /// Whether console mode uses the dedicated session (else on top of the desktop).
    fn dedicated_session(&self) -> bool;
    /// Saves the switch method; the error is shown to the user.
    fn set_dedicated_session(&self, on: bool) -> Result<(), String>;
    /// Current NAS settings.
    fn nas(&self) -> NasSettings;
    /// Saves the NAS settings; the error is shown to the user.
    fn set_nas(&self, settings: &NasSettings) -> Result<(), String>;
}

/// What the form shows: enabled flag, three combo indexes, hold in whole seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComboForm {
    pub enabled: bool,
    pub indexes: [usize; 3],
    pub hold_seconds: u64,
}

/// Why the form cannot be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormError {
    /// Fewer than two different buttons while enabled.
    TooFewButtons,
}

impl ComboForm {
    /// Form values for the stored settings (unknown names show as "none").
    pub fn from_settings(settings: &EmergencyExit) -> Self {
        let mut indexes = [0; 3];
        for (slot, name) in indexes.iter_mut().zip(&settings.buttons) {
            *slot = BUTTONS
                .iter()
                .position(|(n, _)| n.eq_ignore_ascii_case(name))
                .unwrap_or(0);
        }
        Self {
            enabled: !settings.buttons.is_empty(),
            indexes,
            hold_seconds: settings.hold_ms.div_ceil(1000).clamp(1, 10),
        }
    }

    /// Buttons and hold time to store.
    pub fn to_settings(self) -> Result<(Vec<String>, u64), FormError> {
        let hold_ms = self.hold_seconds.clamp(1, 10) * 1000;
        if !self.enabled {
            return Ok((Vec::new(), hold_ms));
        }
        let mut buttons: Vec<String> = Vec::new();
        for i in self.indexes {
            let name = BUTTONS.get(i).map_or("", |(n, _)| n);
            if !name.is_empty() && !buttons.iter().any(|b| b == name) {
                buttons.push(name.to_owned());
            }
        }
        if buttons.len() < 2 {
            return Err(FormError::TooFewButtons);
        }
        Ok((buttons, hold_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(buttons: &[&str], hold_ms: u64) -> EmergencyExit {
        EmergencyExit {
            buttons: buttons.iter().map(|b| (*b).to_owned()).collect(),
            hold_ms,
            keyboard: "Ctrl+Alt+Escape".into(),
        }
    }

    #[test]
    fn default_combo_round_trips() {
        let form = ComboForm::from_settings(&settings(&["Select", "Start"], 3000));
        assert_eq!(form.indexes, [1, 2, 0]);
        assert_eq!(form.hold_seconds, 3);
        assert_eq!(
            form.to_settings(),
            Ok((vec!["Select".into(), "Start".into()], 3000))
        );
    }

    #[test]
    fn disabled_combo_is_empty() {
        let form = ComboForm::from_settings(&settings(&[], 2500));
        assert!(!form.enabled);
        assert_eq!(form.hold_seconds, 3);
        assert_eq!(form.to_settings(), Ok((Vec::new(), 3000)));
    }

    #[test]
    fn needs_two_different_buttons() {
        let mut form = ComboForm::from_settings(&settings(&["Select", "Start"], 3000));
        form.indexes = [1, 1, 0];
        assert_eq!(form.to_settings(), Err(FormError::TooFewButtons));
        form.indexes = [1, 0, 5];
        assert_eq!(
            form.to_settings().unwrap().0,
            vec!["Select", "RightTrigger"]
        );
    }

    #[test]
    fn unknown_names_show_as_none_and_hold_is_clamped() {
        let form = ComboForm::from_settings(&settings(&["Paddle1", "start"], 60_000));
        assert_eq!(form.indexes, [0, 2, 0]);
        assert_eq!(form.hold_seconds, 10);
    }

    #[test]
    fn button_names_are_known_to_the_input_layer() {
        for (name, _) in BUTTONS.iter().skip(1) {
            assert!(input::pad::PadButton::parse(name).is_some(), "{name}");
        }
    }
}
