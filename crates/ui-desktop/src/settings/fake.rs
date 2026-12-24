//! `Settings`: a `SettingsStore` for the tests of the window. Fixed values; remembers what was
//! saved, refuses the settings of console mode.

use std::cell::{Cell, RefCell};

use lico_core::model::setup::ConsoleSetup;

use super::{ApiKeys, BackgroundSettings, EmergencyExit, NasSettings, SettingsStore};

#[derive(Default)]
pub struct Settings {
    pub saved: RefCell<Vec<&'static str>>,
    pub nas_on: Cell<bool>,
    pub nas_password: RefCell<Option<String>>,
}

impl SettingsStore for Settings {
    fn emergency_exit(&self) -> EmergencyExit {
        EmergencyExit {
            buttons: vec!["Select".into(), "Start".into()],
            hold_ms: 3000,
            keyboard: "Ctrl+Alt+Escape".into(),
        }
    }
    fn set_emergency_exit(&self, _: &[String], _: u64) -> Result<(), String> {
        self.saved.borrow_mut().push("combo");
        Ok(())
    }
    fn api_keys(&self) -> ApiKeys {
        ApiKeys::default()
    }
    fn set_api_keys(&self, _: &ApiKeys) -> Result<(), String> {
        self.saved.borrow_mut().push("keys");
        Ok(())
    }
    fn dedicated_session(&self) -> bool {
        true
    }
    fn set_dedicated_session(&self, _: bool) -> Result<(), String> {
        Err("read only".into())
    }
    fn nas(&self) -> NasSettings {
        NasSettings {
            backend: "sftp".into(),
            enabled: self.nas_on.get(),
            ..NasSettings::default()
        }
    }
    fn set_nas(&self, _: &NasSettings) -> Result<(), String> {
        self.saved.borrow_mut().push("nas");
        Ok(())
    }
    fn keep_installers(&self) -> bool {
        true
    }
    fn set_keep_installers(&self, _: bool) -> Result<(), String> {
        self.saved.borrow_mut().push("keep installers");
        Ok(())
    }
    fn has_nas_password(&self) -> bool {
        self.nas_password.borrow().is_some()
    }
    fn set_nas_password(&self, password: Option<&str>) -> Result<(), String> {
        *self.nas_password.borrow_mut() = password.map(str::to_owned);
        Ok(())
    }
    fn console_setup(&self) -> ConsoleSetup {
        ConsoleSetup::default()
    }
    fn set_console_setup(&self, _: &ConsoleSetup) -> Result<(), String> {
        self.saved.borrow_mut().push("setup");
        Ok(())
    }
    fn proton_auto(&self) -> bool {
        true
    }
    fn set_proton_auto(&self, on: bool) -> Result<(), String> {
        assert!(!on);
        self.saved.borrow_mut().push("proton");
        Ok(())
    }
    fn proton_during_games(&self) -> bool {
        false
    }
    fn set_proton_during_games(&self, on: bool) -> Result<(), String> {
        assert!(on);
        self.saved.borrow_mut().push("proton in games");
        Ok(())
    }
    fn performance_mode(&self) -> bool {
        true
    }
    fn set_performance_mode(&self, _: bool) -> Result<(), String> {
        Err("read only".into())
    }
    fn background(&self) -> BackgroundSettings {
        BackgroundSettings {
            buttons: vec!["Select".into(), "Start".into()],
            hold_ms: 2000,
            ..BackgroundSettings::default()
        }
    }
    fn set_background(&self, s: &BackgroundSettings) -> Result<(), String> {
        assert_eq!(s.buttons, ["Select", "Start"], "kept while turned off");
        self.saved.borrow_mut().push("background");
        Ok(())
    }
}
