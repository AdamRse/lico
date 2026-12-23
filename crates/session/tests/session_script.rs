//! `packaging/session/lico-session` run with fake `gamescope`, `lico` and `pkexec`: whatever
//! gamescope does while closing, the desktop autologin is prepared and the session ends soon.

#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Runs its command like gamescope, then `closing`.
fn gamescope(closing: &str) -> String {
    format!("while [ \"$1\" != -- ]; do shift; done; shift\n\"$@\"\n{closing}")
}

fn program(dir: &Path, name: &str, body: &str) {
    let file = dir.join(name);
    std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Session log, `pkexec` calls and duration of a session.
fn run(gamescope: &str, delay: &str) -> (String, String, Duration) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for d in ["bin", "config/lico", "data/lico"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    program(&root.join("bin"), "gamescope", gamescope);
    program(&root.join("bin"), "lico", "echo \"lico $*\"; exit 3");
    let calls = root.join("calls");
    let pkexec = format!("shift; echo \"$*\" >>'{}'", calls.display());
    program(&root.join("bin"), "pkexec", &pkexec);
    std::fs::write(root.join("data/lico/return-session"), "gnome\ngdm\n").unwrap();
    let env = format!("GAMESCOPE_CLOSE_DELAY={delay}\n");
    std::fs::write(root.join("config/lico/session.env"), env).unwrap();

    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/session/lico-session");
    let path = format!(
        "{}:{}",
        root.join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    let start = Instant::now();
    let status = Command::new("sh")
        .arg(script)
        .env("PATH", path)
        .env("HOME", root)
        .env("XDG_SESSION_ID", "7")
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_STATE_HOME", root.join("state"))
        .status()
        .unwrap();
    let took = start.elapsed();
    assert!(status.success());
    let log = std::fs::read_to_string(root.join("state/lico/session.log")).unwrap();
    (log, std::fs::read_to_string(calls).unwrap(), took)
}

const CALLS: &str = "restore\ndesktop gdm 7 gnome\n";

#[test]
fn gamescope_hanging_while_closing_is_killed() {
    // `exec`: the hung process is the one the script started.
    let (log, calls, took) = run(&gamescope("exec sleep 30"), "0.3");
    assert!(took < Duration::from_secs(10), "{took:?}\n{log}");
    assert!(log.contains("lico --mode console"), "{log}");
    assert!(log.contains("lico ended with code 3"), "{log}");
    assert!(log.contains("gamescope ended with code 137"), "{log}");
    assert_eq!(calls, CALLS);
}

#[test]
fn gamescope_closing_by_itself_is_left_alone() {
    let (log, calls, took) = run(&gamescope("sleep 0.2; exit 5"), "20");
    assert!(took < Duration::from_secs(10), "{took:?}\n{log}");
    assert!(log.contains("gamescope ended with code 5"), "{log}");
    assert!(!log.contains("killed"), "{log}");
    assert_eq!(calls, CALLS);
}

#[test]
fn gamescope_crashing_before_lico_ends_the_session() {
    let (log, calls, took) = run("exit 139", "20");
    assert!(took < Duration::from_secs(10), "{took:?}\n{log}");
    assert!(log.contains("gamescope ended with code 139"), "{log}");
    assert_eq!(calls, CALLS);
}
