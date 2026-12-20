//! Single instance and `lico --action`: claims the IPC socket at startup (a second lico asks the
//! first one to show itself and exits) and sends remote commands. Wraps `input::ipc`.
//! Must not hold business logic.

use anyhow::{Context, Result, bail};
use input::ipc::{self, Claim, IpcServer};
use input::{InputError, InputEvent, RemoteCommand};
use std::sync::mpsc::Sender;

/// Outcome of the single-instance check.
pub enum Instance {
    /// We are the running lico (`None` when IPC is unavailable: no `$XDG_RUNTIME_DIR`).
    Primary(Option<IpcServer>),
    /// Another lico was running; it has been asked to come to the front.
    AlreadyRunning,
}

/// Becomes the running instance, or wakes the existing one.
pub fn claim(events: Sender<InputEvent>) -> Result<Instance> {
    let Some(path) = ipc::socket_path() else {
        tracing::warn!("XDG_RUNTIME_DIR not set: single instance and `--action` disabled");
        return Ok(Instance::Primary(None));
    };
    match ipc::claim(&path, events).context("cannot set up the lico socket")? {
        Claim::Primary(server) => Ok(Instance::Primary(Some(server))),
        Claim::Secondary => {
            if let Err(err) = ipc::send(&path, RemoteCommand::Show) {
                tracing::warn!(%err, "cannot ask the running lico to show itself");
            }
            Ok(Instance::AlreadyRunning)
        }
    }
}

/// Sends `command` to the running lico (`lico --action ...`).
pub fn send(command: RemoteCommand) -> Result<()> {
    let Some(path) = ipc::socket_path() else {
        bail!("XDG_RUNTIME_DIR is not set: cannot reach the running lico");
    };
    match ipc::send(&path, command) {
        Ok(()) => Ok(()),
        Err(InputError::NotRunning) => bail!("lico is not running"),
        Err(err) => Err(err).context("cannot send the command to lico"),
    }
}
