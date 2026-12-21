//! Launcher implementations (native/Wine/Proton now; Steam, Heroic, emulators later), real
//! process supervision (`SystemRunner`, process groups) and `GameSupervisor` (`GameControl`).
//! One module per source; must not contain UI code.

pub mod native;
pub mod process;
pub mod runners;
pub mod supervisor;

pub use native::NativeLauncher;
pub use process::{SystemRunner, adopt_orphans};
pub use supervisor::GameSupervisor;
