//! `AudioPlayer`: turns `Cue`s into sounds. Its thread (`lico-audio`) decodes the files, opens
//! the output at the first sound and pauses it when all is quiet. No sound server: one warning,
//! then a new try at each cue.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use lico_core::services::{Cue, SoundPlayer};

use crate::mixer::{Group, Mixer};
use crate::output::{Output, lock};
use crate::sounds::{self, Clip};

/// What the thread is asked.
pub enum Order {
    Play(Cue),
    /// The mixer has been silent for a while (sent by the output).
    Quiet,
    Stop,
}

/// Plays the sounds of console mode; dropping it stops them.
pub struct AudioPlayer {
    orders: Sender<Order>,
}

impl AudioPlayer {
    /// Starts the thread; `volume` in percent.
    pub fn start(volume: u8) -> std::io::Result<Self> {
        let (orders, receiver) = mpsc::channel();
        let worker = Worker {
            mixer: Arc::new(Mutex::new(Mixer::new(volume, fastrand::Rng::new()))),
            output: None,
            orders: orders.clone(),
            warned: false,
        };
        std::thread::Builder::new()
            .name("lico-audio".into())
            .spawn(move || worker.run(&receiver))?;
        Ok(Self { orders })
    }
}

impl SoundPlayer for AudioPlayer {
    fn play(&self, cue: Cue) {
        // Fails only if the thread is gone: no sound then.
        let _ = self.orders.send(Order::Play(cue));
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Stop);
    }
}

struct Worker {
    mixer: Arc<Mutex<Mixer>>,
    output: Option<Output>,
    orders: Sender<Order>,
    /// The missing output was already reported.
    warned: bool,
}

impl Worker {
    fn run(mut self, orders: &Receiver<Order>) {
        // Heard all the time: decoded once. The others are decoded when needed, then freed.
        let tic = clip(sounds::TIC);
        let selected = clip(sounds::GAME_SELECTED);
        while let Ok(order) = orders.recv() {
            match order {
                Order::Play(Cue::Moved) => self.play(&tic, Group::Interface),
                Order::Play(Cue::GameSelected) => self.play(&selected, Group::Interface),
                Order::Play(Cue::IntroStarted) => self.play(&clip(sounds::INTRO), Group::Intro),
                Order::Play(Cue::IntroSkipped) => lock(&self.mixer).stop(Group::Intro),
                Order::Play(Cue::LoadingStarted) => self.start_loading(),
                Order::Play(Cue::LoadingEnded) => lock(&self.mixer).stop(Group::Loading),
                Order::Quiet => self.pause(),
                Order::Stop => return,
            }
        }
    }

    fn play(&mut self, clip: &Option<Clip>, group: Group) {
        if let Some(clip) = clip
            && self.wake()
        {
            lock(&self.mixer).play(clip.clone(), group);
        }
    }

    fn start_loading(&mut self) {
        let Some(background) = clip(sounds::LOADING_LOOP) else {
            return;
        };
        let random = sounds::LOADING_RANDOM
            .iter()
            .filter_map(|file| clip(file))
            .collect();
        if self.wake() {
            lock(&self.mixer).start_loading(background, random);
        }
    }

    /// Makes sure the output plays, connecting again if it was lost; false = no sound.
    fn wake(&mut self) -> bool {
        if let Some(output) = &self.output {
            match output.resume() {
                Ok(()) => return true,
                Err(err) => tracing::info!(%err, "sound output lost, opening it again"),
            }
            self.output = None;
        }
        match Output::open(&self.mixer, self.orders.clone()) {
            Ok(output) => {
                tracing::debug!("sound output open");
                self.output = Some(output);
                self.warned = false;
                true
            }
            Err(err) => {
                if !self.warned {
                    tracing::warn!(%err, "no sound in console mode");
                    self.warned = true;
                }
                false
            }
        }
    }

    fn pause(&mut self) {
        // A sound may have started since the output noticed the silence.
        if !lock(&self.mixer).is_silent() {
            return;
        }
        if let Some(output) = &self.output
            && let Err(err) = output.pause()
        {
            tracing::debug!(%err, "sound output lost");
            self.output = None;
        }
    }
}

fn clip(file: &[u8]) -> Option<Clip> {
    sounds::decode(file)
        .inspect_err(|err| tracing::error!(%err, "sound not usable"))
        .ok()
}
