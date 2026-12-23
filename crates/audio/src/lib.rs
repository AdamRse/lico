//! Sounds of console mode, mixed live and played through PipeWire or PulseAudio.
//! `AudioPlayer` implements core's `SoundPlayer` with one thread, asleep when nothing plays.
//! `sounds` = the embedded files, `mixer` = what is heard (pure), `output` = the sound server.
//! Must not know the UI: it only receives `Cue`s.

mod mixer;
mod output;
mod player;
mod sounds;

pub use player::AudioPlayer;

/// Frames per second of every sound and of the output.
const SAMPLE_RATE: u32 = 48_000;
/// Left and right.
const CHANNELS: usize = 2;
