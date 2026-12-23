//! Tests of the mixer: levels, loop, fades, random sounds of the loading screen.

use super::*;

/// A clip of `frames` frames, all at `value`.
fn clip(value: i16, frames: usize) -> Clip {
    vec![value; frames * CHANNELS].into()
}

fn mixer(volume: u8) -> Mixer {
    Mixer::new(volume, fastrand::Rng::with_seed(7))
}

/// Left channel of the next `frames` frames.
fn left(mixer: &mut Mixer, frames: usize) -> Vec<i16> {
    let mut out = vec![0xAA; frames * CHANNELS * 2];
    mixer.fill(&mut out);
    out.as_chunks::<4>()
        .0
        .iter()
        .map(|f| i16::from_le_bytes([f[0], f[1]]))
        .collect()
}

#[test]
fn nothing_playing_is_silence() {
    let mut m = mixer(100);
    assert!(m.is_silent());
    assert_eq!(left(&mut m, 4), [0; 4]);
}

#[test]
fn sounds_add_up_then_end() {
    let mut m = mixer(100);
    m.play(clip(100, 4), Group::Interface);
    m.play(clip(20, 2), Group::Interface);
    assert_eq!(left(&mut m, 6), [120, 120, 100, 100, 0, 0]);
    assert!(m.is_silent());
}

#[test]
fn too_loud_is_limited_and_volume_applies() {
    let mut m = mixer(100);
    m.play(clip(30_000, 2), Group::Interface);
    m.play(clip(30_000, 2), Group::Interface);
    assert_eq!(left(&mut m, 1), [i16::MAX]);
    let mut half = mixer(50);
    half.play(clip(1_000, 2), Group::Interface);
    assert_eq!(left(&mut half, 1), [250]);
}

#[test]
fn skipped_intro_fades_out_alone() {
    let mut m = mixer(100);
    m.play(clip(10_000, 96_000), Group::Intro);
    m.stop(Group::Intro);
    let heard = left(&mut m, frames(INTRO_FADE_OUT_MS) + 10);
    assert!(heard[0] > 9_000 && heard[frames(INTRO_FADE_OUT_MS) / 2] < 5_100);
    assert_eq!(heard.last(), Some(&0));
    assert!(m.is_silent());
}

#[test]
fn background_loops_without_a_gap() {
    let mut m = mixer(100);
    m.start_loading(clip(1_000, 480), Vec::new());
    left(&mut m, frames(LOADING_FADE_IN_MS) + 10);
    assert!(left(&mut m, 5_000).iter().all(|s| *s >= 999));
    assert!(!m.is_silent());
    m.stop(Group::Loading);
    left(&mut m, frames(LOADING_FADE_OUT_MS) + 500);
    assert!(m.is_silent());
}

#[test]
fn random_sounds_come_at_random_moments() {
    let mut m = mixer(100);
    // One frame each, so every start is one sample above the silent background.
    let sounds = (1..=9).map(|i| clip(i * 100, 1)).collect();
    m.start_loading(clip(0, 480), sounds);
    let heard = left(&mut m, frames(120_000));
    let starts: Vec<(usize, i16)> = heard
        .iter()
        .enumerate()
        .filter(|(_, s)| **s != 0)
        .map(|(i, s)| (i, *s))
        .collect();
    let gaps: Vec<usize> = starts.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let allowed = frames(*RANDOM_GAP_MS.start())..=frames(*RANDOM_GAP_MS.end());
    assert!(gaps.len() > 40 && gaps.iter().all(|g| allowed.contains(g)));
    let mut kinds: Vec<i16> = starts.iter().map(|(_, s)| *s).collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds.len(), 9, "every sound is used");
}

#[test]
fn many_tics_do_not_pile_up() {
    let mut m = mixer(100);
    m.start_loading(clip(0, 480), Vec::new());
    for _ in 0..50 {
        m.play(clip(1, 48_000), Group::Interface);
    }
    assert_eq!(m.voices.len(), MAX_VOICES);
    assert!(m.voices[0].looped, "the background is kept");
}
