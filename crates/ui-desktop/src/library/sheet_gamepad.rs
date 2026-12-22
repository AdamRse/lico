//! Gamepad block of the game sheet: support (detected, or corrected by the user) and what the
//! player wants to play with, as choice indexes understood by `GameSheet` (`game-sheet.slint`).
//! Rules are in core `model::gamepad`.

use lico_core::model::gamepad::{
    corrected_support, detected_support, play_with, set_corrected_support, set_play_with,
    shown_in_console,
};
use lico_core::model::{Game, GamepadSupport, PlayWith};

use crate::generated::GameSheet;

/// Order of both the support codes and the "Gamepad support" choice (0 = unknown / automatic).
const SUPPORTS: [GamepadSupport; 3] = [
    GamepadSupport::Full,
    GamepadSupport::Discouraged,
    GamepadSupport::KeyboardOnly,
];

/// Order of the "Play with" choice (0 = automatic).
const CHOICES: [PlayWith; 2] = [PlayWith::Gamepad, PlayWith::Keyboard];

/// Shows the gamepad settings of `game`.
pub fn show(sheet: &GameSheet, game: &Game) {
    sheet.set_detected_support(code(&SUPPORTS, detected_support(game)));
    sheet.set_support_index(code(&SUPPORTS, corrected_support(game)));
    sheet.set_play_with_index(code(&CHOICES, play_with(game)));
    sheet.set_in_console(shown_in_console(game));
}

/// Applies the "Gamepad support" choice.
pub fn correct(game: &mut Game, choice: i32) {
    set_corrected_support(game, value(&SUPPORTS, choice));
}

/// Applies the "Play with" choice.
pub fn choose(game: &mut Game, choice: i32) {
    set_play_with(game, value(&CHOICES, choice));
}

/// 0 for none, else position in `order` + 1.
fn code<T: PartialEq>(order: &[T], value: Option<T>) -> i32 {
    value
        .and_then(|v| order.iter().position(|o| *o == v))
        .and_then(|i| i32::try_from(i + 1).ok())
        .unwrap_or(0)
}

fn value<T: Copy>(order: &[T], code: i32) -> Option<T> {
    order
        .get(usize::try_from(code).ok()?.checked_sub(1)?)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        assert_eq!(code(&SUPPORTS, None), 0);
        assert_eq!(value(&SUPPORTS, 0), None);
        for support in SUPPORTS {
            assert_eq!(
                value(&SUPPORTS, code(&SUPPORTS, Some(support))),
                Some(support)
            );
        }
        assert_eq!(value(&CHOICES, 9), None);
        assert_eq!(value(&CHOICES, -1), None);
    }
}
