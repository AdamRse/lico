//! Tests of `DedicatedBackend`: availability checks, switch commands and undo on failure.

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

    fn output(&self, program: &str, _args: &[&str]) -> Option<String> {
        (program == "kscreen-doctor").then(|| {
            r#"{"outputs":[
                {"name":"HDMI-A-3","enabled":true,"connected":true,"priority":1,"modes":[]},
                {"name":"DP-3","enabled":false,"connected":true,"priority":1,"modes":[
                    {"id":"1","refreshRate":24,"size":{"width":4096,"height":2160}},
                    {"id":"2","refreshRate":59.94,"size":{"width":1920,"height":1080}}]}]}"#
                .into()
        })
    }
}

struct Setup {
    _tmp: tempfile::TempDir,
    backend: DedicatedBackend,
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
        "bin/gdbus",
        "bin/systemd-run",
        "sessions/plasma.desktop",
        "xsessions/cinnamon.desktop",
    ] {
        let p = root.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "").unwrap();
    }
    let log = Log {
        fail_on,
        ..Log::default()
    };
    let backend = DedicatedBackend {
        env: Environment {
            display_manager: Some("sddm".into()),
            session_id: Some("3".into()),
            session_name: Some("plasma".into()),
            desktop: Some("kde".into()),
            graphical: true,
            ..Environment::default()
        },
        files: DedicatedFiles {
            helpers: vec![
                root.join("missing"),
                root.join("lib/lico/lico-session-helper"),
            ],
            session_dirs: vec![root.join("sessions")],
            return_session: root.join("data/return-session"),
            console_screen: root.join("data/console-screen"),
            desktop_dirs: vec![root.join("sessions"), root.join("xsessions")],
            root: root.to_owned(),
        },
        path: vec![root.join("bin")],
        runner: Box::new(log.clone()),
        setup: Box::new(ConsoleSetup::default),
        nvidia: false,
    };
    Setup {
        _tmp: tmp,
        backend,
        log,
    }
}

#[test]
fn available_only_when_everything_is_known_and_installed() {
    let mut s = setup(None);
    assert!(s.backend.is_available(), "{:?}", s.backend.missing());
    s.backend.env.desktop = Some("enlightenment".into());
    assert!(s.backend.missing().unwrap().contains("enlightenment"));
    s.backend.env.desktop = Some("kde".into());
    s.backend.path.clear();
    assert!(s.backend.missing().unwrap().contains("pkexec"));
    s.backend.env.display_manager = Some("ly".into());
    assert!(s.backend.missing().unwrap().contains("(ly)"));
}

#[test]
fn unavailable_when_sddm_conf_overrides_the_autologin() {
    let mut s = setup(None);
    let conf = s.backend.files.root.join("etc/sddm.conf");
    std::fs::create_dir_all(conf.parent().unwrap()).unwrap();
    std::fs::write(&conf, "[Theme]\nCurrent=breeze\n").unwrap();
    assert!(s.backend.is_available(), "{:?}", s.backend.missing());
    std::fs::write(&conf, "[Autologin]\nUser=me\nSession=plasma\n").unwrap();
    assert!(s.backend.missing().unwrap().contains("[Autologin]"));
    // Already in the console: nothing left to override.
    s.backend.env.desktop = Some("lico".into());
    assert!(s.backend.is_available(), "{:?}", s.backend.missing());
}

#[test]
fn console_prepares_autologin_then_ends_the_session() {
    let s = setup(None);
    assert_eq!(s.backend.current_mode().unwrap(), Mode::Desktop);
    s.backend.switch_to(Mode::Console).unwrap();
    let calls = s.log.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 3);
    assert!(
        calls[0].starts_with("pkexec ")
            && calls[0].ends_with("lico-session-helper console sddm 3 plasma")
    );
    assert!(calls[1].starts_with("systemd-run --user") && calls[1].contains(" sh 3 "));
    assert!(calls[2].ends_with("org.kde.Shutdown.logout"));
    // SDDM starts nothing after a terminated session (D045).
    assert!(!calls.iter().any(|c| c.contains("terminate-session")));
    let screen = std::fs::read_to_string(&s.backend.files.console_screen).unwrap();
    assert_eq!(screen, "HDMI-A-3\n");
    let saved = std::fs::read_to_string(&s.backend.files.return_session).unwrap();
    assert_eq!(saved, "plasma\nsddm\n");
}

#[test]
fn console_screen_of_the_settings_wins_when_plugged_in() {
    let written = |main: &'static str| {
        let mut s = setup(None);
        s.backend.setup = Box::new(move || ConsoleSetup {
            enabled: true,
            main_screen: main.into(),
            ..ConsoleSetup::default()
        });
        s.backend.switch_to(Mode::Console).unwrap();
        std::fs::read_to_string(&s.backend.files.console_screen).unwrap()
    };
    assert_eq!(written("DP-3"), "DP-3\n1920x1080@60\n");
    assert_eq!(written("DP-9"), "HDMI-A-3\n");
}

#[test]
fn unavailable_on_nvidia_when_the_console_is_not_on_the_main_screen() {
    let with = |main: &'static str, nvidia: bool| {
        let mut s = setup(None);
        s.backend.nvidia = nvidia;
        s.backend.setup = Box::new(move || ConsoleSetup {
            enabled: true,
            main_screen: main.into(),
            ..ConsoleSetup::default()
        });
        s
    };
    let mut s = with("DP-3", true);
    assert_eq!(s.backend.black_screen().as_deref(), Some("DP-3"));
    assert!(!s.backend.is_available() && s.backend.not_installed().is_none());
    s.backend.env.desktop = Some("lico".into());
    assert!(s.backend.is_available(), "already in the console");
    assert!(with("DP-3", false).backend.is_available());
    assert!(with("HDMI-A-3", true).backend.is_available());
    // Unplugged: the console goes to the desktop's main screen.
    assert!(with("DP-9", true).backend.is_available());
    // Screens of the console not set: main screen too.
    let mut s = setup(None);
    s.backend.nvidia = true;
    assert!(s.backend.is_available());
}

#[test]
fn failed_logout_undoes_the_autologin() {
    let s = setup(Some("Shutdown.logout"));
    assert!(s.backend.switch_to(Mode::Console).is_err());
    let calls = s.log.calls.lock().unwrap().clone();
    assert!(calls[3].ends_with("lico-session-helper cancel"));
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

/// Cinnamon (X11) on LightDM, like Linux Mint.
fn mint(fail_on: Option<&'static str>) -> Setup {
    let mut s = setup(fail_on);
    s.backend.env.display_manager = Some("lightdm".into());
    s.backend.env.desktop = Some("cinnamon".into());
    s.backend.env.session_name = Some("cinnamon".into());
    s
}

#[test]
fn other_login_screens_are_left_to_the_helper() {
    let s = mint(None);
    assert!(s.backend.is_available(), "{:?}", s.backend.missing());
    assert_eq!(s.backend.name(), "lightdm");
    s.backend.switch_to(Mode::Console).unwrap();
    let calls = s.log.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].ends_with("lico-session-helper console lightdm 3 cinnamon"));
    assert!(calls[1].ends_with("org.gnome.SessionManager.Logout 1"));
    let saved = std::fs::read_to_string(&s.backend.files.return_session).unwrap();
    assert_eq!(saved, "cinnamon\nlightdm\n");
}

#[test]
fn greetd_cannot_bring_an_x11_session_back() {
    let mut s = mint(None);
    s.backend.env.display_manager = Some("greetd".into());
    assert!(s.backend.missing().unwrap().contains("X11"));
}

#[test]
fn a_compositor_leaving_without_an_answer_is_not_a_failure() {
    let mut s = setup(Some("swaymsg"));
    let root = s.backend.files.root.clone();
    std::fs::write(root.join("bin/swaymsg"), "").unwrap();
    std::fs::write(root.join("sessions/sway.desktop"), "").unwrap();
    s.backend.env.desktop = Some("sway".into());
    s.backend.env.session_name = None;
    s.backend.env.display_manager = Some("greetd".into());
    assert!(s.backend.is_available(), "{:?}", s.backend.missing());
    s.backend.switch_to(Mode::Console).unwrap();
    assert_eq!(s.log.calls.lock().unwrap().len(), 2);
}
