//! SessionBackend implementations and console/desktop mode switching, plus power actions
//! (`SystemdPower`). `env` detects the session (loginctl, `XDG_*`), `select` picks the backend
//! (dedicated session: `sddm`, else `fallback`). KDE-specific code
//! is limited to `plasma` (logout, main screen) and `kwin` (Guide menu over a game). Rule for every backend: `switch_to` prepares the other mode, then the caller
//! quits lico.

pub mod env;
pub mod fallback;
pub mod kwin;
pub mod plasma;
pub mod power;
pub mod sddm;
pub mod select;

pub use env::{Environment, Probe, SystemProbe, detect};
pub use fallback::{FallbackBackend, Spawner, SystemSpawner};
pub use kwin::KwinStacking;
pub use power::SystemdPower;
pub use sddm::{SddmBackend, SddmFiles, SystemRunner};
pub use select::{Preference, Selected, select};
