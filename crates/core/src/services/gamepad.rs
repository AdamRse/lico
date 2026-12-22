//! `GamepadSource`: one online store telling whether a game plays with a gamepad, and the user's
//! edits of the gamepad settings of a game (`edit_game`). Rules are in `model::gamepad`.

use crate::error::CoreResult;
use crate::model::{Game, GameId, gamepad::GamepadSupport};

use super::GameRepository;

/// One provider of gamepad support information.
pub trait GamepadSource: Send + Sync {
    /// Short name for logs.
    fn name(&self) -> &str;
    /// Support of `game`, `None` if the source does not know the game.
    fn support(&self, game: &Game) -> CoreResult<Option<GamepadSupport>>;
}

/// Reads the stored game again, applies `change` and saves it. Returns the new game, `None` if
/// it no longer exists.
pub fn edit_game(
    repo: &dyn GameRepository,
    id: &GameId,
    change: impl FnOnce(&mut Game),
) -> CoreResult<Option<Game>> {
    let Some(mut game) = repo.game(id)? else {
        return Ok(None);
    };
    let before = game.clone();
    change(&mut game);
    if game != before {
        repo.upsert_game(&game)?;
    }
    Ok(Some(game))
}
