//! `ProcessRunner`: starts processes from a `LaunchSpec`; `RunningProcess`: handle to wait for
//! the end; `ProcessControl`: shareable handle to stop it from another thread (quit game).
//! The real implementation lives in `launchers`; tests use `testing::RecordingRunner`.

use std::sync::Arc;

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

/// Stops a running game; usable from any thread while another one `wait`s.
pub trait ProcessControl: Send + Sync {
    /// Asks the game to close (SIGTERM to its process group): it may save first.
    fn terminate(&self) -> CoreResult<()>;
    /// Forces the game and everything it started to stop (SIGKILL to its process group).
    fn kill(&self) -> CoreResult<()>;
}

/// A started process (or a game watched by other means, e.g. a Steam game).
pub trait RunningProcess: Send {
    /// OS process id, if there is a single known process.
    fn pid(&self) -> Option<u32>;
    /// Blocks until the game's own process exists (at once unless another program starts it) or
    /// the start was cancelled. Same thread as `wait`, before it.
    fn wait_started(&mut self) -> CoreResult<()> {
        Ok(())
    }
    /// Blocks until the game really ended (call from a dedicated thread, never the UI thread).
    fn wait(&mut self) -> CoreResult<ExitStatus>;
    /// Handle to stop the game ("quit game").
    fn control(&self) -> Arc<dyn ProcessControl>;
}

/// Starts processes.
pub trait ProcessRunner: Send + Sync {
    /// Starts `spec` and returns immediately.
    fn spawn(&self, spec: &LaunchSpec) -> CoreResult<Box<dyn RunningProcess>>;
}
