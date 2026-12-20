//! `ProcessRunner`: starts processes from a `LaunchSpec`; `RunningProcess`: handle to wait/kill.
//! The real implementation lives in `launchers`; tests use `testing::RecordingRunner`.

use crate::error::CoreResult;
use crate::model::LaunchSpec;

/// How a process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus {
    /// Exit code; `None` if killed by a signal.
    pub code: Option<i32>,
}

impl ExitStatus {
    /// Whether the process exited with code 0.
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// A started process (or a game watched by other means, e.g. a Steam game).
pub trait RunningProcess: Send {
    /// OS process id, if there is a single known process.
    fn pid(&self) -> Option<u32>;
    /// Blocks until the process ends (call from a dedicated thread, never the UI thread).
    fn wait(&mut self) -> CoreResult<ExitStatus>;
    /// Asks the process to stop (used by "quit game").
    fn kill(&mut self) -> CoreResult<()>;
}

/// Starts processes.
pub trait ProcessRunner: Send + Sync {
    /// Starts `spec` and returns immediately.
    fn spawn(&self, spec: &LaunchSpec) -> CoreResult<Box<dyn RunningProcess>>;
}
