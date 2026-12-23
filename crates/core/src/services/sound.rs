//! `SoundPlayer`: the sounds of console mode. The UI says what happened (`Cue`), the
//! implementation (`audio`) chooses, mixes and plays the sounds.

/// Something of console mode that is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cue {
    /// The focus moved to another game, filter or menu line.
    Moved,
    /// A game was chosen in the library.
    GameSelected,
    /// The intro animation starts.
    IntroStarted,
    /// The intro was skipped: its sound fades out.
    IntroSkipped,
    /// The loading screen of a game appears: its soundscape plays until `LoadingEnded`.
    LoadingStarted,
    LoadingEnded,
}

/// Plays the sounds of console mode.
pub trait SoundPlayer: Send + Sync {
    /// Plays what `cue` calls for; returns at once. Without a sound output nothing is heard.
    fn play(&self, cue: Cue);
}
