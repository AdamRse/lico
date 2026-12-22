//! `[console_setup]` section of `config.toml` (`ConsoleSetupConfig`): screens and sound used in
//! console mode, as written by the user; `setup` turns it into the core type.
//! Must not look at the real screens.

use lico_core::model::setup::{ConsoleSetup, ScreenMode, SoundChoice};
use serde::{Deserialize, Serialize};

use super::Section;

/// `[console_setup]`: screens and sound in console mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConsoleSetupConfig {
    pub enabled: bool,
    /// Plugs of the screens turned on.
    pub screens: Vec<String>,
    /// Plug of the main screen.
    pub main_screen: String,
    /// `1920x1080@60`, empty = automatic.
    pub mode: String,
    /// Empty, `screen:<plug>` or `output:<name>`.
    pub sound: String,
    pub full_volume: bool,
}

impl Default for ConsoleSetupConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            screens: Vec::new(),
            main_screen: String::new(),
            mode: String::new(),
            sound: String::new(),
            full_volume: true,
        }
    }
}

impl ConsoleSetupConfig {
    /// The setup described (values already validated; a bad one counts as unset).
    pub fn setup(&self) -> ConsoleSetup {
        ConsoleSetup {
            enabled: self.enabled,
            screens: self.screens.clone(),
            main_screen: self.main_screen.clone(),
            mode: ScreenMode::parse(&self.mode),
            sound: SoundChoice::parse(&self.sound).unwrap_or_default(),
            full_volume: self.full_volume,
        }
    }
}

/// Plug names end up in commands: letters, digits and dashes only.
fn is_plug(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

impl Section for ConsoleSetupConfig {
    const NAME: &'static str = "console_setup";

    fn validate(&self) -> Result<(), String> {
        let main = (!self.main_screen.is_empty()).then_some(&self.main_screen);
        if let Some(bad) = self.screens.iter().chain(main).find(|s| !is_plug(s)) {
            return Err(format!("`{bad}` is not a screen name like `HDMI-A-1`"));
        }
        if self.enabled && self.main_screen.is_empty() {
            return Err("`main_screen` is required when enabled".into());
        }
        if !self.mode.is_empty() && ScreenMode::parse(&self.mode).is_none() {
            return Err("`mode` must look like `1920x1080@60`".into());
        }
        match SoundChoice::parse(&self.sound) {
            None => Err("`sound` must be empty, `screen:<name>` or `output:<name>`".into()),
            Some(SoundChoice::Screen(s)) if !is_plug(&s) => {
                Err(format!("`{s}` is not a screen name like `HDMI-A-1`"))
            }
            Some(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tv() -> ConsoleSetupConfig {
        ConsoleSetupConfig {
            enabled: true,
            screens: vec!["DP-3".into()],
            main_screen: "DP-3".into(),
            mode: "1920x1080@60".into(),
            sound: "screen:DP-3".into(),
            full_volume: true,
        }
    }

    #[test]
    fn valid_values_become_a_setup() {
        assert!(tv().validate().is_ok());
        assert!(ConsoleSetupConfig::default().validate().is_ok());
        let setup = tv().setup();
        assert_eq!(setup.mode.unwrap().hz(), 60);
        assert_eq!(setup.sound, SoundChoice::Screen("DP-3".into()));
    }

    #[test]
    fn bad_values_are_refused() {
        let change = |f: fn(&mut ConsoleSetupConfig)| {
            let mut c = tv();
            f(&mut c);
            c.validate()
        };
        assert!(change(|c| c.main_screen.clear()).is_err());
        assert!(change(|c| c.main_screen = "DP-3; rm".into()).is_err());
        assert!(change(|c| c.screens.push("DP.4".into())).is_err());
        assert!(change(|c| c.mode = "4k".into()).is_err());
        assert!(change(|c| c.sound = "tv".into()).is_err());
        assert!(change(|c| c.sound = "screen:a b".into()).is_err());
    }
}
