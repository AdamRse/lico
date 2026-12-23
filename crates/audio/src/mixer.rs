//! Mixes what is heard: `Mixer` adds up the playing sounds (`Voice`) and, on the loading screen,
//! starts a random one now and then. Counts time in frames, so it needs no timer. Pure: no
//! thread, no sound server.

use std::ops::RangeInclusive;

use crate::sounds::Clip;
use crate::{CHANNELS, SAMPLE_RATE};

/// Milliseconds between the starts of two random sounds of the loading screen.
const RANDOM_GAP_MS: RangeInclusive<u32> = 600..=2_500;
/// The loading background comes in softly, and leaves with everything else of the loading screen.
const LOADING_FADE_IN_MS: u32 = 400;
const LOADING_FADE_OUT_MS: u32 = 900;
const INTRO_FADE_OUT_MS: u32 = 350;
/// More sounds at once only make noise: the oldest one gives way.
const MAX_VOICES: usize = 16;

/// What a sound belongs to: a group is stopped together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Interface,
    Intro,
    Loading,
}

/// A sound being played.
struct Voice {
    clip: Clip,
    group: Group,
    /// Next sample of `clip`.
    at: usize,
    looped: bool,
    gain: f32,
    /// Added to `gain` at each frame; the voice ends when it gets to 0.
    slope: f32,
}

impl Voice {
    fn new(clip: Clip, group: Group) -> Self {
        Self {
            clip,
            group,
            at: 0,
            looped: false,
            gain: 1.0,
            slope: 0.0,
        }
    }

    /// Adds this voice to `out`; false once it has ended.
    fn add_to(&mut self, out: &mut [f32]) -> bool {
        for frame in out.as_chunks_mut::<CHANNELS>().0 {
            if self.at + CHANNELS > self.clip.len() {
                if !self.looped || self.clip.len() < CHANNELS {
                    return false;
                }
                self.at = 0;
            }
            for (sample, from) in frame.iter_mut().zip(&self.clip[self.at..]) {
                *sample += f32::from(*from) * self.gain;
            }
            self.at += CHANNELS;
            self.gain = (self.gain + self.slope).min(1.0);
            if self.gain <= 0.0 {
                return false;
            }
        }
        true
    }
}

/// Random sounds of the loading screen.
struct Loading {
    sounds: Vec<Clip>,
    /// Frames before the next one.
    wait: usize,
}

/// Everything heard right now.
pub struct Mixer {
    voices: Vec<Voice>,
    loading: Option<Loading>,
    volume: f32,
    random: fastrand::Rng,
    /// Reused between two calls of `fill`.
    sum: Vec<f32>,
}

impl Mixer {
    /// `volume` in percent; `random` chooses the sounds of the loading screen.
    pub fn new(volume: u8, random: fastrand::Rng) -> Self {
        let level = f32::from(volume.min(100)) / 100.0;
        Self {
            voices: Vec::new(),
            loading: None,
            // Squared: the ear hears half the volume at 50 %.
            volume: level * level,
            random,
            sum: Vec::new(),
        }
    }

    /// Plays `clip` once.
    pub fn play(&mut self, clip: Clip, group: Group) {
        self.push(Voice::new(clip, group));
    }

    /// Repeats `background` and plays one of `sounds` over it at random moments.
    pub fn start_loading(&mut self, background: Clip, sounds: Vec<Clip>) {
        self.stop(Group::Loading);
        self.push(Voice {
            looped: true,
            gain: 0.0,
            slope: slope(LOADING_FADE_IN_MS),
            ..Voice::new(background, Group::Loading)
        });
        self.loading = Some(Loading {
            sounds,
            wait: self.random_gap(),
        });
    }

    /// Fades out the sounds of `group`.
    pub fn stop(&mut self, group: Group) {
        let fade = match group {
            Group::Loading => {
                self.loading = None;
                LOADING_FADE_OUT_MS
            }
            Group::Intro | Group::Interface => INTRO_FADE_OUT_MS,
        };
        for voice in self.voices.iter_mut().filter(|v| v.group == group) {
            voice.slope = -slope(fade);
        }
    }

    /// Nothing plays and nothing is about to.
    pub fn is_silent(&self) -> bool {
        self.voices.is_empty() && self.loading.is_none()
    }

    /// Writes the next moment of sound (16-bit little-endian, whole frames).
    pub fn fill(&mut self, out: &mut [u8]) {
        let mut sum = std::mem::take(&mut self.sum);
        sum.clear();
        sum.resize(out.len() / 2, 0.0);
        let mut rest = sum.as_mut_slice();
        while !rest.is_empty() {
            // Up to the moment a random sound starts.
            let frames = self
                .loading
                .as_ref()
                .map_or(usize::MAX, |loading| loading.wait);
            let (now, later) = rest.split_at_mut(frames.saturating_mul(CHANNELS).min(rest.len()));
            self.voices.retain_mut(|voice| voice.add_to(now));
            self.advance_loading(now.len() / CHANNELS);
            rest = later;
        }
        for (bytes, sample) in out.as_chunks_mut::<2>().0.iter_mut().zip(&sum) {
            // `as` keeps the value inside 16 bits.
            let sample = (sample * self.volume) as i16;
            *bytes = sample.to_le_bytes();
        }
        self.sum = sum;
    }

    /// `frames` have passed: starts a random sound if it is time.
    fn advance_loading(&mut self, frames: usize) {
        let gap = self.random_gap();
        let Some(loading) = &mut self.loading else {
            return;
        };
        loading.wait = loading.wait.saturating_sub(frames);
        if loading.wait > 0 {
            return;
        }
        loading.wait = gap;
        if let Some(clip) = self.random.choice(&loading.sounds).cloned() {
            self.push(Voice::new(clip, Group::Loading));
        }
    }

    fn random_gap(&mut self) -> usize {
        frames(self.random.u32(RANDOM_GAP_MS))
    }

    fn push(&mut self, voice: Voice) {
        if self.voices.len() >= MAX_VOICES
            && let Some(oldest) = self.voices.iter().position(|v| !v.looped)
        {
            self.voices.remove(oldest);
        }
        self.voices.push(voice);
    }
}

fn frames(ms: u32) -> usize {
    (SAMPLE_RATE / 1_000 * ms) as usize
}

/// Gain change per frame of a fade lasting `ms`.
fn slope(ms: u32) -> f32 {
    1.0 / frames(ms) as f32
}

#[cfg(test)]
#[path = "mixer_tests.rs"]
mod tests;
