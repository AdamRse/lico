//! Hardware listener for the Guide button and the gamepad emergency combo, read with evdev so it
//! works while a game has focus and while navigation is paused. One blocking reader thread per
//! pad plus one coordinator thread that waits on a channel (with a timeout only while a combo is
//! held). Needs read access to /dev/input/event* (udev rule `packaging/70-lico-gamepads.rules`).

use std::collections::HashMap;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Instant;

use evdev::{AbsoluteAxisCode, Device, EventSummary, KeyCode};

use crate::action::{InputEvent, NavAction, Origin};
use crate::bindings::SystemButtons;
use crate::error::InputError;
use crate::pad::{PadButton, is_steam_virtual};
use crate::timing::ComboHold;

/// Messages to the coordinator thread.
enum Msg {
    Button {
        device: u64,
        button: PadButton,
        pressed: bool,
    },
    Gone {
        path: PathBuf,
        device: u64,
    },
    Rescan,
}

/// Handle to ask the listener to look for newly plugged pads.
#[derive(Clone)]
pub struct GuideListener {
    tx: Sender<Msg>,
}

impl GuideListener {
    /// Starts the listener on `dev_dir` (normally `/dev/input`).
    pub fn spawn(
        buttons: SystemButtons,
        events: Sender<InputEvent>,
        dev_dir: PathBuf,
    ) -> Result<Self, InputError> {
        let (tx, rx) = mpsc::channel();
        let coordinator = Coordinator {
            combo: ComboHold::new(buttons.emergency_combo.clone(), buttons.emergency_hold),
            buttons,
            events,
            dev_dir,
            tx: tx.clone(),
            watched: HashMap::new(),
            ignored: HashMap::new(),
            next_device: 0,
            warned: false,
        };
        thread::Builder::new()
            .name("lico-guide".into())
            .spawn(move || coordinator.run(rx))
            .map_err(InputError::Thread)?;
        Ok(Self { tx })
    }

    /// Opens pads plugged in since the last scan.
    pub fn rescan(&self) {
        let _ = self.tx.send(Msg::Rescan);
    }
}

struct Coordinator {
    buttons: SystemButtons,
    combo: ComboHold<u64, PadButton>,
    events: Sender<InputEvent>,
    dev_dir: PathBuf,
    tx: Sender<Msg>,
    watched: HashMap<PathBuf, u64>,
    /// Nodes that are not gamepads, with their inode (a path is reused by later devices).
    /// Opening every node takes ~0.2 s, long enough to miss a held combo when scans pile up.
    ignored: HashMap<PathBuf, u64>,
    next_device: u64,
    warned: bool,
}

impl Coordinator {
    fn run(mut self, rx: Receiver<Msg>) {
        self.scan();
        loop {
            let msg = match self.combo.deadline() {
                Some(deadline) => {
                    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                        Ok(msg) => Some(msg),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                None => match rx.recv() {
                    Ok(msg) => Some(msg),
                    Err(_) => return,
                },
            };
            let now = Instant::now();
            match msg {
                Some(Msg::Button {
                    device,
                    button,
                    pressed,
                }) => {
                    if pressed && self.buttons.guide.contains(&button) {
                        // Logged so a silent Guide can be told apart from a hidden menu.
                        tracing::debug!(device, ?button, "Guide pressed");
                        if !self.emit(NavAction::Guide) {
                            return;
                        }
                    }
                    self.combo.update(device, button, pressed, now);
                }
                Some(Msg::Gone { path, device }) => {
                    self.watched.remove(&path);
                    self.combo.remove_device(device, now);
                }
                Some(Msg::Rescan) => self.scan(),
                None => {}
            }
            if self.combo.fire(now) {
                tracing::info!("gamepad combo held");
                if !self.emit(NavAction::EmergencyExit) {
                    return;
                }
            }
        }
    }

    fn emit(&self, action: NavAction) -> bool {
        self.events
            .send(InputEvent::press(action, Origin::Gamepad))
            .is_ok()
    }

    /// Opens every gamepad event node not watched yet.
    fn scan(&mut self) {
        let codes = self.codes();
        let Ok(entries) = std::fs::read_dir(&self.dev_dir) else {
            tracing::warn!(dir = %self.dev_dir.display(), "cannot list input devices");
            return;
        };
        let mut denied = 0;
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("event"))
            })
            .filter(|p| !self.watched.contains_key(p))
            .filter(|p| self.ignored.get(p).is_none_or(|ino| inode(p) != Some(*ino)))
            .collect();
        paths.sort();
        for path in paths {
            match Device::open(&path) {
                Ok(device) if is_gamepad(&device, &codes) => self.watch(path, device, &codes),
                Ok(_) => {
                    if let Some(ino) = inode(&path) {
                        self.ignored.insert(path, ino);
                    }
                }
                Err(err) if err.kind() == ErrorKind::PermissionDenied => denied += 1,
                Err(err) => {
                    tracing::debug!(path = %path.display(), %err, "cannot open input device")
                }
            }
        }
        if self.watched.is_empty() && denied > 0 && !self.warned {
            self.warned = true;
            tracing::warn!(
                denied,
                "no permission to read gamepads: the Guide button and the gamepad emergency exit \
                 won't work while a game runs (install packaging/70-lico-gamepads.rules)"
            );
        }
    }

    fn codes(&self) -> HashMap<KeyCode, PadButton> {
        self.buttons
            .guide
            .iter()
            .chain(&self.buttons.emergency_combo)
            .filter_map(|b| b.evdev_code().map(|code| (code, *b)))
            .collect()
    }

    fn watch(&mut self, path: PathBuf, device: Device, codes: &HashMap<KeyCode, PadButton>) {
        let id = self.next_device;
        self.next_device += 1;
        tracing::info!(
            path = %path.display(),
            name = device.name().unwrap_or("?"),
            "listening to this gamepad"
        );
        let reader = Reader {
            id,
            path: path.clone(),
            device,
            codes: codes.clone(),
            tx: self.tx.clone(),
        };
        match thread::Builder::new()
            .name("lico-guide-pad".into())
            .spawn(move || reader.run())
        {
            Ok(_) => {
                self.watched.insert(path, id);
            }
            Err(err) => tracing::warn!(%err, "cannot start Guide reader thread"),
        }
    }
}

fn inode(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| m.ino())
}

/// A gamepad: has the standard gamepad button, a stick and at least one button we listen to,
/// but no letter keys (virtual devices like ydotool declare every key and must be skipped).
fn is_gamepad(device: &Device, codes: &HashMap<KeyCode, PadButton>) -> bool {
    let id = device.input_id();
    if is_steam_virtual(id.vendor(), id.product()) {
        return false;
    }
    let has_stick = device
        .supported_absolute_axes()
        .is_some_and(|axes| axes.contains(AbsoluteAxisCode::ABS_X));
    has_stick
        && device.supported_keys().is_some_and(|keys| {
            keys.contains(KeyCode::BTN_SOUTH)
                && !keys.contains(KeyCode::KEY_A)
                && codes.keys().any(|code| keys.contains(*code))
        })
}

/// Blocking reader of one device node.
struct Reader {
    id: u64,
    path: PathBuf,
    device: Device,
    codes: HashMap<KeyCode, PadButton>,
    tx: Sender<Msg>,
}

impl Reader {
    fn run(mut self) {
        loop {
            let events = match self.device.fetch_events() {
                Ok(events) => events,
                Err(err) => {
                    tracing::debug!(path = %self.path.display(), %err, "gamepad node closed");
                    let _ = self.tx.send(Msg::Gone {
                        path: self.path.clone(),
                        device: self.id,
                    });
                    return;
                }
            };
            for event in events {
                // value: 1 press, 0 release, 2 autorepeat (ignored).
                if let EventSummary::Key(_, code, value @ (0 | 1)) = event.destructure()
                    && let Some(&button) = self.codes.get(&code)
                {
                    let msg = Msg::Button {
                        device: self.id,
                        button,
                        pressed: value == 1,
                    };
                    if self.tx.send(msg).is_err() {
                        return;
                    }
                }
            }
        }
    }
}

/// Default folder of input device nodes.
pub fn default_dev_dir() -> &'static Path {
    Path::new("/dev/input")
}
