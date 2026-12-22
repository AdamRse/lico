//! "Startup" panel (`StartupPage`): lico at login and the gamepad combo that starts console
//! mode. Button rules are in `combo`. Must not start anything: `SettingsStore` does.

use std::rc::Rc;

use slint::{ComponentHandle, SharedString};

use super::combo::{BUTTONS, ComboForm, FormError, LAUNCH_BUTTONS};
use super::{BackgroundSettings, SettingsStore, index};
use crate::bind::model;
use crate::generated::{DesktopWindow, StartupPage};

/// Fills the panel and connects its "Save" button.
pub fn connect(ui: &DesktopWindow, store: &Rc<dyn SettingsStore>) {
    let page = ui.global::<StartupPage>();
    let names: Vec<SharedString> = BUTTONS[..LAUNCH_BUTTONS]
        .iter()
        .map(|(_, label)| (*label).into())
        .collect();
    page.set_button_names(model(names));
    let settings = store.background();
    let form = ComboForm::from_settings(&settings.buttons, settings.hold_ms);
    page.set_start_at_login(settings.start_at_login);
    page.set_combo_enabled(settings.gamepad_start);
    page.set_button_1(index(form.indexes[0]));
    page.set_button_2(index(form.indexes[1]));
    page.set_button_3(index(form.indexes[2]));
    page.set_hold_seconds(i32::try_from(form.hold_seconds).unwrap_or(2));
    let (weak, store) = (ui.as_weak(), Rc::clone(store));
    page.on_save(move || {
        if let Some(ui) = weak.upgrade() {
            save(&ui, store.as_ref());
        }
    });
}

fn save(ui: &DesktopWindow, store: &dyn SettingsStore) {
    let page = ui.global::<StartupPage>();
    let slot = |i: i32| usize::try_from(i).unwrap_or(0);
    let gamepad_start = page.get_combo_enabled();
    let form = ComboForm {
        enabled: true,
        indexes: [
            slot(page.get_button_1()),
            slot(page.get_button_2()),
            slot(page.get_button_3()),
        ],
        hold_seconds: u64::try_from(page.get_hold_seconds()).unwrap_or(2),
    };
    let (buttons, hold_ms) = match form.to_settings() {
        Ok(values) => values,
        Err(FormError::TooFewButtons) if gamepad_start => {
            page.set_status(2);
            return;
        }
        // Turned off: an unfinished choice is dropped, the saved buttons stay.
        Err(FormError::TooFewButtons) => {
            let saved = store.background();
            (saved.buttons, saved.hold_ms)
        }
    };
    let settings = BackgroundSettings {
        start_at_login: page.get_start_at_login(),
        gamepad_start,
        buttons,
        hold_ms,
    };
    match store.set_background(&settings) {
        Ok(()) => page.set_status(1),
        Err(err) => {
            page.set_detail(err.as_str().into());
            page.set_status(3);
        }
    }
}
