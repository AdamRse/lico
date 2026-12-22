//! Input layer: gamepad (gilrs) and keyboard mapped to unified `NavAction`s, evdev Guide and
//! emergency-combo listener, single-instance IPC (`lico --action`). Entry point: `InputService`.
//! Everything is event-driven (blocking threads + channels, no polling loop).
//! Must not depend on any UI crate: keyboard events arrive as Slint key text (`keys`).

pub mod action;
pub mod bindings;
pub mod error;
mod gamepad;
pub mod guide;
pub mod ipc;
pub mod keys;
pub mod launch;
pub mod pad;
mod service;
pub mod timing;

pub use action::{Battery, InputEvent, NavAction, Origin, RemoteCommand};
pub use error::InputError;
pub use keys::{Key, Modifiers};
pub use service::InputService;
