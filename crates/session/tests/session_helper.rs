//! `packaging/session/lico-session-helper` (root part of the switch) run in a temporary folder
//! with fake `loginctl`, `systemctl`, `systemd-run` and `busctl`: what each display manager is
//! told, that nothing is left afterwards, and what is refused.

#![allow(clippy::unwrap_used)]

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Pc {
    tmp: tempfile::TempDir,
    uid: u32,
}

impl Pc {
    /// A PC with the sessions `lico` and `sway`; session 3 is the user's.
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let uid = tmp.path().metadata().unwrap().uid();
        let pc = Self { tmp, uid };
        for (name, body) in [
            (
                "loginctl",
                r#"case "$1" in
list-sessions) for f in "$LICO_TEST_ROOT"/s/*; do echo "$(basename "$f") x"; done ;;
*) sed -n "s/^$4=//p" "$LICO_TEST_ROOT/s/$2" ;;
esac"#,
            ),
            // The restarted display manager opens session 9: keeps a copy of what it was told.
            (
                "systemctl",
                r#"case "$*" in
*ExecStart*) echo "{ path=greetd ; argv[]=greetd --config /etc/greetd/c.toml ; ignore_errors=no }" ;;
*" Id "*) echo greetd.service ;;
restart*) cd "$LICO_TEST_ROOT"; cat $(find etc run -name '*lico*' -type f; ls run/gdm/custom.conf run/lico/* 2>/dev/null) >told
    sed 's/^State=.*/State=active/' s/3 >s/9 ;;
esac"#,
            ),
            (
                "systemd-run",
                r#"while [ "$1" != /bin/sh ]; do shift; done; unset PKEXEC_UID; exec "$@""#,
            ),
            ("busctl", ""),
        ] {
            let log = format!("echo \"{name} $*\" >>\"$LICO_TEST_ROOT/calls\"");
            let file = pc.write(
                &format!("bin/{name}"),
                &format!("#!/bin/sh\n{log}\n{body}\n"),
            );
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let sessions = "usr/share/wayland-sessions";
        pc.write(
            &format!("{sessions}/lico.desktop"),
            "Exec=/x/lico-session\nDesktopNames=lico\n",
        );
        pc.write(
            &format!("{sessions}/sway.desktop"),
            "Exec=sway\nDesktopNames=sway;wlroots\n",
        );
        pc.session("3", uid, "closing");
        pc
    }

    fn path(&self, file: &str) -> PathBuf {
        self.tmp.path().join(file)
    }

    fn write(&self, file: &str, text: &str) -> PathBuf {
        let path = self.path(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.path(file)).unwrap_or_default()
    }

    fn session(&self, id: &str, user: u32, state: &str) {
        let text = format!("User={user}\nSeat=seat0\nClass=user\nType=wayland\nState={state}\n");
        self.write(&format!("s/{id}"), &text);
    }

    /// Runs the helper as pkexec does; its error output if it refuses.
    fn helper(&self, args: &[&str]) -> Result<(), String> {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packaging/session/lico-session-helper");
        let path = format!(
            "{}:{}",
            self.path("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let out = Command::new("sh")
            .arg(script)
            .args(args)
            .env("PATH", path)
            .env("PKEXEC_UID", self.uid.to_string())
            .env("LICO_TEST_ROOT", self.tmp.path())
            .env("LICO_TEST_PAUSE", "0.001")
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        if out.status.success() {
            Ok(())
        } else {
            Err(err)
        }
    }

    /// Files of lico still there.
    fn left(&self) -> bool {
        [
            "etc/sddm.conf.d",
            "etc/plasmalogin.conf.d",
            "etc/lightdm/lightdm.conf.d",
        ]
        .iter()
        .any(|d| self.path(d).join("zz-lico.conf").exists())
            || self.path("run/lico").exists()
            || self.path("run/systemd/system/greetd.service.d").exists()
            || self.read("run/gdm/custom.conf").contains("lico")
    }
}

#[test]
fn restarted_display_managers_are_told_then_cleaned() {
    for (manager, told) in [
        ("plasmalogin", "Session=lico.desktop"),
        ("lightdm", "autologin-session=lico"),
        ("gdm", "AutomaticLoginEnable=true"),
        ("greetd", "exec /x/lico-session"),
    ] {
        let pc = Pc::new();
        let own = "[initial_session]\ncommand = \"mine\"\nuser = \"me\"\n\n[default_session]\ncommand = \"greeter\"\n";
        pc.write("etc/greetd/c.toml", own);
        pc.write("run/greetd.run", "");
        pc.helper(&["console", manager, "3", "sway"]).unwrap();
        let text = pc.read("told");
        assert!(text.contains(told), "{manager}: {text}");
        assert!(!text.contains("mine"), "{manager}: {text}");
        assert!(!pc.left(), "{manager}");
        let calls = pc.read("calls");
        // The next login of the user is the desktop again.
        let last = calls.rfind("SetSession s ").unwrap();
        assert!(calls[last..].starts_with("SetSession s sway"), "{calls}");
        if manager == "greetd" {
            assert!(text.contains("command = \"greeter\""), "{text}");
            assert!(
                text.contains("command = \"sh /run/lico/session\""),
                "{text}"
            );
            assert!(!pc.path("run/greetd.run").exists());
            assert_eq!(pc.read("etc/greetd/c.toml"), own);
        }
    }
}

#[test]
fn volatile_settings_of_gdm_are_kept() {
    let pc = Pc::new();
    let own = "[daemon]\nWaylandEnable=true\n";
    pc.write("run/gdm/custom.conf", own);
    pc.helper(&["desktop", "gdm", "3", "sway"]).unwrap();
    assert!(pc.read("told").contains("WaylandEnable=true"));
    assert_eq!(pc.read("run/gdm/custom.conf"), own);
    assert!(!pc.left());
}

#[test]
fn sddm_is_told_at_once_and_not_restarted() {
    let pc = Pc::new();
    pc.helper(&["console", "sddm", "3", "sway"]).unwrap();
    let conf = "etc/sddm.conf.d/zz-lico.conf";
    assert!(pc.read(conf).contains("Session=lico.desktop\nRelogin=true"));
    // Written by the lico-session of an older version.
    pc.helper(&["desktop", "sway"]).unwrap();
    assert!(pc.read(conf).contains("Session=sway.desktop"));
    assert!(!pc.read("calls").contains("restart"));
    pc.helper(&["restore"]).unwrap();
    assert!(!pc.left());
}

#[test]
fn a_cancelled_logout_changes_nothing() {
    let pc = Pc::new();
    pc.session("3", pc.uid, "active");
    pc.helper(&["console", "gdm", "3", "sway"]).unwrap();
    assert!(!pc.read("calls").contains("restart"));
    assert!(!pc.left());
}

#[test]
fn unsafe_requests_are_refused() {
    let pc = Pc::new();
    let refused = |args: &[&str], why: &str| {
        let err = pc.helper(args).unwrap_err();
        assert!(err.contains(why), "{args:?}: {err}");
    };
    refused(&["console", "gdm", "3", "../sway"], "unknown session");
    refused(&["console", "gdm", "3", "gnome"], "unknown session");
    refused(&["console", "xdm", "3", "sway"], "unknown display manager");
    refused(&["console", "gdm", "../3", "sway"], "bad session id");
    // What only the service may ask: it names the user.
    refused(
        &["run", "desktop", "gdm", "0", "3", "sway"],
        "not for users",
    );
    pc.session("4", pc.uid + 1, "active");
    refused(&["console", "gdm", "4", "sway"], "not yours");
    // Restarting the display manager would close that user's desktop.
    refused(&["console", "gdm", "3", "sway"], "another user");
    assert!(!pc.read("calls").contains("restart"));
    assert!(!pc.left());
}
