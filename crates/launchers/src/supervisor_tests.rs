//! Tests of `GameSupervisor` with the mock process runner.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use lico_core::model::{CommandTemplate, Game, GameId, SourceId};
use lico_core::services::{GameControl, GameEvent, Launcher, PlayHistory, Registry};
use lico_core::testing::{FakeLauncher, FixedClock, MemoryRepos, RecordingRunner};

use super::GameSupervisor;

const WAIT: Duration = Duration::from_secs(5);

struct Setup {
    supervisor: GameSupervisor,
    runner: Arc<RecordingRunner>,
    repos: Arc<MemoryRepos>,
    clock: Arc<FixedClock>,
    events: Receiver<GameEvent>,
}

fn setup(runner: RecordingRunner, grace: Duration) -> Setup {
    let runner = Arc::new(runner);
    let mut launchers: Registry<dyn Launcher> = Registry::new();
    launchers
        .register(Arc::new(FakeLauncher {
            source: SourceId::NATIVE,
            template: CommandTemplate {
                program: "{command}".into(),
                ..CommandTemplate::default()
            },
            runner: runner.clone(),
        }))
        .unwrap();
    let repos = Arc::new(MemoryRepos::default());
    let clock = Arc::new(FixedClock::at(1000));
    let (tx, events) = mpsc::channel();
    let supervisor = GameSupervisor::new(launchers, repos.clone(), clock.clone(), tx, grace);
    Setup {
        supervisor,
        runner,
        repos,
        clock,
        events,
    }
}

fn game() -> Game {
    let mut g = Game::new(SourceId::NATIVE, "g", "G");
    g.attributes.insert("command".into(), "/bin/game".into());
    g
}

fn next(events: &Receiver<GameEvent>) -> GameEvent {
    events.recv_timeout(WAIT).expect("event")
}

#[test]
fn records_session_and_reports_end() {
    let s = setup(RecordingRunner::blocking(), WAIT);
    s.supervisor.launch(&game()).unwrap();
    assert_eq!(next(&s.events), GameEvent::Launching(game().id));
    assert_eq!(next(&s.events), GameEvent::Started(game().id));
    assert_eq!(s.supervisor.running(), Some(game().id));
    assert_eq!(s.runner.spawned()[0].program, "/bin/game");
    assert!(s.repos.sessions(&game().id).unwrap()[0].is_running());

    s.clock.advance(Duration::from_secs(90));
    s.runner.control(0).unwrap().finish(0);
    assert_eq!(
        next(&s.events),
        GameEvent::Ended {
            game: game().id,
            played: Duration::from_secs(90),
            code: Some(0),
        }
    );
    assert_eq!(s.supervisor.running(), None);
    let stats = s.repos.play_stats(&game().id).unwrap();
    assert_eq!((stats.sessions, stats.total), (1, Duration::from_secs(90)));
}

#[test]
fn one_game_at_a_time() {
    let s = setup(RecordingRunner::blocking(), WAIT);
    s.supervisor.launch(&game()).unwrap();
    let mut other = game();
    other.id = GameId::new(&SourceId::NATIVE, "other");
    assert!(s.supervisor.launch(&other).is_err());
    assert_eq!(s.runner.spawned().len(), 1);
}

#[test]
fn unknown_source_and_spawn_failure_are_errors() {
    let s = setup(RecordingRunner::blocking(), WAIT);
    let steam = Game::new(SourceId::STEAM, "620", "P2");
    assert!(s.supervisor.launch(&steam).is_err());
    let mut runner = RecordingRunner::blocking();
    runner.fail = true;
    let failing = setup(runner, WAIT);
    assert!(failing.supervisor.launch(&game()).is_err());
    assert_eq!(failing.supervisor.running(), None);
    assert!(failing.repos.sessions(&game().id).unwrap().is_empty());
}

#[test]
fn quit_terminates_without_kill_when_game_closes() {
    let s = setup(RecordingRunner::blocking(), Duration::from_millis(200));
    s.supervisor.launch(&game()).unwrap();
    next(&s.events);
    next(&s.events);
    s.supervisor.quit().unwrap();
    assert!(matches!(
        next(&s.events),
        GameEvent::Ended { code: None, .. }
    ));
    std::thread::sleep(Duration::from_millis(400));
    let control = s.runner.control(0).unwrap();
    assert!(control.terminated());
    assert!(!control.killed(), "closed in time: no kill");
}

#[test]
fn stuck_game_is_killed_after_grace() {
    let mut runner = RecordingRunner::blocking();
    runner.ignore_terminate = true;
    let s = setup(runner, Duration::from_millis(100));
    s.supervisor.launch(&game()).unwrap();
    next(&s.events);
    next(&s.events);
    s.supervisor.quit().unwrap();
    s.supervisor.quit().unwrap();
    assert!(matches!(
        next(&s.events),
        GameEvent::Ended { code: None, .. }
    ));
    assert!(s.runner.control(0).unwrap().killed());
    assert_eq!(s.supervisor.running(), None);
    s.supervisor.quit().unwrap();
}

/// Records hook calls on a channel.
struct Hooks(std::sync::Mutex<mpsc::Sender<String>>);

impl lico_core::services::GameHooks for Hooks {
    fn before_launch(&self, game: &Game) {
        let _ = self.0.lock().unwrap().send(format!("before {}", game.id));
    }

    fn after_end(&self, game: &Game) {
        let _ = self.0.lock().unwrap().send(format!("after {}", game.id));
    }
}

#[test]
fn hooks_run_before_launch_and_after_end() {
    let s = setup(RecordingRunner::blocking(), WAIT);
    let (tx, calls) = mpsc::channel();
    s.supervisor
        .set_hooks(Arc::new(Hooks(std::sync::Mutex::new(tx))));
    s.supervisor.launch(&game()).unwrap();
    assert_eq!(calls.recv_timeout(WAIT).unwrap(), "before native:g");
    // Before the launch: the game was not started yet when the hook ran.
    assert_eq!(s.runner.spawned().len(), 1);
    s.runner.control(0).unwrap().finish(0);
    assert_eq!(calls.recv_timeout(WAIT).unwrap(), "after native:g");
}
