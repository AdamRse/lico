//! Whether console mode may be started from outside a lico window (gamepad combo): never while
//! the screen is locked or another user is in front of the PC. The dedicated session logs in by
//! itself, so without this check a gamepad would open a locked PC.

use crate::env::{Environment, Probe};

/// True when this session is in front and unlocked. A missing answer counts as locked.
pub fn unlocked(probe: &dyn Probe, env: &Environment) -> bool {
    let Some(id) = &env.session_id else {
        return false;
    };
    let logind = probe
        .output(
            "loginctl",
            &["show-session", id, "-p", "Active", "-p", "LockedHint"],
        )
        .unwrap_or_default();
    let has = |line: &str| logind.lines().any(|l| l.trim() == line);
    if !has("Active=yes") || !has("LockedHint=no") {
        return false;
    }
    // Plasma never sets LockedHint: its lock screen answers here instead. Other desktops may not
    // have this service, and set the hint.
    let locker = probe.output(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.ScreenSaver",
            "--object-path",
            "/org/freedesktop/ScreenSaver",
            "--method",
            "org.freedesktop.ScreenSaver.GetActive",
        ],
    );
    match locker.as_deref().map(str::trim) {
        Some("(false,)") => true,
        Some(_) => false,
        None => !env.desktop.as_deref().is_some_and(is_plasma),
    }
}

fn is_plasma(desktop: &str) -> bool {
    desktop
        .split(':')
        .any(|part| part == "kde" || part.starts_with("plasma"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    struct Pc {
        logind: Option<&'static str>,
        locker: Option<&'static str>,
    }

    impl Probe for Pc {
        fn var(&self, _: &str) -> Option<String> {
            None
        }
        fn output(&self, program: &str, _: &[&str]) -> Option<String> {
            match program {
                "loginctl" => self.logind,
                _ => self.locker,
            }
            .map(str::to_owned)
        }
        fn read_link(&self, _: &Path) -> Option<PathBuf> {
            None
        }
    }

    fn check(desktop: &str, logind: Option<&'static str>, locker: Option<&'static str>) -> bool {
        let env = Environment {
            session_id: Some("1".into()),
            desktop: Some(desktop.into()),
            ..Environment::default()
        };
        unlocked(&Pc { logind, locker }, &env)
    }

    const FREE: Option<&str> = Some("Active=yes\nLockedHint=no\n");

    #[test]
    fn plasma_needs_its_lock_screen_to_answer() {
        assert!(check("kde", FREE, Some("(false,)\n")));
        assert!(!check("kde", FREE, Some("(true,)\n")));
        assert!(!check("kde", FREE, None));
    }

    #[test]
    fn other_desktops_rely_on_the_hint() {
        assert!(check("gnome", FREE, None));
        assert!(!check("gnome", Some("Active=yes\nLockedHint=yes\n"), None));
    }

    #[test]
    fn another_user_or_no_answer_counts_as_locked() {
        assert!(!check("gnome", Some("Active=no\nLockedHint=no\n"), None));
        assert!(!check("gnome", None, None));
        let pc = Pc {
            logind: FREE,
            locker: Some("(false,)"),
        };
        assert!(!unlocked(&pc, &Environment::default()));
    }
}
