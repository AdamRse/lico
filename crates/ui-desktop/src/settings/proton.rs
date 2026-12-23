//! "Proton" panel (`ProtonPage`): the switches letting lico manage GE-Proton builds and download
//! them during games (saved at once), the build in use and the running download. Must not download anything itself.

use std::rc::Rc;
use std::sync::Arc;

use lico_core::services::ProtonControl;
use slint::ComponentHandle;

use super::SettingsStore;
use crate::generated::{DesktopWindow, ProtonPage};
use crate::library::{proton_build, proton_download};

/// Fills the panel and connects it; without `proton` it stays hidden.
pub fn connect(
    ui: &DesktopWindow,
    store: &Rc<dyn SettingsStore>,
    proton: Option<&Arc<dyn ProtonControl>>,
) {
    let page = ui.global::<ProtonPage>();
    let Some(proton) = proton else { return };
    page.set_available(true);
    page.set_auto(store.proton_auto());
    page.set_during_games(store.proton_during_games());
    let (weak, control) = (ui.as_weak(), Arc::clone(proton));
    page.on_refresh(move || {
        if let Some(ui) = weak.upgrade() {
            let (page, status) = (ui.global::<ProtonPage>(), control.status());
            page.set_current(proton_build(status.recommended.as_ref()));
            page.set_download(proton_download(status.download.as_ref()));
        }
    });
    page.invoke_refresh();
    let (weak, control, s) = (ui.as_weak(), Arc::clone(proton), Rc::clone(store));
    page.on_auto_changed(move |on| {
        let Some(ui) = weak.upgrade() else { return };
        let page = ui.global::<ProtonPage>();
        match s.set_proton_auto(on) {
            Ok(()) => {
                tracing::info!(on, "automatic Proton saved");
                page.set_error("".into());
                control.wake();
            }
            Err(err) => {
                page.set_auto(!on);
                page.set_error(err.as_str().into());
            }
        }
    });
    let (weak, control, s) = (ui.as_weak(), Arc::clone(proton), Rc::clone(store));
    page.on_during_games_changed(move |on| {
        let Some(ui) = weak.upgrade() else { return };
        let page = ui.global::<ProtonPage>();
        match s.set_proton_during_games(on) {
            Ok(()) => {
                tracing::info!(on, "Proton downloads during games saved");
                page.set_error("".into());
                control.wake();
            }
            Err(err) => {
                page.set_during_games(!on);
                page.set_error(err.as_str().into());
            }
        }
    });
    let weak = ui.as_weak();
    proton.listen(Box::new(move || {
        // Fails only when the window is closing.
        let _ = weak.upgrade_in_event_loop(|ui| ui.global::<ProtonPage>().invoke_refresh());
    }));
}
