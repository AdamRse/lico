//! SessionBackend implementations and console/desktop mode switching, plus power actions
//! (`SystemdPower`). `env` detects the session (loginctl, `XDG_*`), `select` picks the backend
//! (dedicated session: `sddm`, else `fallback`), `setup` changes screens and sound for console
//! mode, `performance` holds the performance power mode, `autostart` starts the background helper, `lock` guards the gamepad combo. KDE-specific
//! code is limited to `plasma` (logout, main screen), `kwin` (Guide menu over a game),
//! `during_game` (`fullscreen`: game window, `cursor`: mouse cursor,
//! `steam_windows`) and `setup` (screens). Rule for every backend: `switch_to` prepares the other mode,
//! then the caller quits lico.

pub mod autostart;
pub mod cursor;
pub mod during_game;
pub mod env;
pub mod fallback;
pub mod fullscreen;
pub mod kwin;
mod kwin_script;
pub mod lock;
pub mod performance;
pub mod plasma;
pub mod power;
pub mod sddm;
mod sddm_conf;
pub mod select;
pub mod setup;
pub mod steam_windows;

pub use cursor::HideCursor;
pub use during_game::{DuringGame, GameHelp};
pub use env::{Environment, Probe, SystemProbe, detect};
pub use fallback::{FallbackBackend, Spawner, SystemSpawner};
pub use fullscreen::KeepFullscreen;
pub use kwin::KwinStacking;
pub use power::SystemdPower;
pub use sddm::{SddmBackend, SddmFiles, SystemRunner, nvidia_loaded};
pub use select::{Preference, Selected, select};
pub use steam_windows::{HideSteam, HideSteamX11};
