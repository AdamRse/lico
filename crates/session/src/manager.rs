//! `Manager`: the display managers (login screens) able to open the dedicated session by
//! themselves, and what may prevent it on a PC (`obstacle`). How each one is told is in
//! `packaging/session/lico-session-helper`, which runs as root; the names must match.

use std::path::{Path, PathBuf};

use crate::login_conf;

/// A supported display manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Sddm,
    PlasmaLogin,
    Gdm,
    LightDm,
    /// Also COSMIC's login screen, which runs on greetd.
    Greetd,
}

impl Manager {
    /// From the name of its systemd service.
    pub fn from_service(name: &str) -> Option<Self> {
        Some(match name {
            "sddm" => Self::Sddm,
            "plasmalogin" => Self::PlasmaLogin,
            "gdm" | "gdm3" => Self::Gdm,
            "lightdm" => Self::LightDm,
            "greetd" | "cosmic-greeter" => Self::Greetd,
            _ => return None,
        })
    }

    /// Name for the helper, the session script and the logs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sddm => "sddm",
            Self::PlasmaLogin => "plasmalogin",
            Self::Gdm => "gdm",
            Self::LightDm => "lightdm",
            Self::Greetd => "greetd",
        }
    }

    /// SDDM logs in again by itself when a session ends. The others do it only when they start:
    /// the helper restarts them once the session has ended.
    pub fn logs_in_again(self) -> bool {
        self == Self::Sddm
    }

    /// Why this PC's settings (under `root`, `/` outside tests) prevent the switch; `groups`
    /// gives the names of the user's groups.
    pub fn obstacle(self, root: &Path, groups: impl Fn() -> Option<String>) -> Option<String> {
        let read = |path: &str| {
            let bytes = std::fs::read(root.join(path)).ok()?;
            Some(String::from_utf8_lossy(&bytes).into_owned())
        };
        let conflict = |path: &str, find: fn(&str) -> Option<String>| {
            let key = find(&read(path)?)?;
            Some(format!(
                "/{path} sets {key}, which overrides lico's autologin: move it to a file in /{path}.d/"
            ))
        };
        match self {
            Self::Sddm => conflict("etc/sddm.conf", login_conf::sddm_autologin),
            Self::PlasmaLogin => conflict("etc/plasmalogin.conf", login_conf::sddm_autologin),
            Self::LightDm => conflict("etc/lightdm/lightdm.conf", login_conf::lightdm_autologin)
                .or_else(|| {
                    // Arch: autologin is refused outside this group.
                    let pam = read("etc/pam.d/lightdm-autologin")?;
                    let group = login_conf::required_group(&pam)?;
                    let groups = groups().unwrap_or_default();
                    (!groups.split_whitespace().any(|g| g == group)).then(|| {
                        format!("LightDM logs in by itself only the members of the group {group}")
                    })
                }),
            Self::Gdm | Self::Greetd => None,
        }
    }
}

/// Name of the session file (without `.desktop`) in `dirs` to come back to: the one the display
/// manager names, else the one of the desktop in `names`. Also whether it is an X11 session.
pub fn return_session(
    dirs: &[PathBuf],
    named: Option<&str>,
    names: &[&str],
) -> Option<(String, bool)> {
    let x11 = |dir: &Path| dir.ends_with("xsessions");
    if let Some(name) = named
        && let Some(dir) = dirs
            .iter()
            .find(|d| d.join(format!("{name}.desktop")).is_file())
    {
        return Some((name.to_owned(), x11(dir)));
    }
    for dir in dirs {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        files.sort();
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let stem = file.file_stem().and_then(|s| s.to_str());
            let is_it = |n: &str| names.iter().any(|wanted| n.eq_ignore_ascii_case(wanted));
            let listed = text
                .lines()
                .find_map(|l| l.strip_prefix("DesktopNames="))
                .is_some_and(|l| l.split(';').any(is_it));
            if let Some(stem) = stem.filter(|s| listed || is_it(s)) {
                return Some((stem.to_owned(), x11(dir)));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn names_go_both_ways() {
        for m in [
            Manager::Sddm,
            Manager::PlasmaLogin,
            Manager::Gdm,
            Manager::LightDm,
            Manager::Greetd,
        ] {
            assert_eq!(Manager::from_service(m.name()), Some(m));
        }
        assert_eq!(Manager::from_service("gdm3"), Some(Manager::Gdm));
        assert_eq!(
            Manager::from_service("cosmic-greeter"),
            Some(Manager::Greetd)
        );
        assert_eq!(Manager::from_service("ly"), None);
    }

    #[test]
    fn an_autologin_in_the_main_file_is_an_obstacle() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let obstacle = |m: Manager| m.obstacle(root, || None);
        assert_eq!(obstacle(Manager::PlasmaLogin), None);
        write(root, "etc/plasmalogin.conf", "[Autologin]\nUser=me\n");
        assert!(obstacle(Manager::PlasmaLogin).unwrap().contains("User"));
        assert_eq!(obstacle(Manager::Sddm), None);
        write(
            root,
            "etc/lightdm/lightdm.conf",
            "[Seat:*]\nautologin-user=me\n",
        );
        assert!(obstacle(Manager::LightDm).unwrap().contains("autologin"));
    }

    #[test]
    fn lightdm_on_arch_needs_the_group() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "etc/pam.d/lightdm-autologin",
            "auth [success=1 default=ignore] pam_succeed_if.so user ingroup autologin\n",
        );
        let with =
            |groups: &'static str| Manager::LightDm.obstacle(tmp.path(), || Some(groups.into()));
        assert!(with("me wheel\n").unwrap().contains("autologin"));
        assert_eq!(with("me autologin wheel\n"), None);
    }

    #[test]
    fn return_session_by_file_name_then_by_desktop() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(
            root,
            "wayland-sessions/cosmic.desktop",
            "DesktopNames=COSMIC\n",
        );
        write(root, "xsessions/xfce.desktop", "DesktopNames=XFCE\n");
        let dirs = [root.join("wayland-sessions"), root.join("xsessions")];
        let get = |named, names: &[&str]| return_session(&dirs, named, names);
        assert_eq!(get(Some("xfce"), &[]), Some(("xfce".into(), true)));
        assert_eq!(get(None, &["cosmic"]), Some(("cosmic".into(), false)));
        assert_eq!(get(Some("gone"), &["x"]), None);
    }
}
