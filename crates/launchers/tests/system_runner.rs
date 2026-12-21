//! `SystemRunner` with real processes (`sh`, `sleep`): orphan following, polite and forced
//! stop of the whole process group, environment, working dir and output file.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use launchers::{SystemRunner, adopt_orphans};
use lico_core::model::LaunchSpec;
use lico_core::services::ProcessRunner;

fn sh(script: &str) -> LaunchSpec {
    LaunchSpec::new("sh").arg("-c").arg(script)
}

#[test]
fn waits_for_orphaned_children() {
    adopt_orphans().unwrap();
    let start = Instant::now();
    let mut p = SystemRunner::default()
        .spawn(&sh("sleep 0.5 & exit 3"))
        .unwrap();
    assert_eq!(p.wait().unwrap().code, Some(3));
    assert!(
        start.elapsed() >= Duration::from_millis(450),
        "followed the background sleep"
    );
}

#[test]
fn terminate_stops_the_group() {
    adopt_orphans().unwrap();
    let mut p = SystemRunner::default()
        .spawn(&sh("sleep 30 & sleep 30"))
        .unwrap();
    let start = Instant::now();
    p.control().terminate().unwrap();
    assert_eq!(p.wait().unwrap().code, None);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn kill_stops_a_group_ignoring_terminate() {
    adopt_orphans().unwrap();
    let mut p = SystemRunner::default()
        .spawn(&sh("trap '' TERM; while :; do sleep 0.1; done"))
        .unwrap();
    let control = p.control();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(p.wait().map(|s| s.code)).unwrap());
    std::thread::sleep(Duration::from_millis(200));
    control.terminate().unwrap();
    assert!(
        rx.recv_timeout(Duration::from_millis(500)).is_err(),
        "TERM ignored"
    );
    control.kill().unwrap();
    let code = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(code, None);
    // Stopping a game that is already gone is fine.
    control.kill().unwrap();
}

#[test]
fn passes_env_working_dir_and_writes_output() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("logs/game.log");
    let mut spec = sh("echo \"$LICO_TEST\"; pwd; echo oops >&2");
    spec.env.insert("LICO_TEST".into(), "hello world".into());
    spec.working_dir = Some(dir.path().to_path_buf());
    let runner = SystemRunner {
        output: Some(log.clone()),
        scopes: None,
    };
    assert_eq!(runner.spawn(&spec).unwrap().wait().unwrap().code, Some(0));
    let text = std::fs::read_to_string(&log).unwrap();
    let cwd = std::fs::canonicalize(dir.path()).unwrap();
    assert_eq!(text, format!("hello world\n{}\noops\n", cwd.display()));
}

#[test]
fn missing_program_is_an_error() {
    let err = SystemRunner::default()
        .spawn(&LaunchSpec::new("/nonexistent/lico-game"))
        .err()
        .unwrap();
    assert!(err.to_string().contains("/nonexistent/lico-game"));
}
