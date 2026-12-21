//! Launcher implementations (native/Wine/Proton, Steam; Heroic and emulators later), library
//! scanners, real process supervision (`SystemRunner`, process groups) and `GameSupervisor`
//! (`GameControl`). One module per source; must not contain UI code.

pub mod native;
pub mod process;
pub mod runners;
pub mod scope;
pub mod steam;
pub mod supervisor;

pub use native::NativeLauncher;
pub use process::{SystemRunner, adopt_orphans};
pub use scope::Scopes;
pub use steam::{SteamLauncher, SteamScanner};
pub use supervisor::GameSupervisor;
