//! The sound files of `crates/audio/sounds`, embedded in the binary, and their decoding (`Clip`).
//! Made with `scripts/import-sound.sh`, which also sets their level: no volume is corrected here.

use std::io::Cursor;
use std::sync::Arc;

use lewton::inside_ogg::OggStreamReader;

use crate::{CHANNELS, SAMPLE_RATE};

/// Decoded sound: left and right samples alternate.
pub type Clip = Arc<[i16]>;

macro_rules! sound {
    ($name:literal) => {
        include_bytes!(concat!("../sounds/", $name, ".ogg"))
    };
}

/// The focus moves.
pub const TIC: &[u8] = sound!("tic");
/// A game is chosen.
pub const GAME_SELECTED: &[u8] = sound!("game-selected");
/// Goes with the intro animation: its loudest moment is at 2.35 s.
pub const INTRO: &[u8] = sound!("intro");
/// Background of the loading screen, repeated.
pub const LOADING_LOOP: &[u8] = sound!("loading-loop");
/// Played at random over `LOADING_LOOP`; adding a file here is enough.
pub const LOADING_RANDOM: &[&[u8]] = &[
    sound!("loading-random-1"),
    sound!("loading-random-2"),
    sound!("loading-random-3"),
    sound!("loading-random-4"),
    sound!("loading-random-5"),
    sound!("loading-random-6"),
    sound!("loading-random-7"),
    sound!("loading-random-8"),
    sound!("loading-random-9"),
];

/// Why a sound cannot be decoded.
#[derive(Debug, thiserror::Error)]
pub enum SoundError {
    #[error("not a readable Ogg Vorbis file: {0}")]
    Vorbis(#[from] lewton::VorbisError),
    #[error("{rate} Hz with {channels} channel(s), use scripts/import-sound.sh")]
    Format { rate: u32, channels: u8 },
}

/// Decodes one of the files above.
pub fn decode(file: &[u8]) -> Result<Clip, SoundError> {
    let mut reader = OggStreamReader::new(Cursor::new(file))?;
    let (rate, channels) = (
        reader.ident_hdr.audio_sample_rate,
        reader.ident_hdr.audio_channels,
    );
    if rate != SAMPLE_RATE || usize::from(channels) != CHANNELS {
        return Err(SoundError::Format { rate, channels });
    }
    let mut samples = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl()? {
        samples.extend(packet);
    }
    Ok(samples.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(file: &[u8]) -> f32 {
        let clip = decode(file).unwrap();
        (clip.len() / CHANNELS) as f32 / SAMPLE_RATE as f32
    }

    #[test]
    fn every_file_is_decoded() {
        for file in [TIC, GAME_SELECTED, INTRO, LOADING_LOOP]
            .iter()
            .chain(LOADING_RANDOM)
        {
            let clip = decode(file).unwrap();
            assert!(clip.iter().any(|s| s.unsigned_abs() > 1_000), "silent file");
        }
    }

    #[test]
    fn lengths_are_kept() {
        assert!(seconds(TIC) < 0.2, "a tic must be short");
        // The loop has no gap at its end: exactly the 9.594 s of the original.
        assert!((seconds(LOADING_LOOP) - 9.594).abs() < 0.001);
    }

    #[test]
    fn a_tic_is_heard_at_once() {
        let clip = decode(TIC).unwrap();
        let first = clip.iter().position(|s| s.unsigned_abs() > 300).unwrap();
        assert!(first / CHANNELS < SAMPLE_RATE as usize / 20);
    }

    #[test]
    fn broken_file_is_an_error() {
        assert!(decode(b"not a sound").is_err());
    }
}
