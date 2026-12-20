//! `Clock`: source of the current time, injectable so time-based rules are testable.

use std::time::SystemTime;

/// Gives the current time.
pub trait Clock: Send + Sync {
    /// Current wall-clock time.
    fn now(&self) -> SystemTime;
}

/// Real clock (reading the time is not external-tool I/O, so it may live in core).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}
