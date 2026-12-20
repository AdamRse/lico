//! Errors of the input layer (thiserror). Gamepad problems never stop lico: callers log them
//! and keep keyboard navigation.

/// Input layer failure.
#[derive(Debug, thiserror::Error)]
pub enum InputError {
    #[error("cannot start gamepad support: {0}")]
    Gamepad(String),
    #[error("cannot start input thread: {0}")]
    Thread(#[source] std::io::Error),
    #[error("no running lico instance")]
    NotRunning,
    #[error("IPC failure on {path}: {source}")]
    Ipc {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the running lico refused the command: {0}")]
    Refused(String),
}
