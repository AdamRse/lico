//! Gamepad support of a game and the rule deciding whether console mode lists it.
//! `GamepadSupport` is a fact about the game (found online, or corrected by the user);
//! `PlayWith` is the player's own choice and always wins. Both live in game attributes (`attr`),
//! kept across rescans. No I/O: online lookups are in the `metadata` crate.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{Game, SourceId};

/// Game attributes about gamepads (kept across rescans, see `sync_source`).
pub mod attr {
    /// Support found online.
    pub const DETECTED: &str = "gamepad_detected";
    /// Unix seconds of the last complete online lookup (found or not).
    pub const CHECKED: &str = "gamepad_checked";
    /// Support set by the user, instead of the one found online.
    pub const CORRECTED: &str = "gamepad_support";
    /// What the player prefers for this game (`PlayWith`).
    pub const PLAY_WITH: &str = "play_with";
}

/// How well a game plays with a gamepad, from worst to best (the order is used to keep the best
/// answer when stores disagree). "Unknown" is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GamepadSupport {
    /// Keyboard and mouse only.
    KeyboardOnly,
    /// Works partly: a keyboard or mouse may be needed at times.
    Discouraged,
    /// Fully playable with a gamepad.
    Full,
}

impl GamepadSupport {
    /// Stored text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeyboardOnly => "keyboard-only",
            Self::Discouraged => "discouraged",
            Self::Full => "full",
        }
    }

    /// Reads `as_str` back.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::KeyboardOnly, Self::Discouraged, Self::Full]
            .into_iter()
            .find(|s| s.as_str() == text)
    }
}

/// What the player wants to play a game with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayWith {
    Gamepad,
    Keyboard,
}

impl PlayWith {
    /// Stored text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gamepad => "gamepad",
            Self::Keyboard => "keyboard",
        }
    }

    /// Reads `as_str` back.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Gamepad, Self::Keyboard]
            .into_iter()
            .find(|p| p.as_str() == text)
    }
}

/// Support without the user's correction: emulated consoles are made for gamepads, other games
/// need an online answer.
pub fn detected_support(game: &Game) -> Option<GamepadSupport> {
    if game.source == SourceId::EMULATOR {
        return Some(GamepadSupport::Full);
    }
    GamepadSupport::parse(game.attribute(attr::DETECTED)?)
}

/// Support set by the user.
pub fn corrected_support(game: &Game) -> Option<GamepadSupport> {
    GamepadSupport::parse(game.attribute(attr::CORRECTED)?)
}

/// Support to use: the user's correction, else the detected one; `None` = unknown.
pub fn gamepad_support(game: &Game) -> Option<GamepadSupport> {
    corrected_support(game).or_else(|| detected_support(game))
}

/// The player's choice; `None` = automatic (follow the support).
pub fn play_with(game: &Game) -> Option<PlayWith> {
    PlayWith::parse(game.attribute(attr::PLAY_WITH)?)
}

/// Whether console mode lists the game: the player's choice first; else games known to need a
/// keyboard are hidden, unknown ones are shown (a game never disappears without a reason).
pub fn shown_in_console(game: &Game) -> bool {
    match play_with(game) {
        Some(choice) => choice == PlayWith::Gamepad,
        None => matches!(gamepad_support(game), None | Some(GamepadSupport::Full)),
    }
}

/// Stores or clears (`None`) the player's choice.
pub fn set_play_with(game: &mut Game, choice: Option<PlayWith>) {
    set(game, attr::PLAY_WITH, choice.map(PlayWith::as_str));
}

/// Stores or clears (`None`) the user's correction of the support.
pub fn set_corrected_support(game: &mut Game, support: Option<GamepadSupport>) {
    set(game, attr::CORRECTED, support.map(GamepadSupport::as_str));
}

/// Stores the answer of a complete online lookup; nothing found keeps an earlier answer.
pub fn set_detected_support(game: &mut Game, found: Option<GamepadSupport>, now: SystemTime) {
    if let Some(support) = found {
        set(game, attr::DETECTED, Some(support.as_str()));
    }
    let secs = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    set(game, attr::CHECKED, Some(&secs.to_string()));
}

/// Whether to ask online: not when fully supported already, nor again before `retry_after`
/// (games gain gamepad support with updates).
pub fn needs_support_lookup(game: &Game, now: SystemTime, retry_after: Duration) -> bool {
    if detected_support(game) == Some(GamepadSupport::Full) {
        return false;
    }
    let checked = game
        .attribute(attr::CHECKED)
        .and_then(|s| s.parse::<u64>().ok())
        .and_then(|secs| UNIX_EPOCH.checked_add(Duration::from_secs(secs)));
    !checked.is_some_and(|at| now.duration_since(at).is_ok_and(|age| age < retry_after))
}

fn set(game: &mut Game, key: &str, value: Option<&str>) {
    match value {
        Some(v) => game.attributes.insert(key.into(), v.into()),
        None => game.attributes.remove(key),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(source: SourceId) -> Game {
        Game::new(source, "1", "x")
    }

    #[test]
    fn default_follows_support_and_unknown_is_shown() {
        let mut g = game(SourceId::STEAM);
        assert_eq!(gamepad_support(&g), None);
        assert!(shown_in_console(&g));
        for (support, shown) in [
            (GamepadSupport::Full, true),
            (GamepadSupport::Discouraged, false),
            (GamepadSupport::KeyboardOnly, false),
        ] {
            set_detected_support(&mut g, Some(support), UNIX_EPOCH);
            assert_eq!(gamepad_support(&g), Some(support));
            assert_eq!(shown_in_console(&g), shown, "{support:?}");
        }
        assert!(shown_in_console(&game(SourceId::EMULATOR)));
    }

    #[test]
    fn player_choice_always_wins_and_correction_beats_detection() {
        let mut g = game(SourceId::STEAM);
        set_detected_support(&mut g, Some(GamepadSupport::KeyboardOnly), UNIX_EPOCH);
        set_play_with(&mut g, Some(PlayWith::Gamepad));
        assert!(shown_in_console(&g));
        set_play_with(&mut g, None);
        assert!(!shown_in_console(&g));
        set_corrected_support(&mut g, Some(GamepadSupport::Full));
        assert!(shown_in_console(&g));
        set_play_with(&mut g, Some(PlayWith::Keyboard));
        assert!(!shown_in_console(&g));
        assert_eq!(detected_support(&g), Some(GamepadSupport::KeyboardOnly));
    }

    #[test]
    fn lookups_are_spaced_and_stop_once_fully_supported() {
        let day = Duration::from_secs(86_400);
        let now = UNIX_EPOCH + day * 100;
        let mut g = game(SourceId::GOG);
        assert!(needs_support_lookup(&g, now, day * 30));
        set_detected_support(&mut g, Some(GamepadSupport::Discouraged), now - day * 10);
        assert!(!needs_support_lookup(&g, now, day * 30));
        assert!(needs_support_lookup(&g, now, day * 5));
        set_detected_support(&mut g, None, now);
        assert_eq!(gamepad_support(&g), Some(GamepadSupport::Discouraged));
        set_detected_support(&mut g, Some(GamepadSupport::Full), now - day * 90);
        assert!(!needs_support_lookup(&g, now, day * 5));
        assert!(!needs_support_lookup(&game(SourceId::EMULATOR), now, day));
    }
}
