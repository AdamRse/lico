//! Gamepad combo that starts console mode while lico is closed: the Guide listener with only
//! that combo, plus a thread that sleeps until `/dev/input` changes (inotify) to follow pads
//! plugged in later. Entry point: `listen`. gilrs is not used: nothing to navigate here.
//! Must not decide what the combo does: the caller gets `NavAction::EmergencyExit` presses.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use rustix::fs::inotify;
use rustix::io::Errno;

use crate::action::InputEvent;
use crate::bindings::SystemButtons;
use crate::error::InputError;
use crate::guide::GuideListener;
use crate::pad::PadButton;

/// Reports on `events` each time `buttons` are held together for `hold`, on any pad found in
/// `dev_dir` now or later. An unreadable button name is refused.
pub fn listen(
    buttons: &[String],
    hold: Duration,
    events: Sender<InputEvent>,
    dev_dir: PathBuf,
) -> Result<(), InputError> {
    let combo = parse(buttons)?;
    // Watched before the first scan, so a pad plugged in meanwhile is not missed.
    let changes = watch(&dev_dir).map_err(|e| InputError::Thread(e.into()))?;
    let listener = GuideListener::spawn(
        SystemButtons {
            guide: Vec::new(),
            emergency_combo: combo,
            emergency_hold: hold,
        },
        events,
        dev_dir,
    )?;
    thread::Builder::new()
        .name("lico-hotplug".into())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match rustix::io::read(&changes, &mut buf) {
                    Ok(_) => listener.rescan(),
                    Err(Errno::INTR) => {}
                    Err(err) => {
                        tracing::warn!(%err, "new gamepads will not be seen");
                        return;
                    }
                }
            }
        })
        .map_err(InputError::Thread)?;
    Ok(())
}

fn parse(names: &[String]) -> Result<Vec<PadButton>, InputError> {
    names
        .iter()
        .map(|name| {
            PadButton::parse(name)
                .filter(|b| b.evdev_code().is_some())
                .ok_or_else(|| InputError::Gamepad(format!("unknown button `{name}`")))
        })
        .collect()
}

/// `ATTRIB` too: udev gives the user access to a new node only after creating it.
fn watch(dir: &Path) -> Result<std::os::fd::OwnedFd, Errno> {
    let fd = inotify::init(inotify::CreateFlags::CLOEXEC)?;
    inotify::add_watch(
        &fd,
        dir,
        inotify::WatchFlags::CREATE | inotify::WatchFlags::ATTRIB,
    )?;
    Ok(fd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_names_are_checked() {
        let names = |n: &[&str]| n.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            parse(&names(&["Select", "start"])).unwrap(),
            [PadButton::Select, PadButton::Start]
        );
        assert!(parse(&names(&["Select", "Nope"])).is_err());
        assert!(parse(&names(&["DPadUp"])).is_err(), "not a real button");
    }

    #[test]
    fn a_new_node_wakes_the_watch() {
        let dir = tempfile::tempdir().unwrap();
        let fd = watch(dir.path()).unwrap();
        std::fs::write(dir.path().join("event9"), "").unwrap();
        assert!(rustix::io::read(&fd, &mut [0u8; 512]).unwrap() > 0);
    }
}
