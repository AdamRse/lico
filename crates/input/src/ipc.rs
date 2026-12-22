//! Single instance and remote commands over a Unix socket (`$XDG_RUNTIME_DIR/lico.sock`, a
//! user-only folder). The first lico becomes the server; `lico --action <cmd>` and later
//! instances connect, send one line (`exit-console`, `show`, `menu`) and read `ok` or `error: …`.
//! Commands are delivered as `InputEvent::Remote`. The server thread blocks in `accept`.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use crate::action::{InputEvent, RemoteCommand};
use crate::error::InputError;

/// Socket file name inside `$XDG_RUNTIME_DIR`.
pub const SOCKET_NAME: &str = "lico.sock";
/// Socket of the background helper (icon and gamepad combo), which runs beside the lico window.
pub const BACKGROUND_SOCKET_NAME: &str = "lico-background.sock";
/// A client that sends nothing is dropped after this delay.
const READ_TIMEOUT: Duration = Duration::from_secs(1);
/// Longest accepted command line, in bytes.
const MAX_LINE: u64 = 64;

/// `$XDG_RUNTIME_DIR/lico.sock`, or `None` when the variable is missing (IPC disabled).
pub fn socket_path() -> Option<PathBuf> {
    runtime_file(SOCKET_NAME)
}

/// Same for the background helper.
pub fn background_path() -> Option<PathBuf> {
    runtime_file(BACKGROUND_SOCKET_NAME)
}

fn runtime_file(name: &str) -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir).join(name))
}

/// Result of trying to become the running instance.
pub enum Claim {
    /// We are the only lico: commands from others arrive on the event channel.
    Primary(IpcServer),
    /// Another lico is already running.
    Secondary,
}

/// Becomes the running instance unless another one answers on `path`.
pub fn claim(path: &Path, events: Sender<InputEvent>) -> Result<Claim, InputError> {
    if UnixStream::connect(path).is_ok() {
        return Ok(Claim::Secondary);
    }
    // Nobody answers: a leftover file from a crashed lico.
    match std::fs::remove_file(path) {
        Ok(()) => tracing::debug!(path = %path.display(), "removed stale socket"),
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(source) => return Err(ipc_error(path, source)),
    }
    let listener = match UnixListener::bind(path) {
        Ok(listener) => listener,
        // Another lico bound it between our check and now.
        Err(err) if err.kind() == ErrorKind::AddrInUse => return Ok(Claim::Secondary),
        Err(source) => return Err(ipc_error(path, source)),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let server_stop = Arc::clone(&stop);
    thread::Builder::new()
        .name("lico-ipc".into())
        .spawn(move || serve(&listener, &events, &server_stop))
        .map_err(InputError::Thread)?;
    Ok(Claim::Primary(IpcServer {
        path: path.to_owned(),
        stop,
    }))
}

/// Sends a command to the running instance and waits for its answer.
pub fn send(path: &Path, command: RemoteCommand) -> Result<(), InputError> {
    let mut stream = UnixStream::connect(path).map_err(|err| match err.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => InputError::NotRunning,
        _ => ipc_error(path, err),
    })?;
    stream
        .set_read_timeout(Some(READ_TIMEOUT * 5))
        .and_then(|()| writeln!(stream, "{}", command.as_str()))
        .map_err(|err| ipc_error(path, err))?;
    let mut reply = String::new();
    BufReader::new(stream.take(MAX_LINE * 4))
        .read_line(&mut reply)
        .map_err(|err| ipc_error(path, err))?;
    match reply.trim() {
        "ok" => Ok(()),
        other => Err(InputError::Refused(other.to_owned())),
    }
}

/// Running server; dropping it stops listening and removes the socket file.
#[derive(Debug)]
pub struct IpcServer {
    path: PathBuf,
    stop: Arc<AtomicBool>,
}

impl IpcServer {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the thread blocked in `accept` so it sees the stop flag.
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

fn serve(listener: &UnixListener, events: &Sender<InputEvent>, stop: &AtomicBool) {
    for stream in listener.incoming() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(stream) = stream else { continue };
        match handle(stream) {
            Ok(Some(command)) => {
                tracing::info!(command = command.as_str(), "remote command received");
                if events.send(InputEvent::Remote(command)).is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(err) => tracing::debug!(%err, "IPC client error"),
        }
    }
}

/// Reads one command and answers it. `None` for probes that send nothing.
fn handle(mut stream: UnixStream) -> std::io::Result<Option<RemoteCommand>> {
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    let mut line = String::new();
    BufReader::new((&stream).take(MAX_LINE)).read_line(&mut line)?;
    if line.trim().is_empty() {
        return Ok(None);
    }
    match RemoteCommand::parse(&line) {
        Some(command) => {
            stream.write_all(b"ok\n")?;
            Ok(Some(command))
        }
        None => {
            writeln!(stream, "error: unknown command `{}`", line.trim())?;
            Ok(None)
        }
    }
}

fn ipc_error(path: &Path, source: std::io::Error) -> InputError {
    InputError::Ipc {
        path: path.to_owned(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn primary(path: &Path) -> (IpcServer, mpsc::Receiver<InputEvent>) {
        let (tx, rx) = mpsc::channel();
        match claim(path, tx).unwrap() {
            Claim::Primary(server) => (server, rx),
            Claim::Secondary => panic!("expected primary"),
        }
    }

    #[test]
    fn second_instance_is_secondary_and_commands_arrive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        let (server, rx) = primary(&path);
        let (tx, _rx2) = mpsc::channel();
        assert!(matches!(claim(&path, tx).unwrap(), Claim::Secondary));
        send(&path, RemoteCommand::ExitConsole).unwrap();
        // The probe connection of `claim` sends nothing and produces no event.
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            InputEvent::Remote(RemoteCommand::ExitConsole)
        );
        drop(server);
        assert!(!path.exists());
        assert!(matches!(
            send(&path, RemoteCommand::Show),
            Err(InputError::NotRunning)
        ));
    }

    #[test]
    fn unknown_command_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        let (_server, rx) = primary(&path);
        let mut stream = UnixStream::connect(&path).unwrap();
        stream.write_all(b"reboot\n").unwrap();
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).unwrap();
        assert!(reply.starts_with("error: unknown command"));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn stale_socket_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        drop(UnixListener::bind(&path).unwrap()); // file left behind, nobody listening
        assert!(path.exists());
        let (_server, rx) = primary(&path);
        send(&path, RemoteCommand::Menu).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            InputEvent::Remote(RemoteCommand::Menu)
        );
    }
}
