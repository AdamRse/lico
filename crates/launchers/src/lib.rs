//! Launcher implementations (native/Wine/Proton, Steam, Heroic stores, emulators), library
//! scanners, real process supervision (`SystemRunner`, process groups) and `GameSupervisor`
//! (`GameControl`). One module per source; must not contain UI code.

pub mod builds;
pub mod emulator;
pub mod heroic;
pub mod install;
pub mod native;
pub mod places;
pub mod process;
pub mod proton;
pub mod runners;
pub mod scope;
pub mod steam;
pub mod supervisor;

pub use emulator::{EmulatorLauncher, EmulatorScanner};
pub use heroic::{HeroicLauncher, HeroicScanner};
pub use install::GameInstaller;
pub use native::NativeLauncher;
pub use places::StorePlaces;
pub use process::{SystemRunner, adopt_orphans};
pub use scope::Scopes;
pub use steam::{SteamLauncher, SteamScanner};
pub use supervisor::GameSupervisor;
