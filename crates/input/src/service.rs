//! `InputService`: starts the gamepad and Guide threads from the `[input]` config, sending to the
//! event channel the caller owns (shared with the IPC server), plus a synchronous keyboard mapper. Gamepad failures are logged and
//! never stop lico (keyboard keeps working).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use storage::config::Input;

use crate::action::{InputEvent, NavAction};
use crate::bindings::{BindingError, GamepadMap, KeyboardMap, RepeatTiming, SystemButtons};
use crate::gamepad;
use crate::guide::{self, GuideListener};
use crate::keys::{Key, Modifiers};

/// Running input layer.
#[derive(Debug)]
pub struct InputService {
    keyboard: KeyboardMap,
    paused: Arc<AtomicBool>,
    events: Sender<InputEvent>,
}

impl InputService {
    /// Starts gamepad navigation and the Guide listener, sending their events to `events`.
    pub fn start(input: &Input, events: Sender<InputEvent>) -> Self {
        let (keyboard, mut errors) = KeyboardMap::new(input);
        let (pad_map, pad_errors) = GamepadMap::new(input);
        let (system, system_errors) = SystemButtons::new(input);
        errors.extend(pad_errors);
        errors.extend(system_errors);
        log_errors(&errors);

        let guide = GuideListener::spawn(system, events.clone(), guide::default_dev_dir().into())
            .inspect_err(|err| tracing::warn!(%err, "Guide button listener unavailable"))
            .ok();
        let paused = Arc::new(AtomicBool::new(false));
        let on_connect: gamepad::OnConnect = Box::new(move || {
            if let Some(guide) = &guide {
                guide.rescan();
            }
        });
        if let Err(err) = gamepad::spawn(
            pad_map,
            RepeatTiming::new(input),
            events.clone(),
            Arc::clone(&paused),
            on_connect,
        ) {
            tracing::warn!(%err, "gamepad navigation unavailable, keyboard only");
        }
        Self {
            keyboard,
            paused,
            events,
        }
    }

    /// Maps a key press from the UI (text of a Slint `KeyEvent`) to navigation actions.
    pub fn keyboard_actions(&self, slint_text: &str, modifiers: Modifiers) -> Vec<NavAction> {
        Key::from_slint_text(slint_text)
            .map(|key| self.keyboard.actions(key, modifiers))
            .unwrap_or_default()
    }

    /// While a game runs, gamepad navigation is paused (Guide and emergency exit stay active).
    pub fn set_navigation_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    /// Sender for other producers (IPC server, tests).
    pub fn sender(&self) -> Sender<InputEvent> {
        self.events.clone()
    }
}

fn log_errors(errors: &[BindingError]) {
    for err in errors {
        tracing::warn!(%err, "input binding ignored");
    }
}
