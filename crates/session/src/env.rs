//! `Environment`: what kind of graphical session lico runs in (Wayland/X11, desktop, display
//! manager, dedicated lico session), read from `XDG_*` variables, `loginctl` and the systemd
//! `display-manager.service` link. I/O goes through `Probe` so detection is unit-tested.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `XDG_SESSION_DESKTOP` of lico's dedicated session (`lico.desktop`).
pub const LICO_DESKTOP: &str = "lico";

/// Reads the system (mocked in tests).
pub trait Probe {
    /// Environment variable, `None` when unset or empty.
    fn var(&self, name: &str) -> Option<String>;
    /// Standard output of a command, `None` if it failed.
    fn output(&self, program: &str, args: &[&str]) -> Option<String>;
    /// Target of a symbolic link.
    fn read_link(&self, path: &Path) -> Option<PathBuf>;
}

/// `Probe` on the real system.
pub struct SystemProbe;

impl Probe for SystemProbe {
    fn var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }

    fn output(&self, program: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(program).args(args).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn read_link(&self, path: &Path) -> Option<PathBuf> {
        std::fs::read_link(path).ok()
    }
}

/// The graphical session lico runs in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Environment {
    /// `wayland`, `x11`, `tty`... (`None` = unknown).
    pub session_type: Option<String>,
    /// Desktop of the session, lowercase (`kde`, `gnome`, `lico`...).
    pub desktop: Option<String>,
    /// `XDG_CURRENT_DESKTOP`, lowercase (`ubuntu:gnome`): the desktop and the ones it descends from.
    pub current_desktop: Option<String>,
    /// Display manager, lowercase (`sddm`, `gdm`, `plasmalogin`...).
    pub display_manager: Option<String>,
    /// logind session id (`XDG_SESSION_ID`).
    pub session_id: Option<String>,
    /// Session file name without `.desktop` (`plasma`), from `DESKTOP_SESSION`.
    pub session_name: Option<String>,
    /// A display server is reachable (`WAYLAND_DISPLAY` or `DISPLAY`).
    pub graphical: bool,
    /// lico runs inside gamescope (`GAMESCOPE_WAYLAND_DISPLAY`), dedicated session or nested.
    pub gamescope: bool,
}

impl Environment {
    /// Whether lico runs in its own dedicated session (console mode through the display manager).
    pub fn in_lico_session(&self) -> bool {
        self.desktop.as_deref() == Some(LICO_DESKTOP)
    }

    /// Every name the desktop gives itself, lowercase.
    pub fn desktop_names(&self) -> impl Iterator<Item = &str> {
        [&self.desktop, &self.current_desktop]
            .into_iter()
            .flatten()
            // Plasma Login Manager passes the list as it is in the session file (`sway;wlroots`).
            .flat_map(|names| names.split([':', ';']))
            .filter(|name| !name.is_empty())
    }
}

/// Reads the environment through `probe`.
pub fn detect(probe: &dyn Probe) -> Environment {
    let session_id = probe.var("XDG_SESSION_ID");
    let logind = session_id
        .as_deref()
        .and_then(|id| {
            probe.output(
                "loginctl",
                &[
                    "show-session",
                    id,
                    "-p",
                    "Type",
                    "-p",
                    "Desktop",
                    "-p",
                    "Service",
                ],
            )
        })
        .unwrap_or_default();
    let field = |name: &str| {
        logind.lines().find_map(|l| {
            l.strip_prefix(name)
                .and_then(|r| r.strip_prefix('='))
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_lowercase)
        })
    };
    let lower = |v: Option<String>| v.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
    let session_type = lower(probe.var("XDG_SESSION_TYPE")).or_else(|| field("Type"));
    let current_desktop = lower(probe.var("XDG_CURRENT_DESKTOP"));
    let desktop = lower(probe.var("XDG_SESSION_DESKTOP"))
        .or_else(|| field("Desktop"))
        .or_else(|| {
            Some(
                current_desktop
                    .as_ref()?
                    .split([':', ';'])
                    .next()?
                    .to_owned(),
            )
        });
    let display_manager = probe
        .read_link(Path::new("/etc/systemd/system/display-manager.service"))
        .and_then(|p| unit_name(&p))
        // openSUSE's own service starts the display manager chosen in its settings.
        .filter(|name| !name.starts_with("display-manager"))
        .or_else(|| field("Service").map(|s| pam_service_manager(&s)));
    let session_name = probe.var("DESKTOP_SESSION").and_then(|s| {
        let name = s.rsplit('/').next().unwrap_or_default();
        let name = name.strip_suffix(".desktop").unwrap_or(name);
        (!name.is_empty()).then(|| name.to_owned())
    });
    Environment {
        session_type,
        desktop,
        current_desktop,
        display_manager,
        session_id,
        session_name,
        graphical: probe.var("WAYLAND_DISPLAY").is_some() || probe.var("DISPLAY").is_some(),
        gamescope: probe.var("GAMESCOPE_WAYLAND_DISPLAY").is_some(),
    }
}

/// `sddm` from `/usr/lib/systemd/system/sddm.service`.
fn unit_name(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    name.strip_suffix(".service")
        .map(str::to_lowercase)
        .filter(|n| !n.is_empty())
}

/// Display manager from the logind PAM service (`sddm-autologin` → `sddm`, `gdm-password` → `gdm`).
fn pam_service_manager(service: &str) -> String {
    service.split('-').next().unwrap_or(service).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Fake {
        vars: BTreeMap<&'static str, &'static str>,
        loginctl: Option<&'static str>,
        link: Option<&'static str>,
    }

    impl Probe for Fake {
        fn var(&self, name: &str) -> Option<String> {
            self.vars.get(name).map(|v| (*v).to_owned())
        }
        fn output(&self, program: &str, args: &[&str]) -> Option<String> {
            assert_eq!(program, "loginctl");
            assert_eq!(args[1], "7");
            self.loginctl.map(str::to_owned)
        }
        fn read_link(&self, _: &Path) -> Option<PathBuf> {
            self.link.map(PathBuf::from)
        }
    }

    #[test]
    fn plasma_wayland_on_sddm() {
        let probe = Fake {
            vars: [
                ("XDG_SESSION_ID", "7"),
                ("XDG_SESSION_TYPE", "wayland"),
                ("XDG_SESSION_DESKTOP", "KDE"),
                ("WAYLAND_DISPLAY", "wayland-0"),
                (
                    "DESKTOP_SESSION",
                    "/usr/share/wayland-sessions/plasma.desktop",
                ),
            ]
            .into(),
            loginctl: Some("Type=wayland\nDesktop=KDE\nService=sddm-autologin\n"),
            link: Some("/usr/lib/systemd/system/sddm.service"),
        };
        let env = detect(&probe);
        assert_eq!(env.session_type.as_deref(), Some("wayland"));
        assert_eq!(env.desktop.as_deref(), Some("kde"));
        assert_eq!(env.display_manager.as_deref(), Some("sddm"));
        assert_eq!(env.session_name.as_deref(), Some("plasma"));
        assert!(env.graphical && !env.in_lico_session());
    }

    #[test]
    fn falls_back_on_loginctl_and_detects_the_lico_session() {
        let probe = Fake {
            vars: [("XDG_SESSION_ID", "7"), ("DISPLAY", ":1")].into(),
            loginctl: Some("Type=wayland\nDesktop=lico\nService=gdm-autologin\n"),
            link: None,
        };
        let env = detect(&probe);
        assert_eq!(env.session_type.as_deref(), Some("wayland"));
        assert_eq!(env.display_manager.as_deref(), Some("gdm"));
        assert!(env.in_lico_session());
    }

    #[test]
    fn opensuse_service_is_not_the_display_manager() {
        let probe = Fake {
            vars: [
                ("XDG_SESSION_ID", "7"),
                ("XDG_CURRENT_DESKTOP", "GNOME-Classic:GNOME"),
            ]
            .into(),
            loginctl: Some("Type=wayland\nDesktop=\nService=gdm-password\n"),
            link: Some("/usr/lib/systemd/system/display-manager-legacy.service"),
        };
        let env = detect(&probe);
        assert_eq!(env.display_manager.as_deref(), Some("gdm"));
        assert_eq!(env.desktop.as_deref(), Some("gnome-classic"));
        let names: Vec<&str> = env.desktop_names().collect();
        assert_eq!(names, ["gnome-classic", "gnome-classic", "gnome"]);
        let env = Environment {
            desktop: Some("sway;wlroots".into()),
            ..Environment::default()
        };
        assert!(env.desktop_names().eq(["sway", "wlroots"]));
    }

    #[test]
    fn nothing_known() {
        let env = detect(&Fake::default());
        assert_eq!(env, Environment::default());
    }
}
