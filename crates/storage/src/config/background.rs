//! `[background]` section of `config.toml` (`Background`): the icon shown at login and the gamepad
//! combo that starts console mode while lico is closed. Button names are stored as text; the
//! `input` crate maps them. Must not start anything.

use serde::{Deserialize, Serialize};

use super::Section;
use super::input::HOLD_RANGE_MS;

/// `[background]`: what stays active while no lico window is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Background {
    /// Icon next to the clock from login on (never a window).
    pub start_at_login: bool,
    /// The gamepad combo starts console mode.
    pub gamepad_start: bool,
    /// Buttons held together (kept while `gamepad_start` is off).
    pub gamepad_buttons: Vec<String>,
    /// How long they must be held, in milliseconds.
    pub gamepad_hold_ms: u64,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            start_at_login: false,
            gamepad_start: false,
            gamepad_buttons: vec!["Select".into(), "Start".into()],
            gamepad_hold_ms: 2_000,
        }
    }
}

impl Background {
    /// Whether something must run from login on.
    pub fn needed(&self) -> bool {
        self.start_at_login || self.gamepad_start
    }
}

impl Section for Background {
    const NAME: &'static str = "background";

    fn validate(&self) -> Result<(), String> {
        if !HOLD_RANGE_MS.contains(&self.gamepad_hold_ms) {
            return Err(format!(
                "`gamepad_hold_ms` must be between {} and {}",
                HOLD_RANGE_MS.start(),
                HOLD_RANGE_MS.end()
            ));
        }
        if self.gamepad_buttons.iter().any(|n| n.trim().is_empty()) {
            return Err("gamepad button names must not be empty".into());
        }
        // One button alone would start console mode in the middle of any game.
        if self.gamepad_start && self.gamepad_buttons.len() < 2 {
            return Err("`gamepad_buttons` needs at least two buttons".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_runs_by_default() {
        let b = Background::default();
        assert!(b.validate().is_ok());
        assert!(!b.needed());
    }

    #[test]
    fn bad_combos_are_refused() {
        let on = Background {
            gamepad_start: true,
            ..Background::default()
        };
        assert!(on.validate().is_ok() && on.needed());
        let single = Background {
            gamepad_buttons: vec!["Start".into()],
            ..on.clone()
        };
        assert!(single.validate().is_err());
        let short = Background {
            gamepad_hold_ms: 10,
            ..on
        };
        assert!(short.validate().unwrap_err().contains("hold"));
    }
}
