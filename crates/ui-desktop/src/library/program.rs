//! Which program starts a game just installed from an archive or by its installer: lico's guess, changed by the user
//! under the result of the installation (Library and NAS sections).

use std::path::PathBuf;

use lico_core::CoreResult;
use lico_core::model::native::attr;
use lico_core::model::programs::start_with;
use lico_core::model::{DetectedRunner, InstalledGame};
use lico_core::services::GameRepository;

/// Makes the program `index` of `new` start its game.
pub fn choose(
    games: &dyn GameRepository,
    new: &InstalledGame,
    index: usize,
    runner: Option<&DetectedRunner>,
) -> CoreResult<()> {
    let (Some(program), Some(mut game)) = (new.programs.get(index), games.game(&new.game)?) else {
        return Ok(());
    };
    let unpacked = game.attribute(attr::NAS_FOLDER).map(PathBuf::from);
    let Some(folder) = unpacked.or_else(|| game.install_dir.clone()) else {
        return Ok(());
    };
    start_with(&mut game, &folder, program, runner);
    games.upsert_game(&game)
}
