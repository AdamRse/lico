//! Tests of the cues: which button presses are heard, and how.

use input::NavAction::*;
use lico_core::model::{Game, GameId, PlayStats, SourceId};

use super::*;
use crate::library::{Entry, Library};

fn state() -> State {
    let entry = |n: u32| Entry {
        game: Game::new(SourceId::STEAM, n.to_string(), format!("Game {n}")),
        stats: PlayStats::default(),
    };
    State::new(Library::new((0..3).map(entry).collect()))
}

/// The cue of one button press.
fn press(state: &mut State, action: input::NavAction) -> Option<Cue> {
    let before = Focus::of(state);
    state.handle(action);
    before.cue_to(&Focus::of(state))
}

#[test]
fn moving_between_games_tics_until_the_edge() {
    let mut s = state();
    assert_eq!(press(&mut s, Right), Some(Cue::Moved));
    assert_eq!(press(&mut s, Right), Some(Cue::Moved));
    assert_eq!(press(&mut s, Right), None, "nothing moved");
    assert_eq!(press(&mut s, Next), Some(Cue::Moved), "next filter");
}

#[test]
fn choosing_a_game_has_its_own_sound() {
    let mut s = state();
    assert_eq!(press(&mut s, Confirm), Some(Cue::GameSelected));
    assert_eq!(press(&mut s, Back), None);
}

#[test]
fn menus_panels_and_dialogs_tic_too() {
    let mut s = state();
    assert_eq!(press(&mut s, Filter), None, "opening is not a move");
    assert_eq!(press(&mut s, Down), Some(Cue::Moved));
    press(&mut s, Back);
    press(&mut s, Menu);
    for _ in 0..3 {
        assert_eq!(press(&mut s, Down), Some(Cue::Moved));
    }
    press(&mut s, Confirm);
    assert!(s.dialog.is_some());
    assert_eq!(press(&mut s, Right), Some(Cue::Moved));
    assert_eq!(press(&mut s, Right), None);
}

#[test]
fn skipping_the_intro_only_skips_it() {
    let mut s = state();
    s.intro = true;
    let before = Scene::of(&s);
    assert_eq!(press(&mut s, Confirm), None, "no game opened");
    assert_eq!(s.screen(), Screen::Library);
    let cues: Vec<Cue> = before.cues_to(Scene::of(&s)).collect();
    assert_eq!(cues, [Cue::IntroSkipped]);
}

#[test]
fn loading_screen_starts_and_ends_its_sounds() {
    let mut s = state();
    let idle = Scene::of(&s);
    s.set_launching(GameId::new(&SourceId::STEAM, "1"));
    let loading = Scene::of(&s);
    s.set_running(None);
    let cues = |a: Scene, b| a.cues_to(b).collect::<Vec<_>>();
    assert_eq!(cues(idle, loading), [Cue::LoadingStarted]);
    assert_eq!(cues(loading, loading), []);
    assert_eq!(cues(loading, Scene::of(&s)), [Cue::LoadingEnded]);
}
