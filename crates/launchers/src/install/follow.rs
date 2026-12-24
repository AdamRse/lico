//! The programs an installation runs (`Job::follow`), until their end, a cancellation or a
//! problem seen meanwhile; what wakes the installation thread (`Signal`) and what stops it
//! (`Stop`). Must not know what the programs do.

use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use lico_core::CoreError;
use lico_core::model::LaunchSpec;
use lico_core::services::{ExitStatus, InstallProblem};

use super::job::Job;

/// Delay between two looks at the folders, only while a program runs.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// What wakes the installation thread.
pub enum Signal {
    Cancel,
    /// The installer ended.
    Ended(Result<ExitStatus, CoreError>),
}

/// Why an installation did not reach its end.
#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    Problem(InstallProblem),
}

impl From<InstallProblem> for Stop {
    fn from(problem: InstallProblem) -> Self {
        Self::Problem(problem)
    }
}

impl From<CoreError> for Stop {
    fn from(err: CoreError) -> Self {
        let cause = std::error::Error::source(&err).map(|s| format!(" ({s})"));
        InstallProblem::Failed(format!("{err}{}", cause.unwrap_or_default())).into()
    }
}

impl Job<'_> {
    /// Runs a program to its end. `look` is called every second: what it returns stops it.
    pub(super) fn follow(
        &self,
        spec: &LaunchSpec,
        look: &mut dyn FnMut() -> Option<Stop>,
    ) -> Result<ExitStatus, Stop> {
        let (sender, received) = self.signals;
        let mut process = self.parts.runner.spawn(spec)?;
        let control = process.control();
        let ended = sender.clone();
        std::thread::Builder::new()
            .name("lico-install-wait".into())
            .spawn(move || {
                let _ = ended.send(Signal::Ended(process.wait()));
            })
            .map_err(|e| CoreError::backend("cannot follow the installer", e))?;
        let mut stop = None;
        let status = loop {
            match received.recv_timeout(LOOK_EVERY) {
                Ok(Signal::Ended(status)) => break status,
                Ok(Signal::Cancel) => stop = Some(Stop::Cancelled),
                // This thread holds a sender: the channel is never closed.
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    if let Some(problem) = look() {
                        stop.get_or_insert(problem);
                    }
                }
            }
            // Again at each turn: the first one may come before the program is really there.
            if stop.is_some()
                && let Err(err) = control.kill()
            {
                tracing::warn!(%err, "cannot stop the installer");
            }
        };
        match stop {
            Some(stop) => Err(stop),
            None => Ok(status?),
        }
    }

    /// Whether the user cancelled while no program was running.
    pub(super) fn check_cancelled(&self) -> Result<(), Stop> {
        let mut signals = self.signals.1.try_iter();
        if signals.any(|s| matches!(s, Signal::Cancel)) {
            return Err(Stop::Cancelled);
        }
        Ok(())
    }
}
