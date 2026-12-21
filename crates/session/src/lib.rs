//! SessionBackend implementations and console/desktop mode switching, plus power actions
//! (`SystemdPower`). `env` detects the session (loginctl, `XDG_*`), `select` picks the backend
//! (dedicated session: `sddm`, else `fallback`). Uses loginctl/systemd and freedesktop session files,
//! never KDE APIs for switching (only `kwin` raises the Guide menu over a game in fallback mode). Rule for every backend: `switch_to` prepares the other mode, then the caller
//! quits lico.

pub mod env;
pub mod fallback;
pub mod kwin;
pub mod power;
pub mod sddm;
pub mod select;

pub use env::{Environment, Probe, SystemProbe, detect};
pub use fallback::{FallbackBackend, Spawner, SystemSpawner};
pub use kwin::KwinStacking;
pub use power::SystemdPower;
pub use sddm::{SddmBackend, SddmFiles, SystemRunner};
pub use select::{Preference, Selected, select};
