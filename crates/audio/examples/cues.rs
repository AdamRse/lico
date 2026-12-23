//! Plays every cue of console mode in turn, to hear the sounds without starting lico:
//! `cargo run -p audio --example cues [-- <volume in percent>]` (about 20 s).

use std::thread::sleep;
use std::time::Duration;

use audio::AudioPlayer;
use lico_core::services::{Cue, SoundPlayer};

fn main() -> std::io::Result<()> {
    let volume = std::env::args().nth(1).and_then(|v| v.parse().ok());
    let player = AudioPlayer::start(volume.unwrap_or(100))?;
    for (cue, wait_ms) in [
        (Cue::IntroStarted, 6_500),
        (Cue::Moved, 250),
        (Cue::Moved, 250),
        (Cue::Moved, 600),
        (Cue::GameSelected, 1_000),
        (Cue::LoadingStarted, 10_000),
        (Cue::LoadingEnded, 1_500),
    ] {
        println!("{cue:?}");
        player.play(cue);
        sleep(Duration::from_millis(wait_ms));
    }
    Ok(())
}
