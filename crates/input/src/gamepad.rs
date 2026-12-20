//! Gamepad navigation thread (gilrs): buttons and left stick → `NavAction`s with hold-to-repeat,
//! hot-plug and battery events. Blocks in `next_event_blocking` (epoll), waking only for events
//! or a pending repeat: no polling. Guide and the emergency combo are not handled here (`guide`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use gilrs::{EventType, GamepadId, Gilrs, PowerInfo};

use crate::action::{Battery, InputEvent, Origin};
use crate::bindings::{GamepadMap, RepeatTiming};
use crate::error::InputError;
use crate::pad::{PadButton, StickState, is_steam_virtual};
use crate::timing::Repeater;

/// Called when a pad is plugged in (lets the Guide listener open the new device).
pub type OnConnect = Box<dyn Fn() + Send>;

/// Starts the gamepad thread. Fails if gilrs cannot start (no udev, etc.).
pub fn spawn(
    map: GamepadMap,
    timing: RepeatTiming,
    events: Sender<InputEvent>,
    paused: Arc<AtomicBool>,
    on_connect: OnConnect,
) -> Result<JoinHandle<()>, InputError> {
    let (ready_tx, ready_rx) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("lico-gamepad".into())
        .spawn(move || {
            // Gilrs is created inside the thread: it is not `Send`.
            let gilrs = match Gilrs::new() {
                Ok(gilrs) => {
                    let _ = ready_tx.send(Ok(()));
                    gilrs
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(err.to_string()));
                    return;
                }
            };
            Worker {
                gilrs,
                map,
                repeater: Repeater::new(timing.delay, timing.interval),
                sticks: HashMap::new(),
                batteries: HashMap::new(),
                known: HashSet::new(),
                ignored: HashSet::new(),
                events,
                paused,
                on_connect,
            }
            .run();
        })
        .map_err(InputError::Thread)?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(handle),
        Ok(Err(reason)) => Err(InputError::Gamepad(reason)),
        Err(_) => Err(InputError::Gamepad("gamepad thread stopped".into())),
    }
}

struct Worker {
    gilrs: Gilrs,
    map: GamepadMap,
    repeater: Repeater<GamepadId>,
    sticks: HashMap<GamepadId, StickState>,
    batteries: HashMap<GamepadId, Battery>,
    known: HashSet<GamepadId>,
    /// Steam Input virtual pads: their events are dropped.
    ignored: HashSet<GamepadId>,
    events: Sender<InputEvent>,
    paused: Arc<AtomicBool>,
    on_connect: OnConnect,
}

impl Worker {
    fn run(mut self) {
        let present: Vec<GamepadId> = self.gilrs.gamepads().map(|(id, _)| id).collect();
        for id in present {
            if !self.connected(id) {
                return;
            }
        }
        loop {
            let timeout = self
                .repeater
                .deadline()
                .map(|d| d.saturating_duration_since(Instant::now()));
            if let Some(event) = self.gilrs.next_event_blocking(timeout)
                && !self.handle(event.id, event.event)
            {
                return;
            }
            if let Some(action) = self.repeater.fire(Instant::now()) {
                let repeat = InputEvent::Action {
                    action,
                    origin: Origin::Gamepad,
                    repeat: true,
                };
                if self.events.send(repeat).is_err() {
                    return;
                }
            }
        }
    }

    /// Handles one gilrs event; false when the receiver is gone (thread must stop).
    fn handle(&mut self, id: GamepadId, event: EventType) -> bool {
        if self.ignored.contains(&id) {
            if event == EventType::Disconnected {
                self.ignored.remove(&id);
            }
            return true;
        }
        match event {
            EventType::Connected => self.connected(id),
            EventType::Disconnected => {
                self.known.remove(&id);
                self.sticks.remove(&id);
                self.batteries.remove(&id);
                self.repeater.clear();
                tracing::info!(id = usize::from(id), "gamepad disconnected");
                self.send(InputEvent::GamepadDisconnected { id: id.into() })
            }
            EventType::ButtonPressed(button, _) => {
                PadButton::from_gilrs(button).is_none_or(|b| self.button(id, b, true))
                    && self.check_battery(id)
            }
            EventType::ButtonReleased(button, _) => {
                PadButton::from_gilrs(button).is_none_or(|b| self.button(id, b, false))
            }
            EventType::AxisChanged(axis, value, _) => {
                let changes = self.sticks.entry(id).or_default().update(axis, value);
                changes
                    .into_iter()
                    .all(|(b, pressed)| self.button(id, b, pressed))
            }
            _ => true,
        }
    }

    fn connected(&mut self, id: GamepadId) -> bool {
        if !self.known.insert(id) {
            return true;
        }
        let pad = self.gilrs.gamepad(id);
        let name = pad.name().to_owned();
        if let (Some(vendor), Some(product)) = (pad.vendor_id(), pad.product_id())
            && is_steam_virtual(vendor, product)
        {
            tracing::debug!(%name, "ignoring Steam Input virtual pad");
            self.known.remove(&id);
            self.ignored.insert(id);
            return true;
        }
        let battery = battery(pad.power_info());
        self.batteries.insert(id, battery);
        tracing::info!(id = usize::from(id), %name, ?battery, "gamepad connected");
        (self.on_connect)();
        self.send(InputEvent::GamepadConnected {
            id: id.into(),
            name,
            battery,
        })
    }

    fn button(&mut self, id: GamepadId, button: PadButton, pressed: bool) -> bool {
        if self.paused.load(Ordering::Relaxed) {
            self.repeater.clear();
            return true;
        }
        let now = Instant::now();
        for &action in self.map.actions(button) {
            if pressed {
                self.repeater.press(id, action, now);
                if !self.send(InputEvent::press(action, Origin::Gamepad)) {
                    return false;
                }
            } else {
                self.repeater.release(id, action);
            }
        }
        true
    }

    /// Battery is read on button presses only: reading it costs a sysfs access.
    fn check_battery(&mut self, id: GamepadId) -> bool {
        let now = battery(self.gilrs.gamepad(id).power_info());
        if self.batteries.insert(id, now) == Some(now) {
            return true;
        }
        self.send(InputEvent::BatteryChanged {
            id: id.into(),
            battery: now,
        })
    }

    fn send(&self, event: InputEvent) -> bool {
        self.events.send(event).is_ok()
    }
}

fn battery(info: PowerInfo) -> Battery {
    match info {
        PowerInfo::Unknown => Battery::Unknown,
        PowerInfo::Wired => Battery::Wired,
        PowerInfo::Discharging(p) => Battery::Discharging(p),
        PowerInfo::Charging(p) => Battery::Charging(p),
        PowerInfo::Charged => Battery::Charged,
    }
}
