//! Tests of `SddmBackend`: availability checks, switch commands and undo on failure.

use std::sync::{Arc, Mutex};

use super::*;

#[derive(Clone, Default)]
struct Log {
    calls: Arc<Mutex<Vec<String>>>,
    fail_on: Option<&'static str>,
}

impl Runner for Log {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        let line = format!("{program} {}", args.join(" "));
        self.calls.lock().unwrap().push(line.clone());
        match self.fail_on {
            Some(p) if line.contains(p) => Err("boom".into()),
            _ => Ok(()),
        }
    }
}

struct Setup {
    _tmp: tempfile::TempDir,
    backend: SddmBackend,
    log: Log,
}

fn setup(fail_on: Option<&'static str>) -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for f in [
        "lib/lico/lico-session-helper",
        "sessions/lico.desktop",
        "bin/pkexec",
        "bin/gamescope",
        "bin/loginctl",
    ] {
        let p = root.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "").unwrap();
    }
    let log = Log {
        fail_on,
        ..Log::default()
    };
    let backend = SddmBackend {
        env: Environment {
            display_manager: Some("sddm".into()),
            session_id: Some("3".into()),
            session_name: Some("plasma".into()),
            desktop: Some("kde".into()),
            graphical: true,
            ..Environment::default()
        },
        files: SddmFiles {
            helpers: vec![
                root.join("missing"),
                root.join("lib/lico/lico-session-helper"),
            ],
            session_dirs: vec![root.join("sessions")],
            return_session: root.join("data/return-session"),
        },
        path: vec![root.join("bin")],
        runner: Box::new(log.clone()),
    };
    Setup {
        _tmp: tmp,
        backend,
        log,
    }
}

#[test]
fn available_only_with_sddm_and_installed_files() {
    let mut s = setup(None);
    assert!(s.backend.is_available(), "{:?}", s.backend.missing());
    s.backend.path.clear();
    assert!(s.backend.missing().unwrap().contains("pkexec"));
    s.backend.env.display_manager = Some("gdm".into());
    assert!(!s.backend.is_available());
}

#[test]
fn console_prepares_autologin_then_ends_the_session() {
    let s = setup(None);
    assert_eq!(s.backend.current_mode().unwrap(), Mode::Desktop);
    s.backend.switch_to(Mode::Console).unwrap();
    let calls = s.log.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].starts_with("pkexec ") && calls[0].ends_with("lico-session-helper console"));
    assert_eq!(calls[1], "loginctl terminate-session 3");
    let saved = std::fs::read_to_string(&s.backend.files.return_session).unwrap();
    assert_eq!(saved.trim(), "plasma");
}

#[test]
fn failed_logout_undoes_the_autologin() {
    let s = setup(Some("terminate-session"));
    assert!(s.backend.switch_to(Mode::Console).is_err());
    let calls = s.log.calls.lock().unwrap().clone();
    assert!(calls[2].ends_with("lico-session-helper restore"));
}

#[test]
fn inside_the_lico_session_nothing_is_run() {
    let mut s = setup(None);
    s.backend.env.desktop = Some("lico".into());
    assert_eq!(s.backend.current_mode().unwrap(), Mode::Console);
    s.backend.switch_to(Mode::Desktop).unwrap();
    s.backend.switch_to(Mode::Console).unwrap();
    assert!(s.log.calls.lock().unwrap().is_empty());
}
