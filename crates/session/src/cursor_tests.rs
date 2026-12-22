//! Tests of `HideCursor` with a fake KWin: effect loaded by lico, by the user, or not available.

use super::*;
use lico_core::model::SourceId;
use std::sync::{Arc, Mutex};

/// Fake KWin: records the calls (method or program, then its last argument).
#[derive(Clone, Default)]
struct Kwin {
    calls: Arc<Mutex<Vec<String>>>,
    load_answer: Option<&'static str>,
    user_delay: &'static str,
}

impl Kwin {
    fn log(&self, program: &str, args: &[&str]) -> String {
        let name = match program {
            "gdbus" => args[7].rsplit('.').next().unwrap(),
            other => other,
        };
        let call = format!("{name} {}", args[args.len() - 1]);
        self.calls.lock().unwrap().push(call);
        name.to_owned()
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }
}

impl Runner for Kwin {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        self.log(program, args);
        Ok(())
    }

    fn output(&self, program: &str, args: &[&str]) -> Option<String> {
        match self.log(program, args).as_str() {
            "loadEffect" => self.load_answer.map(Into::into),
            "kreadconfig6" => Some(format!("{}\n", self.user_delay)),
            _ => Some("()\n".into()),
        }
    }
}

fn game() -> Game {
    Game::new(SourceId::NATIVE, "g", "G")
}

fn hide(kwin: &Kwin, dir: &std::path::Path) -> HideCursor {
    HideCursor::new(Box::new(kwin.clone()), dir.into(), 4242, 3)
}

#[test]
fn effect_lives_as_long_as_the_game() {
    let dir = tempfile::tempdir().unwrap();
    let kwin = Kwin {
        load_answer: Some("(true,)\n"),
        ..Kwin::default()
    };
    let cursor = hide(&kwin, dir.path());
    cursor.start(&game());
    assert_eq!(
        kwin.take(),
        [
            "loadEffect hidecursor",
            "kreadconfig6 InactivityDuration",
            "kwriteconfig6 3",
            "reconfigureEffect hidecursor",
            // Deleted at once: nothing stays in the user's settings.
            "kwriteconfig6 ",
            "unloadScript lico-cursor",
            "loadScript lico-cursor",
            "start org.kde.kwin.Scripting.start",
        ]
    );
    cursor.stop();
    let undone = ["unloadScript lico-cursor", "unloadEffect hidecursor"];
    assert_eq!(kwin.take(), undone);
    cursor.stop();
    assert!(kwin.take().is_empty());
}

#[test]
fn delay_chosen_by_the_user_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let kwin = Kwin {
        load_answer: Some("(true,)\n"),
        user_delay: "8",
        ..Kwin::default()
    };
    hide(&kwin, dir.path()).start(&game());
    assert!(!kwin.take().iter().any(|c| c.starts_with("kwriteconfig6")));
}

#[test]
fn effect_of_the_user_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    for load_answer in [Some("(false,)\n"), None] {
        let kwin = Kwin {
            load_answer,
            ..Kwin::default()
        };
        let cursor = hide(&kwin, dir.path());
        cursor.start(&game());
        cursor.stop();
        assert_eq!(kwin.take(), ["loadEffect hidecursor"]);
    }
}
