//! Single instance and `lico --action`: claims the IPC socket at startup (a second lico wakes
//! the first one and exits, or with `--replace` waits for it to quit) and sends remote commands.
//! Same for the background helper, on its own socket. Wraps `input::ipc`.
//! Must not hold business logic.

use anyhow::{Context, Result, bail};
use input::ipc::{self, Claim, IpcServer};
use input::{InputError, InputEvent, RemoteCommand};
use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// How long `--replace` waits for the previous lico to quit.
const REPLACE_WAIT: Duration = Duration::from_secs(5);
/// Delay between two claims while waiting (only during that short handover).
const REPLACE_RETRY: Duration = Duration::from_millis(100);

/// Outcome of the single-instance check.
pub enum Instance {
    /// We are the running lico (`None` when IPC is unavailable: no `$XDG_RUNTIME_DIR`).
    Primary(Option<IpcServer>),
    /// Another lico was running; it has been asked to come to the front.
    AlreadyRunning,
}

/// Becomes the running instance, or sends `wake` to the existing one. With `replace`, waits
/// (up to 5 s) for the existing one to quit instead: it is handing over to us.
pub fn claim(events: Sender<InputEvent>, wake: RemoteCommand, replace: bool) -> Result<Instance> {
    let Some(path) = ipc::socket_path() else {
        tracing::warn!("XDG_RUNTIME_DIR not set: single instance and `--action` disabled");
        return Ok(Instance::Primary(None));
    };
    claim_at(&path, events, Some(wake), replace)
}

/// Same for the background helper; a second one just ends.
pub fn claim_background(events: Sender<InputEvent>, replace: bool) -> Result<Instance> {
    let path = ipc::background_path().context("XDG_RUNTIME_DIR is not set")?;
    claim_at(&path, events, None, replace)
}

fn claim_at(
    path: &Path,
    events: Sender<InputEvent>,
    wake: Option<RemoteCommand>,
    replace: bool,
) -> Result<Instance> {
    let deadline = Instant::now() + REPLACE_WAIT;
    loop {
        match ipc::claim(path, events.clone()).context("cannot set up the lico socket")? {
            Claim::Primary(server) => return Ok(Instance::Primary(Some(server))),
            Claim::Secondary if replace && Instant::now() < deadline => {
                std::thread::sleep(REPLACE_RETRY);
            }
            Claim::Secondary => {
                if let Some(wake) = wake
                    && let Err(err) = ipc::send(path, wake)
                {
                    tracing::warn!(%err, "cannot wake the running lico");
                }
                return Ok(Instance::AlreadyRunning);
            }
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
