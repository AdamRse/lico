//! Settings section: start at login and by gamepad (`background`), emergency exit form (rules in `combo`), Proton builds (`proton`), artwork API keys, switch method and
//! the "switch to console mode" button. Everything is read and saved through `SettingsStore`.

mod background;
mod combo;
#[cfg(test)]
pub mod fake;
mod proton;
mod store;

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lico_core::services::ProtonControl;
use slint::{ComponentHandle, SharedString};

use crate::bind::model;
use crate::generated::{DesktopWindow, ModeSwitch, SettingsPage};
use combo::{BUTTONS, ComboForm, FormError};
pub use store::{ApiKeys, BackgroundSettings, EmergencyExit, NasSettings, SettingsStore};

/// Fills the section and connects its "Save" buttons.
pub fn connect(
    ui: &DesktopWindow,
    store: &Rc<dyn SettingsStore>,
    proton: Option<&Arc<dyn ProtonControl>>,
) {
    load(ui, store.as_ref());
    background::connect(ui, store);
    proton::connect(ui, store, proton);
    let page = ui.global::<SettingsPage>();
    let (weak, s) = (ui.as_weak(), Rc::clone(store));
    page.on_save_combo(move || {
        if let Some(ui) = weak.upgrade() {
            save_combo(&ui, s.as_ref());
        }
    });
    let (weak, s) = (ui.as_weak(), Rc::clone(store));
    page.on_save_keys(move || {
        if let Some(ui) = weak.upgrade() {
            save_keys(&ui, s.as_ref());
        }
    });
}

/// What the dedicated session would do if chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DedicatedState {
    /// Works: switching closes the desktop.
    Usable,
    /// The console's screen would stay black: lico runs on top of the desktop instead.
    BlackScreen,
    /// Not possible on this PC: on top of the desktop too.
    Unavailable,
}

/// The "switch to console mode" button (ends the window with `console` set) and the switch
/// method and performance settings (saved at once).
pub fn connect_mode_switch(
    ui: &DesktopWindow,
    store: &Rc<dyn SettingsStore>,
    state: Rc<dyn Fn() -> DedicatedState>,
    console: Arc<AtomicBool>,
) {
    let switch = ui.global::<ModeSwitch>();
    let method = if store.dedicated_session() { 0 } else { 1 };
    switch.set_method(method);
    // The state is asked only when it matters: it lists the screens (~70 ms).
    let show = move |switch: &ModeSwitch, method: i32| {
        let state = (method == 0).then(|| state());
        switch.set_closes_apps(state == Some(DedicatedState::Usable));
        switch.set_black_screen(state == Some(DedicatedState::BlackScreen));
    };
    show(&switch, method);
    let show = Rc::new(show);
    let (weak, refresh) = (ui.as_weak(), Rc::clone(&show));
    switch.on_refresh(move || {
        if let Some(ui) = weak.upgrade() {
            let switch = ui.global::<ModeSwitch>();
            refresh(&switch, switch.get_method());
        }
    });
    switch.on_switch_now(move || {
        tracing::info!("switch to console mode asked from the desktop window");
        console.store(true, Ordering::SeqCst);
        let _ = slint::quit_event_loop();
    });
    switch.set_performance(store.performance_mode());
    let (weak, s) = (ui.as_weak(), Rc::clone(store));
    switch.on_performance_changed(move |on| {
        let Some(ui) = weak.upgrade() else { return };
        let switch = ui.global::<ModeSwitch>();
        let result = s.set_performance_mode(on);
        if result.is_err() {
            switch.set_performance(!on);
        } else {
            tracing::info!(on, "performance mode saved");
        }
        switch.set_performance_error(result.err().unwrap_or_default().as_str().into());
    });
    let weak = ui.as_weak();
    let s = Rc::clone(store);
    switch.on_method_changed(move |method| {
        let Some(ui) = weak.upgrade() else { return };
        let switch = ui.global::<ModeSwitch>();
        show(&switch, method);
        match s.set_dedicated_session(method == 0) {
            Ok(()) => {
                tracing::info!(dedicated = method == 0, "switch method saved");
                switch.set_method_status(1);
            }
            Err(err) => {
                switch.set_method_detail(err.as_str().into());
                switch.set_method_status(2);
            }
        }
    });
}

fn load(ui: &DesktopWindow, store: &dyn SettingsStore) {
    let page = ui.global::<SettingsPage>();
    let settings = store.emergency_exit();
    let names: Vec<SharedString> = BUTTONS.iter().map(|(_, label)| (*label).into()).collect();
    page.set_button_names(model(names));
    let form = ComboForm::from_settings(&settings.buttons, settings.hold_ms);
    page.set_combo_enabled(form.enabled);
    page.set_button_1(index(form.indexes[0]));
    page.set_button_2(index(form.indexes[1]));
    page.set_button_3(index(form.indexes[2]));
    page.set_hold_seconds(i32::try_from(form.hold_seconds).unwrap_or(3));
    page.set_keyboard_shortcut(settings.keyboard.as_str().into());
    let keys = store.api_keys();
    page.set_steamgriddb_key(keys.steamgriddb.as_str().into());
    page.set_igdb_client_id(keys.igdb_client_id.as_str().into());
    page.set_igdb_client_secret(keys.igdb_client_secret.as_str().into());
}

fn save_keys(ui: &DesktopWindow, store: &dyn SettingsStore) {
    let page = ui.global::<SettingsPage>();
    let keys = ApiKeys {
        steamgriddb: page.get_steamgriddb_key().to_string(),
        igdb_client_id: page.get_igdb_client_id().to_string(),
        igdb_client_secret: page.get_igdb_client_secret().to_string(),
    };
    match store.set_api_keys(&keys) {
        Ok(()) => {
            tracing::info!("artwork API keys saved");
            page.set_keys_status(1);
        }
        Err(err) => {
            page.set_keys_detail(err.as_str().into());
            page.set_keys_status(2);
        }
    }
}

fn save_combo(ui: &DesktopWindow, store: &dyn SettingsStore) {
    let page = ui.global::<SettingsPage>();
    let slot = |i: i32| usize::try_from(i).unwrap_or(0);
    let form = ComboForm {
        enabled: page.get_combo_enabled(),
        indexes: [
            slot(page.get_button_1()),
            slot(page.get_button_2()),
            slot(page.get_button_3()),
        ],
        hold_seconds: u64::try_from(page.get_hold_seconds()).unwrap_or(3),
    };
    let status = match form.to_settings() {
        Err(FormError::TooFewButtons) => 2,
        Ok((buttons, hold_ms)) => match store.set_emergency_exit(&buttons, hold_ms) {
            Ok(()) => {
                tracing::info!(?buttons, hold_ms, "emergency exit saved");
                1
            }
            Err(err) => {
                page.set_combo_detail(err.as_str().into());
                3
            }
        },
    };
    page.set_combo_status(status);
}

fn index(i: usize) -> i32 {
    i32::try_from(i).unwrap_or(0)
}
