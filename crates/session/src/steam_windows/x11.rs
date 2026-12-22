//! `HideSteamX11` (implements `DuringGame`): the same as `HideSteam` where there is no KWin, in
//! gamescope. lico and Steam are X11 programs there: lico makes Steam's progress windows
//! transparent, and gamescope then leaves the screen to lico. Questions come on top by themselves
//! (newest window). One thread per Steam game, asleep until a window appears or changes.

use std::sync::{Arc, Mutex, PoisonError};

use lico_core::model::{Game, SourceId};
use x11rb::connection::Connection;
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt, CreateWindowAux,
    EventMask, PropMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{LAUNCHING, NOTIFICATION_PREFIX, SPLASH_NAME, SPLASH_TITLE};
use crate::during_game::DuringGame;

/// Longest property read, in 4-byte units.
const TEXT_LEN: u32 = 256;

/// Watches the windows while a Steam game runs.
#[derive(Default)]
pub struct HideSteamX11 {
    watcher: Mutex<Option<Arc<Watcher>>>,
}

impl HideSteamX11 {
    fn replace(&self, new: Option<Arc<Watcher>>) {
        let mut current = self.watcher.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(old) = std::mem::replace(&mut *current, new)
            && let Err(err) = old.end()
        {
            tracing::warn!(%err, "cannot stop watching Steam's windows");
        }
    }
}

impl DuringGame for HideSteamX11 {
    fn start(&self, game: &Game) {
        if game.source != SourceId::STEAM {
            return;
        }
        let started = Watcher::connect().map(Arc::new).and_then(|watcher| {
            let own = Arc::clone(&watcher);
            std::thread::Builder::new()
                .name("lico-steam-windows".into())
                .spawn(move || {
                    if let Err(err) = own.run() {
                        tracing::warn!(%err, "Steam's windows are no longer watched");
                    }
                })
                .map_err(|e| ReplyOrIdError::ConnectionError(e.into()))?;
            Ok(watcher)
        });
        match started {
            Ok(watcher) => self.replace(Some(watcher)),
            Err(err) => tracing::warn!(%err, "Steam's windows may show while the game starts"),
        }
    }

    fn stop(&self) {
        self.replace(None);
    }
}

/// What is known about a window.
#[derive(Debug, Default)]
struct Seen {
    /// `WM_CLASS`: instance name, then class.
    name: String,
    class: String,
    title: String,
}

/// Whether Steam only shows progress or a notification there. Pure.
fn is_progress(w: &Seen) -> bool {
    let title = w.title.replace('\u{a0}', " ");
    w.class.eq_ignore_ascii_case("steam")
        && (title.starts_with(NOTIFICATION_PREFIX)
            || (w.name == SPLASH_NAME && title == SPLASH_TITLE)
            || LAUNCHING.contains(&title.as_str()))
}

struct Watcher {
    connection: RustConnection,
    /// Never shown: a message to it ends the thread.
    own: Window,
    title: Atom,
    utf8: Atom,
    opacity: Atom,
}

impl Watcher {
    fn connect() -> Result<Self, ReplyOrIdError> {
        let (connection, screen) = x11rb::connect(None)
            .map_err(|e| ReplyOrIdError::ConnectionError(std::io::Error::other(e).into()))?;
        let root = connection.setup().roots[screen].root;
        let own = connection.generate_id()?;
        let input_only = WindowClass::INPUT_ONLY;
        let aux = CreateWindowAux::new();
        connection.create_window(0, own, root, 0, 0, 1, 1, 0, input_only, 0, &aux)?;
        let atom = |name: &str| -> Result<Atom, ReplyOrIdError> {
            Ok(connection
                .intern_atom(false, name.as_bytes())?
                .reply()?
                .atom)
        };
        let (title, utf8) = (atom("_NET_WM_NAME")?, atom("UTF8_STRING")?);
        let opacity = atom("_NET_WM_WINDOW_OPACITY")?;
        // Told about every new window.
        let events = ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY);
        connection
            .change_window_attributes(root, &events)?
            .check()?;
        Ok(Self {
            connection,
            own,
            title,
            utf8,
            opacity,
        })
    }

    fn run(&self) -> Result<(), ReplyOrIdError> {
        loop {
            let window = match self.connection.wait_for_event()? {
                Event::ClientMessage(e) if e.window == self.own => return Ok(()),
                Event::CreateNotify(e) => {
                    // Its title and class come later.
                    let events =
                        ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
                    self.connection
                        .change_window_attributes(e.window, &events)?;
                    e.window
                }
                Event::PropertyNotify(e)
                    if e.atom == self.title || e.atom == u32::from(AtomEnum::WM_CLASS) =>
                {
                    e.window
                }
                Event::MapNotify(e) => e.window,
                // Errors come here too: windows vanish at any time.
                _ => continue,
            };
            // `None`: the window is already gone.
            if let Some(seen) = self.look(window)
                && is_progress(&seen)
            {
                tracing::debug!(?seen, "Steam window hidden");
                self.connection.change_property32(
                    PropMode::REPLACE,
                    window,
                    self.opacity,
                    AtomEnum::CARDINAL,
                    &[0],
                )?;
                self.connection.flush()?;
            }
        }
    }

    fn look(&self, window: Window) -> Option<Seen> {
        let text = |property: Atom, kind: Atom| {
            let request = self
                .connection
                .get_property(false, window, property, kind, 0, TEXT_LEN);
            let value = request.ok()?.reply().ok()?.value;
            Some(String::from_utf8_lossy(&value).into_owned())
        };
        let class = text(AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into())?;
        let mut parts = class.split('\0').map(str::to_owned);
        let (name, class) = (
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        );
        Some(Seen {
            name,
            class,
            title: text(self.title, self.utf8)?,
        })
    }

    /// Ends `run`.
    fn end(&self) -> Result<(), ReplyOrIdError> {
        let message = ClientMessageEvent::new(32, self.own, self.title, [0; 5]);
        self.connection
            .send_event(false, self.own, EventMask::NO_EVENT, message)?;
        Ok(self.connection.flush()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(name: &str, class: &str, title: &str) -> Seen {
        Seen {
            name: name.into(),
            class: class.into(),
            title: title.into(),
        }
    }

    #[test]
    fn only_progress_windows_of_steam_are_hidden() {
        assert!(is_progress(&seen("steam", "steam", "Steam")));
        assert!(is_progress(&seen("steamwebhelper", "steam", "Lancement…")));
        let german = seen("steamwebhelper", "steam", "Wird gestartet\u{a0}…");
        assert!(is_progress(&german));
        // Steam's main window, a question, an error, a game.
        assert!(!is_progress(&seen("steamwebhelper", "steam", "Steam")));
        assert!(!is_progress(&seen(
            "steamwebhelper",
            "steam",
            "Conflit Cloud"
        )));
        assert!(!is_progress(&seen(
            "steam",
            "steam",
            "Steam - Erreur fatale"
        )));
        assert!(!is_progress(&seen("game", "game", "Launching...")));
    }

    #[test]
    fn notifications_are_hidden_but_not_those_of_games() {
        let title = "notificationtoasts_1_desktop";
        assert!(is_progress(&seen("steamwebhelper", "steam", title)));
        assert!(!is_progress(&seen("steam_app_1", "steam_app_1", title)));
    }
}
