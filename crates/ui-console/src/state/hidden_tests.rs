//! Tests of the games hidden from console mode: what is listed, the "show hidden games" line and
//! the "play with" choice of the game page.

use std::time::{Duration, SystemTime};

use input::NavAction::*;
use lico_core::model::gamepad::{set_detected_support, set_play_with};
use lico_core::model::{Game, GamepadSupport, PlayStats, PlayWith, SourceId};

use super::*;
use crate::library::{Entry, Filter, Library, Views};

/// Steam 0 (full) and 1 (keyboard only, played), GOG 2 (not recommended), Epic 3 (unknown).
fn entries() -> Vec<Entry> {
    let supports = [
        (SourceId::STEAM, Some(GamepadSupport::Full)),
        (SourceId::STEAM, Some(GamepadSupport::KeyboardOnly)),
        (SourceId::GOG, Some(GamepadSupport::Discouraged)),
        (SourceId::EPIC, None),
    ];
    supports
        .into_iter()
        .enumerate()
        .map(|(n, (source, support))| {
            let mut game = Game::new(source, n.to_string(), format!("Game {n}"));
            set_detected_support(&mut game, support, SystemTime::UNIX_EPOCH);
            let mut stats = PlayStats::default();
            if n == 1 {
                stats.last_played = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(5));
            }
            Entry { game, stats }
        })
        .collect()
}

#[test]
fn keyboard_games_are_left_out_of_grid_recents_and_chips() {
    let lib = Library::new(entries());
    assert_eq!(lib.visible, [0, 3]);
    assert!(lib.recents.is_empty());
    assert!(!lib.filters.contains(&Filter::Source(SourceId::GOG)));
    assert_eq!(lib.hidden_count(), 2);
}

#[test]
fn panel_line_shows_hidden_games_and_survives_a_reload() {
    let mut s = State::new(Library::new(entries()));
    s.library.set_filter(1);
    assert_eq!(s.library.visible, [0], "Steam chip");
    s.handle(Filter);
    assert!(!s.panel_checked(&PanelItem::ShowHidden));
    s.click_panel(Some(4));
    assert!(s.panel_checked(&PanelItem::ShowHidden));
    assert_eq!(s.library.visible, [0, 1], "still on the Steam chip");
    assert_eq!(s.library.recents, [1]);
    let mut library = s.library.clone();
    library.reload(entries(), Views::default());
    s.reload(library);
    assert_eq!(s.library.visible, [0, 1]);
    // Hidden again while the GOG chip, which only has hidden games, is active.
    let gog = Filter::Source(SourceId::GOG);
    let chip = s.library.filters.iter().position(|f| *f == gog).unwrap();
    s.library.set_filter(chip);
    s.click_panel(Some(4));
    assert_eq!((s.library.active_filter, s.library.visible.len()), (0, 2));
}

#[test]
fn choosing_the_keyboard_hides_the_game_but_keeps_its_page() {
    let mut s = State::new(Library::new(entries()));
    s.handle(Confirm);
    s.handle(Filter);
    assert!(s.panel_checked(&PanelItem::PlayWith(None)));
    let game = s.page_game().cloned().unwrap();
    let effects = s.click_panel(Some(2));
    let choice = Some(PlayWith::Keyboard);
    assert_eq!(effects, [Effect::SetPlayWith { game, choice }]);
    let mut changed = entries();
    set_play_with(&mut changed[0].game, choice);
    s.reload(Library::new(changed));
    assert_eq!(s.screen(), Screen::Game);
    assert!(s.panel_checked(&PanelItem::PlayWith(choice)));
    s.handle(Back);
    s.handle(Back);
    assert_eq!(s.screen(), Screen::Library);
    assert_eq!(s.library.visible, [3]);
    assert_eq!(s.focused_entry(), Some(3));
}
