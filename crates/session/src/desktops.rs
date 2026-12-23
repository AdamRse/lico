//! What lico knows about each desktop (`Desktop`): how to leave it cleanly for the dedicated
//! session (applications may ask to save) and how to know that its screen is locked. Pure data;
//! supporting another desktop = one entry in `DESKTOPS`. `dedicated` and `lock` use it.

use crate::env::Environment;

/// A program and its arguments.
pub type Command = (&'static str, &'static [&'static str]);

/// How the lock screen of a desktop is recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockCheck {
    /// The desktop sets logind's `LockedHint`.
    Hint,
    /// Its lock screen answers `GetActive` on D-Bus: service (also the interface) and path.
    Service(&'static str, &'static str),
    /// No way known: counts as locked.
    Unknown,
}

/// A desktop lico can leave.
#[derive(Debug, PartialEq, Eq)]
pub struct Desktop {
    /// Its names in `XDG_CURRENT_DESKTOP` / `XDG_SESSION_DESKTOP`, lowercase.
    ids: &'static [&'static str],
    /// Commands ending the session, run in turn.
    pub logout: &'static [Command],
    /// The logout commands answer: a failure is a real one. Compositors leave without a word.
    pub answers: bool,
    pub lock: LockCheck,
}

macro_rules! dbus_call {
    ($dest:literal, $path:literal, $method:literal $(, $arg:literal)*) => {
        ("gdbus", &["call", "--session", "--dest", $dest, "--object-path", $path,
            "--method", $method $(, $arg)*])
    };
}

/// GNOME's session manager and its descendants. 1 = no confirmation, applications may object.
const GNOME_LOGOUT: &[Command] = &[dbus_call!(
    "org.gnome.SessionManager",
    "/org/gnome/SessionManager",
    "org.gnome.SessionManager.Logout",
    "1"
)];

/// Order matters: the first entry matching any name of the session wins, so the desktops that
/// also call themselves GNOME (`Budgie:GNOME`, `X-Cinnamon`) come before it.
const DESKTOPS: &[Desktop] = &[
    Desktop {
        ids: &["kde", "plasma"],
        logout: &[dbus_call!(
            "org.kde.Shutdown",
            "/Shutdown",
            "org.kde.Shutdown.logout"
        )],
        answers: true,
        // Plasma never sets the hint.
        lock: LockCheck::Service(
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
        ),
    },
    Desktop {
        ids: &["cinnamon", "x-cinnamon"],
        logout: GNOME_LOGOUT,
        answers: true,
        lock: LockCheck::Service("org.cinnamon.ScreenSaver", "/org/cinnamon/ScreenSaver"),
    },
    Desktop {
        ids: &["mate"],
        logout: GNOME_LOGOUT,
        answers: true,
        lock: LockCheck::Service("org.mate.ScreenSaver", "/org/mate/ScreenSaver"),
    },
    Desktop {
        ids: &["budgie", "pantheon"],
        logout: GNOME_LOGOUT,
        answers: true,
        lock: LockCheck::Unknown,
    },
    Desktop {
        ids: &["gnome", "ubuntu", "zorin", "pop", "unity"],
        logout: GNOME_LOGOUT,
        answers: true,
        lock: LockCheck::Hint,
    },
    Desktop {
        ids: &["xfce"],
        // No dialog, no saved session.
        logout: &[dbus_call!(
            "org.xfce.SessionManager",
            "/org/xfce/SessionManager",
            "org.xfce.Session.Manager.Logout",
            "false",
            "false"
        )],
        answers: true,
        lock: LockCheck::Service("org.xfce.ScreenSaver", "/org/xfce/ScreenSaver"),
    },
    Desktop {
        ids: &["lxqt"],
        logout: &[dbus_call!(
            "org.lxqt.session",
            "/LXQtSession",
            "org.lxqt.session.logout"
        )],
        answers: true,
        lock: LockCheck::Unknown,
    },
    Desktop {
        ids: &["cosmic"],
        logout: &[dbus_call!(
            "com.system76.CosmicSession",
            "/com/system76/CosmicSession",
            "com.system76.CosmicSession.Exit"
        )],
        answers: true,
        lock: LockCheck::Hint,
    },
    Desktop {
        ids: &["sway"],
        logout: &[("swaymsg", &["exit"])],
        answers: false,
        lock: LockCheck::Unknown,
    },
    Desktop {
        ids: &["hyprland"],
        // The second form is the one of Lua configurations (0.55 and later).
        logout: &[
            ("hyprctl", &["dispatch", "exit"]),
            ("hyprctl", &["dispatch", "hl.dsp.exit()"]),
        ],
        answers: false,
        lock: LockCheck::Unknown,
    },
    Desktop {
        ids: &["niri"],
        logout: &[("niri", &["msg", "action", "quit", "--skip-confirmation"])],
        answers: false,
        lock: LockCheck::Unknown,
    },
    Desktop {
        ids: &["labwc"],
        logout: &[("labwc", &["--exit"])],
        answers: false,
        lock: LockCheck::Unknown,
    },
];

/// The desktop of the session, `None` if lico does not know it.
pub fn find(env: &Environment) -> Option<&'static Desktop> {
    DESKTOPS
        .iter()
        .find(|d| env.desktop_names().any(|name| d.ids.contains(&name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop(session: &str, current: &str) -> Option<&'static Desktop> {
        find(&Environment {
            desktop: Some(session.into()),
            current_desktop: Some(current.into()),
            ..Environment::default()
        })
    }

    #[test]
    fn found_by_any_of_its_names() {
        let program = |s, c| desktop(s, c).map(|d| (d.logout[0].0, d.logout[0].1.last().copied()));
        let gnome = Some(("gdbus", Some("1")));
        assert_eq!(program("ubuntu", "ubuntu:gnome"), gnome);
        assert_eq!(program("my-session", "gnome-classic:gnome"), gnome);
        assert_eq!(program("sway", ""), Some(("swaymsg", Some("exit"))));
        assert_eq!(program("enlightenment", "enlightenment"), None);
    }

    #[test]
    fn descendants_of_gnome_keep_their_own_lock_screen() {
        assert_eq!(
            desktop("budgie-desktop", "budgie:gnome").unwrap().lock,
            LockCheck::Unknown
        );
        assert_eq!(desktop("gnome", "gnome").unwrap().lock, LockCheck::Hint);
    }
}
