//! Sound wiring: the player of console mode's sounds, from `[ambience]`.

use std::sync::Arc;

use lico_core::services::SoundPlayer;
use storage::config::Ambience;

/// Starts the player; `None` when the user wants no sound (or it cannot start).
pub fn player(ambience: &Ambience) -> Option<Arc<dyn SoundPlayer>> {
    if ambience.sound_volume == 0 {
        return None;
    }
    match audio::AudioPlayer::start(ambience.sound_volume) {
        Ok(player) => Some(Arc::new(player)),
        Err(err) => {
            tracing::warn!(%err, "console mode without sounds");
            None
        }
    }
}
