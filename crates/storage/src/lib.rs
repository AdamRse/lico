//! SQLite repositories with versioned migrations, TOML config and XDG paths.
//! Main modules: `paths` (XDG directories), `config` (config.toml + emulator profiles),
//! `secrets` (encrypted passwords), `db` (SQLite database, migrations, repositories).
//! Must not contain business rules (they live in core) nor UI code.

pub mod config;
pub mod db;
pub mod error;
mod fsutil;
pub mod paths;
pub mod secrets;

pub use db::Database;
pub use error::{StorageError, StorageResult};
pub use paths::Paths;
pub use secrets::Secrets;
