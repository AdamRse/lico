//! Tests of a game's start in the console state machine: loading steps, cancellation, and the
//! moment "quit game" is offered.

use input::NavAction::*;
use lico_core::model::{Game, GameId, PlayStats, SourceId};

use super::*;
use crate::library::{Entry, Library};

/// Game page of the only game, "Play" pressed.
fn launching() -> (State, GameId) {
    let game = Game::new(SourceId::STEAM, "1", "Game");
    let id = game.id.clone();
    let stats = PlayStats::default();
    let mut s = State::new(Library::new(vec![Entry { game, stats }]));
    s.handle(Confirm);
    assert_eq!(s.handle(Confirm), vec![Effect::Launch(id.clone())]);
    s.set_launching(id.clone());
    (s, id)
}

fn confirm_cancel(s: &mut State) -> Vec<Effect> {
    s.handle(Back);
    let kind = s.dialog.map(|d| d.kind);
    assert_eq!(kind, Some(super::Confirm::CancelLaunch));
    s.handle(Right);
    s.handle(Confirm)
}

#[test]
fn quit_is_offered_only_once_the_game_is_there() {
    let (mut s, id) = launching();
    s.handle(Guide);
    let items = |s: &State| s.menu.clone().unwrap().items;
    assert!(!items(&s).contains(&MenuItem::QuitGame));
    assert_eq!(items(&s)[0], MenuItem::CancelLaunch);
    s.launch_step(&id, LaunchStep::Starting);
    assert!(!items(&s).contains(&MenuItem::QuitGame));
    s.set_running(Some(id));
    assert!(items(&s).contains(&MenuItem::QuitGame));
    assert!(!items(&s).contains(&MenuItem::CancelLaunch));
}

#[test]
fn only_back_acts_on_the_loading_screen() {
    let (mut s, _) = launching();
    for action in [Confirm, Options, Filter, Up] {
        assert_eq!(s.handle(action), vec![]);
        assert!(s.dialog.is_none() && s.panel.is_none());
    }
    s.handle(Back);
    assert_eq!(s.screen(), Screen::Game);
    assert_eq!(s.handle(Confirm), vec![], "going on is focused first");
    assert_eq!(s.launch, Some(LaunchStep::Preparing));
}

#[test]
fn cancel_stops_the_game_once_it_can() {
    // Something runs already: at once.
    let (mut s, id) = launching();
    s.launch_step(&id, LaunchStep::Waiting);
    assert_eq!(confirm_cancel(&mut s), vec![Effect::QuitGame]);
    assert_eq!(s.launch_step(&id, LaunchStep::Starting), vec![]);
    assert_eq!(s.launch, Some(LaunchStep::Cancelling));
    // Saves still being copied: right after.
    let (mut s, id) = launching();
    assert_eq!(confirm_cancel(&mut s), vec![]);
    assert_eq!(s.launch_step(&id, LaunchStep::CopyingPrefix), vec![]);
    assert_eq!(s.launch, Some(LaunchStep::Cancelling));
    assert_eq!(
        s.launch_step(&id, LaunchStep::Waiting),
        vec![Effect::QuitGame]
    );
    s.set_running(None);
    assert_eq!((s.launch, &s.running), (None, &None));
}

#[test]
fn gamepad_is_left_to_the_game_as_soon_as_it_has_the_focus() {
    let (mut s, id) = launching();
    s.launch_step(&id, LaunchStep::Starting);
    assert!(!s.navigation_paused());
    s.handle(Back);
    s.set_window_active(false);
    assert!(s.dialog.is_none());
    assert!(s.navigation_paused());
}
