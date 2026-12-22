//! Events reaching the UI thread: input, game, artwork and NAS events go through one channel;
//! `invoke_pump` wakes the event loop (no polling).

use std::sync::mpsc::{Receiver, Sender};

use input::InputEvent;
use lico_core::model::{GameArt, GameSync};
use lico_core::services::{GameEvent, NasEvent};
use slint::ComponentHandle;

use super::ConsoleServices;
use crate::generated::ConsoleWindow;

/// Something for the UI thread.
pub(super) enum UiEvent {
    Input(InputEvent),
    Game(GameEvent),
    Art(Vec<GameArt>),
    /// A game's NAS state changed.
    Nas(GameSync),
}

/// Moves events of `source` to the UI thread, one thread per source (blocked on `recv`).
pub(super) fn forward<T: Send + 'static>(
    ui: &ConsoleWindow,
    source: Receiver<T>,
    sender: Sender<UiEvent>,
    wrap: fn(T) -> UiEvent,
) {
    let weak = ui.as_weak();
    let spawned = std::thread::Builder::new()
        .name("lico-ui-forward".into())
        .spawn(move || {
            while let Ok(event) = source.recv() {
                if sender.send(wrap(event)).is_err() {
                    break;
                }
                // Fails once the event loop has stopped: nothing left to wake.
                if weak.upgrade_in_event_loop(|ui| ui.invoke_pump()).is_err() {
                    break;
                }
            }
        });
    if let Err(err) = spawned {
        tracing::error!(%err, "cannot start the UI event forwarder");
    }
}

/// Moves NAS state changes to the UI thread (the NAS thread calls the listener).
pub(super) fn listen_nas(ui: &ConsoleWindow, services: &ConsoleServices, sender: Sender<UiEvent>) {
    let Some(nas) = &services.nas else {
        return;
    };
    let weak = ui.as_weak();
    nas.listen(Box::new(move |event| {
        if let NasEvent::State(sync) = event
            && sender.send(UiEvent::Nas(sync)).is_ok()
        {
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_pump());
        }
    }));
}
