//! GE-Proton builds managed by lico for Heroic games: `source` lists and downloads them,
//! `install` unpacks them, `store` holds them, `copies` protects the games' prefixes, `stop`
//! puts the work down while a game runs, `manager` answers the launcher and the UIs, `work`
//! is the background thread.
//! The rules (which build, when) are in core `model::proton`.

pub mod copies;
pub mod install;
pub mod manager;
mod running;
pub mod source;
pub mod stop;
pub mod store;
#[cfg(test)]
mod testing;
pub mod tree;
pub mod work;

pub use copies::PrefixCopies;
pub use manager::{BuildChoice, ProtonBuilds, ProtonParts, ProtonSettings};
pub use source::GitHub;
pub use store::BuildStore;
pub use work::ProtonWorker;
