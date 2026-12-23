//! Pushes the console `State` into the Slint window: models (filters, recent row, grid) only
//! when the library changed, focus/panel/menu/dialog properties on every update.
//! Must not decide anything: all rules live in `state.rs`.

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use lico_core::services::PowerAction;
use slint::{Model, ModelRc, SharedString, VecModel};

use lico_core::model::rom::attr;
use lico_core::model::{GamepadSupport, PlayWith, SortOrder, Tag, VersionReason, gamepad};

use crate::art::{self, ArtStore};
use crate::generated::{ChipItem, ConsoleWindow, GameItem, PageInfo, PanelLine, TagItem};
use crate::library::{Entry, Filter, Library, monogram};
use crate::state::{Confirm, LaunchStep, MenuItem, PanelItem, PanelKind, Screen, State, Zone};

/// Re-renders the window from `state`; `library_changed` rebuilds the card models.
pub fn render(
    ui: &ConsoleWindow,
    state: &State,
    art: &ArtStore,
    library_changed: bool,
    now: SystemTime,
) {
    if library_changed {
        render_library(ui, &state.library, art);
    }
    render_art(ui, state, art);
    ui.set_screen(match state.screen() {
        Screen::Library => 0,
        Screen::Game => 1,
        Screen::Settings => 2,
    });
    ui.set_intro_open(state.intro);
    ui.set_dedicated_session(state.dedicated_session);
    ui.set_active_filter(index(state.library.active_filter));
    ui.set_sort_code(sort_code(state.library.sort));
    render_panel(ui, state, now);
    ui.set_zone(match state.zone {
        Zone::Filters => 0,
        Zone::Recents => 1,
        Zone::Grid => 2,
    });
    ui.set_focus_index(index(state.index));
    let running = state
        .running
        .as_ref()
        .and_then(|id| state.library.position(id))
        .map(|i| state.library.entries[i].game.title.clone())
        .unwrap_or_default();
    ui.set_running_title(running.into());
    if let Some(entry) = state.page.and_then(|i| state.library.entries.get(i)) {
        ui.set_page(page_info(entry, state, art, now));
    }
    ui.set_launch_step(match state.launch {
        None => 0,
        Some(LaunchStep::Preparing) => 1,
        Some(LaunchStep::Waiting) => 2,
        Some(LaunchStep::Starting) => 3,
        Some(LaunchStep::Cancelling) => 4,
        Some(LaunchStep::CopyingPrefix) => 5,
    });
    ui.set_menu_open(state.menu.is_some());
    if let Some(menu) = &state.menu {
        let items: Vec<i32> = menu.items.iter().map(|i| menu_code(*i)).collect();
        ui.set_menu_items(ModelRc::from(Rc::new(VecModel::from(items))));
        ui.set_menu_index(index(menu.index));
    }
    ui.set_dialog_open(state.dialog.is_some());
    if let Some(dialog) = state.dialog {
        ui.set_dialog_kind(match dialog.kind {
            Confirm::QuitGame => 0,
            Confirm::Power(PowerAction::Suspend) => 1,
            Confirm::Power(PowerAction::Reboot) => 2,
            Confirm::Power(PowerAction::PowerOff) => 3,
            Confirm::Restore(_) => 4,
            Confirm::CancelLaunch => 5,
        });
        ui.set_dialog_confirm_focused(dialog.confirm_focused);
    }
}

fn render_library(ui: &ConsoleWindow, library: &Library, art: &ArtStore) {
    let chip = |source: &str, name: &str| ChipItem {
        source: source.into(),
        name: name.into(),
    };
    let filters: Vec<ChipItem> = library
        .filters
        .iter()
        .map(|f| match f {
            Filter::All => chip("", ""),
            Filter::Smart(i) => chip("", library.smart.get(*i).map_or("?", |s| &s.name)),
            Filter::Source(s) => chip(s.as_str(), ""),
        })
        .collect();
    ui.set_filters(ModelRc::from(Rc::new(VecModel::from(filters))));
    let hidden = library.show_hidden.then(|| TagItem {
        code: 3,
        text: SharedString::new(),
    });
    let ticked: Vec<TagItem> = library
        .selected
        .iter()
        .map(|t| {
            let (code, text) = tag_code(t, library);
            TagItem {
                code,
                text: text.into(),
            }
        })
        .chain(hidden)
        .collect();
    ui.set_has_hidden(library.hidden_count() > 0);
    ui.set_ticked(ModelRc::from(Rc::new(VecModel::from(ticked))));
    // Recent games are few: their covers are always decoded. Grid covers: see `render_art`.
    let recents: Vec<GameItem> = library
        .recents
        .iter()
        .map(|i| {
            game_item(
                &library.entries[*i],
                art.cover(&library.entries[*i].game.id),
            )
        })
        .collect();
    ui.set_recents(ModelRc::from(Rc::new(VecModel::from(recents))));
    let games: Vec<GameItem> = library
        .visible
        .iter()
        .map(|i| game_item(&library.entries[*i], slint::Image::default()))
        .collect();
    ui.set_games(ModelRc::from(Rc::new(VecModel::from(games))));
}

/// Decodes the covers of grid cards near the focus and drops those far from it.
fn render_art(ui: &ConsoleWindow, state: &State, art: &ArtStore) {
    let library = &state.library;
    let games = ui.get_games();
    let near = art::window(state, games.row_count());
    // Kept a little wider than decoded, so moving back and forth does not decode again.
    let margin = art::ROWS_KEPT * crate::state::GRID_COLUMNS;
    let keep = near.start.saturating_sub(margin)..near.end + margin;
    for row in 0..games.row_count() {
        let (Some(mut item), Some(entry)) = (
            games.row_data(row),
            library
                .visible
                .get(row)
                .and_then(|i| library.entries.get(*i)),
        ) else {
            continue;
        };
        let shown = item.artwork.size().width > 0;
        if near.contains(&row) && !shown && art.has_cover(&entry.game.id) {
            item.artwork = art.cover(&entry.game.id);
            games.set_row_data(row, item);
        } else if !keep.contains(&row) && shown {
            item.artwork = slint::Image::default();
            games.set_row_data(row, item);
        }
    }
}

/// Lines of the open panel.
fn render_panel(ui: &ConsoleWindow, state: &State, now: SystemTime) {
    ui.set_panel_open(state.panel.is_some());
    let Some(panel) = state.panel else {
        return;
    };
    ui.set_panel_kind(match panel.kind {
        PanelKind::Filters => 0,
        PanelKind::GameOptions => 1,
        PanelKind::SaveVersions => 2,
    });
    let lines: Vec<PanelLine> = state
        .panel_items()
        .iter()
        .map(|item| {
            let checked = state.panel_checked(item);
            match item {
                PanelItem::Sort(order) => PanelLine {
                    kind: 0,
                    code: sort_code(*order),
                    text: SharedString::new(),
                    checked,
                    age: 0,
                    size_kb: 0,
                },
                PanelItem::Tag(tag) => {
                    let (code, text) = tag_code(tag, &state.library);
                    PanelLine {
                        kind: 1,
                        code,
                        text: text.into(),
                        checked,
                        age: 0,
                        size_kb: 0,
                    }
                }
                PanelItem::ShowHidden => PanelLine {
                    kind: 3,
                    code: index(state.library.hidden_count()),
                    checked,
                    ..PanelLine::default()
                },
                PanelItem::PlayWith(choice) => PanelLine {
                    kind: 4,
                    code: match choice {
                        None => 0,
                        Some(PlayWith::Gamepad) => 1,
                        Some(PlayWith::Keyboard) => 2,
                    },
                    checked,
                    ..PanelLine::default()
                },
                PanelItem::Version(i) => {
                    let Some(version) = state.versions.get(*i) else {
                        return PanelLine::default();
                    };
                    let minutes = now
                        .duration_since(version.created_at)
                        .unwrap_or(Duration::ZERO)
                        .as_secs()
                        / 60;
                    PanelLine {
                        kind: 2,
                        code: reason_code(version.reason),
                        text: SharedString::new(),
                        size_kb: size_kb(version.size),
                        checked,
                        age: i32::try_from(minutes).unwrap_or(i32::MAX),
                    }
                }
            }
        })
        .collect();
    ui.set_panel_lines(ModelRc::from(Rc::new(VecModel::from(lines))));
    ui.set_panel_index(index(panel.index));
}

/// Code understood by `VersionTexts.reason`.
fn reason_code(reason: VersionReason) -> i32 {
    match reason {
        VersionReason::BeforeGame => 0,
        VersionReason::AfterGame => 1,
        VersionReason::BeforeRestore => 2,
        VersionReason::Manual => 3,
    }
}

/// Archive size in KiB, rounded up (shown by `VersionTexts.size`).
pub fn size_kb(bytes: u64) -> i32 {
    i32::try_from(bytes.div_ceil(1024)).unwrap_or(i32::MAX)
}

/// Code understood by `Texts.sort-name`.
fn sort_code(order: SortOrder) -> i32 {
    match order {
        SortOrder::Name => 0,
        SortOrder::LastPlayed => 1,
        SortOrder::PlayTime => 2,
        SortOrder::Added => 3,
    }
}

/// Code and text understood by `Texts.tag-name` (labels shown by their display name).
fn tag_code<'a>(tag: &'a Tag, library: &'a Library) -> (i32, &'a str) {
    match tag {
        Tag::NeverPlayed => (1, ""),
        Tag::RecentlyPlayed => (2, ""),
        Tag::Label(key) => {
            let name = library
                .labels
                .iter()
                .find(|l| l.tag() == *tag)
                .map_or(key.as_str(), |l| l.name.as_str());
            (0, name)
        }
        Tag::Source(id) => (0, id.as_str()),
    }
}

fn game_item(entry: &Entry, artwork: slint::Image) -> GameItem {
    GameItem {
        title: entry.game.title.as_str().into(),
        source: entry.game.source.as_str().into(),
        monogram: monogram(&entry.game.title).into(),
        artwork,
    }
}

/// Code understood by `Texts.gamepad-support`.
fn support_code(support: Option<GamepadSupport>) -> i32 {
    match support {
        None => 0,
        Some(GamepadSupport::Full) => 1,
        Some(GamepadSupport::Discouraged) => 2,
        Some(GamepadSupport::KeyboardOnly) => 3,
    }
}

/// NAS state of a game's saves for the page: -1 nothing to show, 0 synced, 1 waiting,
/// 2 error, 3 conflict.
fn nas_code(state: &State, game: &lico_core::model::GameId) -> i32 {
    use lico_core::model::SyncState;
    match state.nas.as_ref().and_then(|m| m.get(game)) {
        None => -1,
        Some(SyncState::Synced) => 0,
        Some(SyncState::Pending) => 1,
        Some(SyncState::Failed) => 2,
        Some(SyncState::Conflict) => 3,
    }
}

fn page_info(entry: &Entry, state: &State, art: &ArtStore, now: SystemTime) -> PageInfo {
    let running = state.running.as_ref();
    PageInfo {
        title: entry.game.title.as_str().into(),
        source: entry.game.source.as_str().into(),
        monogram: monogram(&entry.game.title).into(),
        artwork: art.cover(&entry.game.id),
        hero: art.hero(&entry.game.id),
        description: entry
            .game
            .attribute(lico_core::model::media::attr::DESCRIPTION)
            .unwrap_or_default()
            .into(),
        sessions: i32::try_from(entry.stats.sessions).unwrap_or(i32::MAX),
        minutes: i32::try_from(entry.stats.total.as_secs() / 60).unwrap_or(i32::MAX),
        days: days_since(entry.stats.last_played, now),
        running: running == Some(&entry.game.id),
        other_running: running.is_some_and(|id| *id != entry.game.id),
        labels: entry
            .game
            .labels
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>()
            .join(" · ")
            .into(),
        file: entry
            .game
            .attribute(attr::ROM_FILE)
            .unwrap_or_default()
            .into(),
        nas: nas_code(state, &entry.game.id),
        gamepad: support_code(gamepad::gamepad_support(&entry.game)),
        hidden: !gamepad::shown_in_console(&entry.game),
    }
}

/// Whole days since `last` (0 = less than 24 h ago), -1 if never played.
pub fn days_since(last: Option<SystemTime>, now: SystemTime) -> i32 {
    match last {
        None => -1,
        Some(t) => {
            let elapsed = now.duration_since(t).unwrap_or(Duration::ZERO);
            i32::try_from(elapsed.as_secs() / 86_400).unwrap_or(i32::MAX)
        }
    }
}

/// Menu item code understood by `Texts.menu-label`.
fn menu_code(item: MenuItem) -> i32 {
    match item {
        MenuItem::Library => 0,
        MenuItem::Settings => 1,
        MenuItem::QuitGame => 2,
        MenuItem::Desktop => 3,
        MenuItem::Suspend => 4,
        MenuItem::Reboot => 5,
        MenuItem::PowerOff => 6,
        MenuItem::CancelLaunch => 7,
    }
}

fn index(i: usize) -> i32 {
    i32::try_from(i).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_since_rounds_down() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10 * 86_400);
        assert_eq!(days_since(None, now), -1);
        assert_eq!(days_since(Some(now), now), 0);
        let earlier = now - Duration::from_secs(86_400 + 5);
        assert_eq!(days_since(Some(earlier), now), 1);
        assert_eq!(days_since(Some(now + Duration::from_secs(9)), now), 0);
    }

    #[test]
    fn sizes_round_up_to_kib() {
        assert_eq!(size_kb(0), 0);
        assert_eq!(size_kb(1), 1);
        assert_eq!(size_kb(2048), 2);
    }
}
