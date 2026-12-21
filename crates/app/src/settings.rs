//! `SettingsStore` of the desktop UI on top of `config.toml` (comments kept, see
//! `storage::config::set_values`). Must not hold UI logic.

use std::path::PathBuf;

use storage::config::{self, EditValue};
use ui_desktop::{EmergencyExit, SettingsStore};

/// Reads and edits the config file at `file`.
pub struct ConfigSettings {
    pub file: PathBuf,
}

impl SettingsStore for ConfigSettings {
    fn emergency_exit(&self) -> EmergencyExit {
        let input = config::load_or_init(&self.file).config.input;
        EmergencyExit {
            buttons: input.emergency_exit_gamepad,
            hold_ms: input.emergency_exit_hold_ms,
            keyboard: input.emergency_exit,
        }
    }

    fn set_emergency_exit(&self, buttons: &[String], hold_ms: u64) -> Result<(), String> {
        let hold = i64::try_from(hold_ms).map_err(|e| e.to_string())?;
        config::set_values(
            &self.file,
            "input",
            &[
                (
                    "emergency_exit_gamepad",
                    EditValue::StrList(buttons.to_vec()),
                ),
                ("emergency_exit_hold_ms", EditValue::Int(hold)),
            ],
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigSettings {
            file: dir.path().join("config.toml"),
        };
        assert_eq!(store.emergency_exit().buttons, vec!["Select", "Start"]);
        store
            .set_emergency_exit(&["LeftTrigger".into(), "RightTrigger".into()], 5000)
            .unwrap();
        let read = store.emergency_exit();
        assert_eq!(read.buttons, vec!["LeftTrigger", "RightTrigger"]);
        assert_eq!(read.hold_ms, 5000);
        let text = std::fs::read_to_string(&store.file).unwrap();
        assert!(text.contains("# Keyboard shortcut that always leaves console mode."));
    }
}
