//! Console mode UI (gamepad-first, fullscreen): library grid with filters and recent games,
//! game page, global (Guide) menu, settings, confirmations.
//! `library` and `state` are pure logic; `shell` binds them to the Slint window.
//! Must not do I/O itself; talks to services through core traits.

pub mod library;
pub mod state;
