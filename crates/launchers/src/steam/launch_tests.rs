//! Tests of `SteamLauncher` with a fake process table and the recording process runner.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lico_core::model::{Game, SourceId};
use lico_core::services::Launcher;
use lico_core::testing::RecordingRunner;

use super::*;

/// The game's reaper appears after `appears_after` looks; it ends when `end` is sent or
/// when it receives a signal.
struct FakeTable {
    appears_after: Option<usize>,
    looks: AtomicUsize,
    end_tx: Mutex<Sender<()>>,
    end_rx: Mutex<Receiver<()>>,
    signals: Mutex<Vec<(u32, bool)>>,
}

impl FakeTable {
    fn new(appears_after: Option<usize>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel();
        Arc::new(Self {
            appears_after,
            looks: AtomicUsize::new(0),
            end_tx: Mutex::new(tx),
            end_rx: Mutex::new(rx),
            signals: Mutex::new(Vec::new()),
        })
    }

    fn end(&self) {
        self.end_tx.lock().unwrap().send(()).unwrap();
    }
}

impl ProcessTable for FakeTable {
    fn find_app(&self, appid: &str) -> Option<u32> {
        assert_eq!(appid, "620");
        let looks = self.looks.fetch_add(1, Ordering::SeqCst) + 1;
        self.appears_after.filter(|n| looks > *n).map(|_| 4242)
    }

    fn wait_exit(&self, pid: u32) -> CoreResult<()> {
        assert_eq!(pid, 4242);
        self.end_rx.lock().unwrap().recv().unwrap();
        Ok(())
    }

    fn signal_tree(&self, pid: u32, kill: bool) -> CoreResult<()> {
        self.signals.lock().unwrap().push((pid, kill));
        self.end();
        Ok(())
    }
}

fn launcher(table: &Arc<FakeTable>, runner: &Arc<RecordingRunner>) -> SteamLauncher {
    SteamLauncher {
        runner: runner.clone(),
        procs: table.clone(),
        command: vec!["steam".into()],
        start_timeout: Duration::from_millis(300),
        poll_interval: Duration::from_millis(5),
    }
}

fn portal() -> Game {
    Game::new(SourceId::STEAM, "620", "Portal 2")
}

#[test]
fn asks_steam_silently_and_follows_the_reaper() {
    let table = FakeTable::new(Some(3));
    let runner = Arc::new(RecordingRunner::exiting(0));
    let mut game = launcher(&table, &runner).launch(&portal()).unwrap();
    let spec = &runner.spawned()[0];
    assert_eq!(spec.program, "steam");
    assert_eq!(spec.args, vec!["-silent", "steam://rungameid/620"]);
    assert_eq!(game.pid(), None);

    let t = Arc::clone(&table);
    let ender = std::thread::spawn(move || {
        while t.looks.load(Ordering::SeqCst) < 4 {
            std::thread::sleep(Duration::from_millis(2));
        }
        t.end();
    });
    game.wait_started().unwrap();
    assert_eq!(game.pid(), Some(4242));
    assert_eq!(game.wait().unwrap().code, None);
    ender.join().unwrap();
    assert_eq!(game.pid(), Some(4242));
    assert_eq!(table.looks.load(Ordering::SeqCst), 4);
}

#[test]
fn quit_signals_the_game_tree() {
    let table = FakeTable::new(Some(0));
    let runner = Arc::new(RecordingRunner::exiting(0));
    let mut game = launcher(&table, &runner).launch(&portal()).unwrap();
    let control = game.control();
    let t = Arc::clone(&table);
    let quitter = std::thread::spawn(move || {
        while t.looks.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(2));
        }
        control.terminate().unwrap();
    });
    game.wait().unwrap();
    quitter.join().unwrap();
    assert_eq!(*table.signals.lock().unwrap(), vec![(4242, false)]);
}

#[test]
fn quit_while_starting_stops_waiting() {
    let table = FakeTable::new(None);
    let runner = Arc::new(RecordingRunner::exiting(0));
    let mut steam = launcher(&table, &runner);
    steam.start_timeout = Duration::from_secs(30);
    let mut game = steam.launch(&portal()).unwrap();
    game.control().terminate().unwrap();
    assert!(game.wait().is_ok());
    assert!(table.signals.lock().unwrap().is_empty());
}

#[test]
fn fails_when_the_game_never_appears() {
    let table = FakeTable::new(None);
    let runner = Arc::new(RecordingRunner::exiting(0));
    let mut game = launcher(&table, &runner).launch(&portal()).unwrap();
    let err = game.wait().unwrap_err();
    assert!(err.to_string().contains("did not start"), "{err}");
}

#[test]
fn launch_spec_checks_the_game() {
    let flatpak: Vec<String> = ["flatpak", "run", "com.valvesoftware.Steam"]
        .map(String::from)
        .to_vec();
    let spec = launch_spec(&portal(), &flatpak).unwrap();
    assert_eq!(spec.program, "flatpak");
    assert_eq!(
        spec.args,
        vec![
            "run",
            "com.valvesoftware.Steam",
            "-silent",
            "steam://rungameid/620"
        ]
    );
    assert!(launch_spec(&portal(), &[]).is_err());
    let bad = Game::new(SourceId::STEAM, "620; rm", "x");
    assert!(launch_spec(&bad, &flatpak).is_err());
    let native = Game::new(SourceId::NATIVE, "620", "x");
    assert!(launch_spec(&native, &flatpak).is_err());
}

#[test]
fn already_running_game_is_followed_without_asking_steam() {
    let table = FakeTable::new(Some(0));
    let runner = Arc::new(RecordingRunner::exiting(0));
    let game = launcher(&table, &runner).launch(&portal()).unwrap();
    assert!(runner.spawned().is_empty());
    assert_eq!(game.pid(), Some(4242));
}
