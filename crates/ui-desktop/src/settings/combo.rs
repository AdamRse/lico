//! Gamepad combo form (emergency exit, start of console mode): combo <-> combo box indexes, and the
//! validation rule (enabled combo = at least two different buttons). Pure (no Slint, no I/O).

/// Config names of the selectable buttons with their label (index 0 = none).
pub const BUTTONS: [(&str, &str); 14] = [
    ("", "—"),
    ("Select", "View"),
    ("Start", "Menu"),
    ("Mode", "Xbox"),
    ("LeftTrigger", "LB"),
    ("RightTrigger", "RB"),
    ("LeftThumb", "L3"),
    ("RightThumb", "R3"),
    ("South", "A"),
    ("East", "B"),
    ("West", "X"),
    ("North", "Y"),
    ("LeftTrigger2", "LT"),
    ("RightTrigger2", "RT"),
];

/// How many of `BUTTONS` can start console mode: not LT and RT, which Xbox pads report as axes
/// that the background listener does not read.
pub const LAUNCH_BUTTONS: usize = 12;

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
    pub fn from_settings(buttons: &[String], hold_ms: u64) -> Self {
        let mut indexes = [0; 3];
        for (slot, name) in indexes.iter_mut().zip(buttons) {
            *slot = BUTTONS
                .iter()
                .position(|(n, _)| n.eq_ignore_ascii_case(name))
                .unwrap_or(0);
        }
        Self {
            enabled: !buttons.is_empty(),
            indexes,
            hold_seconds: hold_ms.div_ceil(1000).clamp(1, 10),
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

    fn form(buttons: &[&str], hold_ms: u64) -> ComboForm {
        let buttons: Vec<String> = buttons.iter().map(|b| (*b).to_owned()).collect();
        ComboForm::from_settings(&buttons, hold_ms)
    }

    #[test]
    fn default_combo_round_trips() {
        let form = form(&["Select", "Start"], 3000);
        assert_eq!(form.indexes, [1, 2, 0]);
        assert_eq!(form.hold_seconds, 3);
        assert_eq!(
            form.to_settings(),
            Ok((vec!["Select".into(), "Start".into()], 3000))
        );
    }

    #[test]
    fn disabled_combo_is_empty() {
        let form = form(&[], 2500);
        assert!(!form.enabled);
        assert_eq!(form.hold_seconds, 3);
        assert_eq!(form.to_settings(), Ok((Vec::new(), 3000)));
    }

    #[test]
    fn needs_two_different_buttons() {
        let mut form = form(&["Select", "Start"], 3000);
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
        let form = form(&["Paddle1", "start"], 60_000);
        assert_eq!(form.indexes, [0, 2, 0]);
        assert_eq!(form.hold_seconds, 10);
    }

    #[test]
    fn button_names_are_known_to_the_input_layer() {
        for (name, _) in BUTTONS.iter().skip(1) {
            assert!(input::pad::PadButton::parse(name).is_some(), "{name}");
        }
        let launch = &BUTTONS[..LAUNCH_BUTTONS];
        assert!(launch.iter().all(|(name, _)| !name.ends_with("Trigger2")));
    }
}
