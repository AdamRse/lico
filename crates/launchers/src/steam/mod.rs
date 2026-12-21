//! Steam source: library scan (`SteamScanner`), text VDF reader (`vdf`) and, later in this
//! module, the launcher. Steam folders are only read, never written.

pub mod library;
pub mod vdf;

pub use library::SteamScanner;
