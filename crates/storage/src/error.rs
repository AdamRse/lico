//! Error type of the storage crate (`StorageError`).
//! Only fatal failures live here: config problems that lico can survive are `ConfigIssue`s.

use std::path::PathBuf;

/// Result alias of the storage crate.
pub type StorageResult<T> = Result<T, StorageError>;

/// Fatal storage errors.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// Neither `$HOME` nor the needed `$XDG_*_HOME` variable is set.
    #[error("cannot locate the home directory: $HOME is not set")]
    NoHome,
    /// Filesystem failure on `path`.
    #[error("{action} `{path}`: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// SQLite failure.
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The database was created by a newer lico; opening it could damage it.
    #[error(
        "the database uses schema version {found}, this lico only knows up to {supported}: update lico"
    )]
    NewerSchema { found: u32, supported: u32 },
    /// A settings change was refused (the file is unreadable as TOML or the new value is invalid).
    #[error("cannot change the settings: {0}")]
    InvalidEdit(String),
    /// A stored password cannot be encrypted or decrypted (damaged file, other PC).
    #[error("stored password: {0}")]
    Secret(&'static str),
    /// The config could not be serialized (should not happen with valid data).
    #[error("cannot serialize the config: {0}")]
    Serialize(#[from] toml::ser::Error),
}

impl StorageError {
    /// Builds an `Io` error; `action` is a short verb phrase like "cannot read".
    pub fn io(action: &'static str, path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            action,
            path: path.into(),
            source,
        }
    }
}
