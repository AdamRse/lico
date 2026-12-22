//! `SetupControl`: reads the screens and sound outputs of the PC and tries a console setup.
//! Implemented by `session::setup`; blocking, called from worker threads.

use crate::error::CoreResult;
use crate::model::setup::{ConsoleSetup, DetectedSetup};

/// Screens and sound of the PC, for the settings.
pub trait SetupControl: Send + Sync {
    /// What is plugged in, on or off.
    fn detect(&self) -> CoreResult<DetectedSetup>;
    /// Applies `setup` for a few seconds, then puts the desktop back; returns when it is back.
    fn test(&self, setup: &ConsoleSetup) -> CoreResult<()>;
}
