//! `SystemRunner` with systemd scopes and real processes: processes leaving the process group
//! (`setsid`, like Wine) are still followed and stopped. Skipped where no systemd user
//! session exists (CI containers). No subreaper here, as in the app when scopes are used.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use launchers::{Scopes, SystemRunner};
use lico_core::model::LaunchSpec;
use lico_core::services::ProcessRunner;

fn runner() -> Option<SystemRunner> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
    let scopes = Scopes::detect(std::env::var_os("PATH").as_deref(), runtime.as_deref());
    if scopes.is_none() {
        eprintln!("no systemd user session: scope tests skipped");
    }
    scopes.map(|s| SystemRunner {
        output: None,
        scopes: Some(s),
    })
}

fn sh(script: &str) -> LaunchSpec {
    LaunchSpec::new("sh").arg("-c").arg(script)
}

#[test]
fn follows_processes_that_left_the_group() {
    let Some(runner) = runner() else { return };
    let start = Instant::now();
    let mut p = runner.spawn(&sh("setsid sleep 0.8 & exit 3")).unwrap();
    assert_eq!(p.wait().unwrap().code, Some(3));
    assert!(
        start.elapsed() >= Duration::from_millis(700),
        "followed the detached sleep"
    );
}

#[test]
fn terminate_and_kill_reach_detached_processes() {
    let Some(runner) = runner() else { return };
    let mut p = runner
        .spawn(&sh(
            "setsid sh -c \"trap '' TERM; while :; do sleep 0.1; done\" & sleep 30",
        ))
        .unwrap();
    let control = p.control();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(p.wait().map(|s| s.code)).unwrap());
    std::thread::sleep(Duration::from_millis(400));
    control.terminate().unwrap();
    assert!(
        rx.recv_timeout(Duration::from_millis(600)).is_err(),
        "the detached loop ignores TERM"
    );
    control.kill().unwrap();
    let code = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(code, None);
    control.kill().unwrap();
}

/// Like `flatpak run`: the program moves itself into a scope of its own (same pid).
fn self_scoped(command: &str) -> LaunchSpec {
    sh(&format!(
        "exec systemd-run --user --scope --collect --quiet -- sh -c '{command}'"
    ))
}

#[test]
fn follows_a_program_that_moves_into_its_own_scope() {
    let Some(runner) = runner() else { return };
    let start = Instant::now();
    let mut p = runner.spawn(&self_scoped("sleep 0.8")).unwrap();
    p.wait().unwrap();
    assert!(
        start.elapsed() >= Duration::from_millis(700),
        "followed into its own scope"
    );
}

#[test]
fn stops_a_program_that_moved_into_its_own_scope() {
    let Some(runner) = runner() else { return };
    let mut p = runner.spawn(&self_scoped("sleep 30")).unwrap();
    let control = p.control();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(p.wait().map(|s| s.code)).unwrap());
    std::thread::sleep(Duration::from_millis(500));
    control.terminate().unwrap();
    rx.recv_timeout(Duration::from_secs(5))
        .expect("terminate reached the moved program")
        .unwrap();
}
