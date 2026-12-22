//! Tests of the console navigation state machine (hidden games: `hidden_tests`).

use std::time::{Duration, SystemTime};

use input::NavAction::{self, *};
use lico_core::model::{Game, GameId, PlayStats, SaveVersion, SortOrder, SourceId, Tag};
use lico_core::services::PowerAction;

use super::*;
use crate::library::{Entry, Library};

fn entry(source: SourceId, n: usize, played: bool) -> Entry {
    Entry {
        game: Game::new(source, n.to_string(), format!("Game {n:02}")),
        stats: PlayStats {
            sessions: u32::from(played),
            total: Duration::ZERO,
            last_played: played.then(|| SystemTime::UNIX_EPOCH + Duration::from_secs(n as u64)),
        },
    }
}

/// 14 games (steam 0-9, native 10-13), games 1 and 2 played (2 most recent).
fn state() -> State {
    let entries = (0..14)
        .map(|n| {
            let source = if n < 10 {
                SourceId::STEAM
            } else {
                SourceId::NATIVE
            };
            entry(source, n, n == 1 || n == 2)
        })
        .collect();
    State::new(Library::new(entries))
}

fn press(state: &mut State, actions: &[NavAction]) -> Vec<Effect> {
    actions.iter().flat_map(|a| state.handle(*a)).collect()
}

#[test]
fn starts_on_most_recent_game() {
    let s = state();
    assert_eq!(s.screen(), Screen::Library);
    assert_eq!((s.zone, s.index), (Zone::Recents, 0));
    assert_eq!(s.focused_entry(), Some(2));
}

#[test]
fn starts_on_grid_without_recents() {
    let s = State::new(Library::new(vec![entry(SourceId::STEAM, 0, false)]));
    assert_eq!((s.zone, s.index), (Zone::Grid, 0));
    let empty = State::new(Library::new(Vec::new()));
    assert_eq!(empty.zone, Zone::Filters);
}

#[test]
fn grid_moves_by_rows_and_stops_at_edges() {
    let mut s = state();
    press(&mut s, &[Down]);
    assert_eq!((s.zone, s.index), (Zone::Grid, 0));
    press(&mut s, &[Left, Right, Right]);
    assert_eq!(s.index, 2);
    press(&mut s, &[Down, Down]);
    assert_eq!(s.index, 13, "partial last row: goes to the last game");
    press(&mut s, &[Down, Right]);
    assert_eq!(s.index, 13);
    press(&mut s, &[Up]);
    assert_eq!(s.index, 7);
    press(&mut s, &[Right, Right, Right, Right, Right]);
    assert_eq!(s.index, 11, "right stops at the end of the row");
}

#[test]
fn up_from_grid_goes_through_recents_to_filters() {
    let mut s = state();
    press(&mut s, &[Down, Right, Right, Right, Up]);
    assert_eq!(
        (s.zone, s.index),
        (Zone::Recents, 1),
        "column clamped to the recent row"
    );
    press(&mut s, &[Up]);
    assert_eq!((s.zone, s.index), (Zone::Filters, 0));
    press(&mut s, &[Right, Right, Confirm]);
    assert_eq!(s.library.active_filter, 2);
    assert_eq!(s.library.visible.len(), 4);
}

#[test]
fn shoulder_buttons_cycle_filters() {
    let mut s = state();
    press(&mut s, &[Down, Right, Next]);
    assert_eq!(s.library.active_filter, 1);
    assert_eq!((s.zone, s.index), (Zone::Grid, 0));
    press(&mut s, &[Next, Next]);
    assert_eq!(s.library.active_filter, 0, "wraps around");
    press(&mut s, &[Previous]);
    assert_eq!(s.library.active_filter, 2);
}

#[test]
fn filter_panel_sorts_and_ticks_tags() {
    let mut s = state();
    press(&mut s, &[Down, Right, Filter]);
    let panel = s.panel.unwrap();
    assert_eq!((panel.kind, panel.index), (PanelKind::Filters, 0));
    let items = s.panel_items();
    assert_eq!(items[0], PanelItem::Sort(SortOrder::Name));
    assert_eq!(items[4], PanelItem::ShowHidden);
    assert_eq!(items[5], PanelItem::Tag(Tag::NeverPlayed));
    assert!(s.panel_checked(&items[0]));
    // Sort by last played: the grid starts with the most recent game.
    assert_eq!(
        press(&mut s, &[Down, Confirm]),
        vec![Effect::SaveSort(SortOrder::LastPlayed)]
    );
    assert_eq!(s.library.visible[..2], [2, 1]);
    // Untick-able tag "never played": 12 games left, focus clamped.
    press(&mut s, &[Down, Down, Down, Down, Confirm]);
    assert_eq!(s.library.visible.len(), 12);
    assert!(s.panel_checked(&PanelItem::Tag(Tag::NeverPlayed)));
    press(&mut s, &[Options]);
    assert_eq!(s.library.visible.len(), 14, "X clears ticked tags");
    press(&mut s, &[Down, Down, Down, Down, Down, Down, Down, Down]);
    assert_eq!(s.panel.unwrap().index, 6, "stops on the last line");
    press(&mut s, &[Left, Back]);
    assert!(s.panel.is_none());
    assert_eq!(s.screen(), Screen::Library, "Back only closed the panel");
    s.click_panel(None);
    press(&mut s, &[Filter]);
    s.click_panel(Some(3));
    assert_eq!(s.library.sort, SortOrder::Added);
    s.click_panel(None);
    assert!(s.panel.is_none());
}

#[test]
fn game_options_panel_sets_labels() {
    let mut entries: Vec<Entry> = (0..3).map(|n| entry(SourceId::STEAM, n, false)).collect();
    entries[0].game.labels.add_manual("Coop");
    entries[1].game.labels.set_auto(["Europe"]);
    let mut s = State::new(Library::new(entries));
    press(&mut s, &[Confirm, Filter]);
    assert_eq!(s.panel.unwrap().kind, PanelKind::GameOptions);
    let items = s.panel_items();
    assert_eq!(
        items[3..],
        [
            PanelItem::Tag(Tag::label("coop")),
            PanelItem::Tag(Tag::label("europe"))
        ]
    );
    assert!(s.panel_checked(&items[3]));
    press(&mut s, &[Down, Down, Down]);
    let id = s.page_game().cloned().unwrap();
    assert_eq!(
        press(&mut s, &[Confirm]),
        vec![Effect::SetLabel {
            game: id.clone(),
            name: "Coop".into(),
            on: false
        }]
    );
    assert_eq!(
        press(&mut s, &[Down, Confirm]),
        vec![Effect::SetLabel {
            game: id,
            name: "Europe".into(),
            on: true
        }]
    );
    press(&mut s, &[Back]);
    assert_eq!(s.screen(), Screen::Game);
    press(&mut s, &[Back]);
    assert_eq!(s.screen(), Screen::Library);
}

#[test]
fn confirm_opens_game_page_and_launches() {
    let mut s = state();
    press(&mut s, &[Confirm]);
    assert_eq!(s.screen(), Screen::Game);
    assert_eq!(s.page, Some(2));
    let effects = press(&mut s, &[Confirm]);
    assert_eq!(
        effects,
        vec![Effect::Launch(s.library.entries[2].game.id.clone())]
    );
    press(&mut s, &[Back]);
    assert_eq!(s.screen(), Screen::Library);
    assert_eq!(s.page, None);
}

#[test]
fn running_game_page_asks_before_quitting() {
    let mut s = state();
    press(&mut s, &[Confirm]);
    s.set_running(s.page_game().cloned());
    assert!(s.navigation_paused());
    press(&mut s, &[Confirm]);
    assert_eq!(s.dialog.map(|d| d.kind), Some(super::Confirm::QuitGame));
    assert!(!s.navigation_paused());
    assert_eq!(press(&mut s, &[Confirm]), vec![], "cancel is focused first");
    assert!(s.dialog.is_none());
    press(&mut s, &[Confirm, Right]);
    assert_eq!(press(&mut s, &[Confirm]), vec![Effect::QuitGame]);
}

#[test]
fn other_running_game_blocks_launch() {
    let mut s = state();
    s.set_running(Some(s.library.entries[0].game.id.clone()));
    press(&mut s, &[Confirm]);
    assert_eq!(press(&mut s, &[Confirm]), vec![Effect::AnotherGameRunning]);
}

#[test]
fn guide_menu_items_depend_on_running_game() {
    let mut s = state();
    press(&mut s, &[Guide]);
    let menu = s.menu.clone().unwrap();
    assert!(!menu.items.contains(&MenuItem::QuitGame));
    press(&mut s, &[Guide]);
    assert!(s.menu.is_none());
    s.set_running(Some(s.library.entries[0].game.id.clone()));
    press(&mut s, &[Menu]);
    assert_eq!(s.menu.as_ref().unwrap().items[2], MenuItem::QuitGame);
    s.set_running(None);
    assert!(!s.menu.as_ref().unwrap().items.contains(&MenuItem::QuitGame));
}

#[test]
fn menu_navigation_settings_and_library() {
    let mut s = state();
    press(&mut s, &[Confirm, Guide, Down, Confirm]);
    assert_eq!(s.screen(), Screen::Settings);
    assert!(s.menu.is_none());
    press(&mut s, &[Back]);
    assert_eq!(s.screen(), Screen::Game);
    press(&mut s, &[Guide, Up, Up, Confirm]);
    assert_eq!(s.screen(), Screen::Library);
}

#[test]
fn power_actions_need_confirmation() {
    let mut s = state();
    press(&mut s, &[Guide, Down, Down, Down, Down, Down, Down]);
    let menu = s.menu.clone().unwrap();
    assert_eq!(menu.items[menu.index], MenuItem::PowerOff);
    press(&mut s, &[Confirm]);
    assert!(s.dialog.is_some());
    press(&mut s, &[Back]);
    assert!(s.dialog.is_none());
    assert!(s.menu.is_some(), "cancel returns to the menu");
    let effects = press(&mut s, &[Confirm, Right, Confirm]);
    assert_eq!(effects, vec![Effect::Power(PowerAction::PowerOff)]);
    assert!(s.menu.is_none());
}

#[test]
fn exits_from_menu_and_emergency() {
    let mut s = state();
    assert_eq!(
        press(&mut s, &[Guide, Down, Down, Confirm]),
        vec![Effect::Exit]
    );
    let mut s = state();
    press(&mut s, &[Guide, Down, Confirm, Guide]);
    assert_eq!(press(&mut s, &[EmergencyExit]), vec![Effect::Exit]);
}

#[test]
fn game_end_closes_quit_dialog() {
    let mut s = state();
    s.set_running(Some(s.library.entries[0].game.id.clone()));
    press(&mut s, &[Guide, Down, Down, Confirm]);
    assert!(s.dialog.is_some());
    s.set_running(None);
    assert!(s.dialog.is_none());
}

#[test]
fn reload_keeps_page_and_clamps_focus() {
    let mut s = state();
    press(&mut s, &[Down, Down, Down]);
    assert_eq!(s.index, 12);
    let fewer = (0..4).map(|n| entry(SourceId::STEAM, n, false)).collect();
    s.reload(Library::new(fewer));
    assert_eq!((s.zone, s.index), (Zone::Grid, 3));

    let mut s = state();
    press(&mut s, &[Confirm]);
    let id = s.page_game().cloned();
    let entries = (0..14).map(|n| entry(SourceId::STEAM, n, true)).collect();
    s.reload(Library::new(entries));
    assert_eq!(s.page_game().cloned(), id);
    s.reload(Library::new(Vec::new()));
    assert_eq!(
        s.screen(),
        Screen::Library,
        "page closed when its game disappears"
    );
}

#[test]
fn click_focuses_then_confirms() {
    let mut s = state();
    s.click(Zone::Grid, 5);
    assert_eq!(s.screen(), Screen::Game);
    assert_eq!(s.page, Some(5));
}

#[test]
fn settings_toggle_the_switch_method() {
    let mut state = State::new(Library::default());
    state.handle(NavAction::Guide);
    let settings = state
        .menu
        .as_ref()
        .unwrap()
        .items
        .iter()
        .position(|i| *i == MenuItem::Settings)
        .unwrap();
    for _ in 0..settings {
        state.handle(NavAction::Down);
    }
    state.handle(NavAction::Confirm);
    assert_eq!(state.screen(), Screen::Settings);
    assert_eq!(
        state.handle(NavAction::Right),
        vec![Effect::SetSwitchMode(false)]
    );
    assert!(!state.dedicated_session);
    assert_eq!(state.click_setting(), vec![Effect::SetSwitchMode(true)]);
    assert!(state.handle(NavAction::Up).is_empty());
    state.handle(NavAction::Back);
    assert_eq!(state.screen(), Screen::Library);
    assert!(state.click_setting().is_empty());
}

fn version(id: i64, game: &GameId) -> SaveVersion {
    SaveVersion {
        id,
        game: game.clone(),
        created_at: SystemTime::UNIX_EPOCH,
        reason: lico_core::model::VersionReason::AfterGame,
        file: format!("{id}.tar.gz"),
        size: 10,
        fingerprint: String::new(),
        locations: Vec::new(),
    }
}

#[test]
fn versions_panel_restores_after_confirmation() {
    let mut s = state();
    press(&mut s, &[NavAction::Confirm]);
    let id = s.page_game().cloned().unwrap();
    assert_eq!(
        press(&mut s, &[Options]),
        vec![Effect::OpenVersions(id.clone())]
    );
    s.show_versions(vec![version(7, &id), version(3, &id)]);
    assert_eq!(s.panel.unwrap().kind, PanelKind::SaveVersions);
    assert_eq!(
        s.panel_items(),
        [PanelItem::Version(0), PanelItem::Version(1)]
    );
    // Cancel is focused first: confirming it restores nothing.
    assert!(press(&mut s, &[Down, NavAction::Confirm, NavAction::Confirm]).is_empty());
    assert!(s.dialog.is_none());
    press(&mut s, &[NavAction::Confirm]);
    assert_eq!(s.dialog.unwrap().kind, super::Confirm::Restore(1));
    assert_eq!(
        press(&mut s, &[Right, NavAction::Confirm]),
        vec![Effect::Restore {
            game: id,
            version: 3
        }]
    );
    assert!(s.panel.is_none() && s.dialog.is_none());
    assert_eq!(s.screen(), Screen::Game);
}

#[test]
fn versions_panel_opens_only_on_game_page() {
    let mut s = state();
    s.show_versions(Vec::new());
    assert!(s.panel.is_none());
    press(&mut s, &[NavAction::Confirm]);
    s.show_versions(Vec::new());
    assert!(s.panel_items().is_empty());
    press(&mut s, &[Back]);
    assert!(s.panel.is_none());
}
