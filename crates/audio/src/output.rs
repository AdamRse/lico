//! Connection to the sound server (PipeWire or PulseAudio, both speak PulseAudio's protocol):
//! `Output` is one stream on the default output, fed by the mixer and paused when it is silent.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::executor::block_on;
use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    self, ChannelMap, ChannelVolume, PlaybackStreamParams, Prop, Props, SampleFormat, SampleSpec,
};
use pulseaudio::{AsPlaybackSource, Client, ClientError, PlaybackStream};

use crate::mixer::Mixer;
use crate::player::Order;
use crate::{CHANNELS, SAMPLE_RATE};

/// Bytes per second of the stream.
const BYTES_PER_S: u32 = SAMPLE_RATE * CHANNELS as u32 * 2;
/// Sound prepared in advance: short, so a tic follows the finger.
const BUFFER_MS: u32 = 40;
/// Silence before the stream is paused: longer than the pauses between two moves.
const QUIET_BYTES: usize = 2 * BYTES_PER_S as usize;

/// An open stream.
pub struct Output {
    stream: PlaybackStream,
    // Ends the connection when dropped, after the stream.
    _client: Client,
}

impl Output {
    /// Connects, playing `mixer` right away. Sends `Order::Quiet` when nothing has been heard for
    /// a while.
    pub fn open(mixer: &Arc<Mutex<Mixer>>, orders: Sender<Order>) -> Result<Self, ClientError> {
        let client = Client::from_env(c"lico")?;
        let mut props = Props::new();
        props.set(Prop::MediaName, c"lico");
        props.set(Prop::MediaRole, c"game");
        let params = PlaybackStreamParams {
            sample_spec: SampleSpec {
                format: SampleFormat::S16Le,
                channels: CHANNELS as u8,
                sample_rate: SAMPLE_RATE,
            },
            channel_map: ChannelMap::stereo(),
            sink_name: Some(protocol::DEFAULT_SINK.to_owned()),
            cvolume: Some(ChannelVolume::norm(CHANNELS as u8)),
            buffer_attr: BufferAttr {
                target_length: BYTES_PER_S / 1_000 * BUFFER_MS,
                ..BufferAttr::default()
            },
            flags: StreamFlags {
                adjust_latency: true,
                ..StreamFlags::default()
            },
            props,
            ..PlaybackStreamParams::default()
        };
        let mixer = Arc::clone(mixer);
        let mut quiet = 0;
        let source = move |out: &mut [u8]| {
            let mut mixer = lock(&mixer);
            let before = quiet;
            quiet = if mixer.is_silent() {
                quiet + out.len()
            } else {
                0
            };
            mixer.fill(out);
            if before < QUIET_BYTES && quiet >= QUIET_BYTES {
                // Fails only when the player is closing.
                let _ = orders.send(Order::Quiet);
            }
            out.len()
        };
        let stream = block_on(client.create_playback_stream(params, source.as_playback_source()))?;
        Ok(Self {
            stream,
            _client: client,
        })
    }

    /// Lets the sound server sleep.
    pub fn pause(&self) -> Result<(), ClientError> {
        block_on(self.stream.cork())
    }

    /// Plays again; an error means the stream is gone.
    pub fn resume(&self) -> Result<(), ClientError> {
        block_on(self.stream.uncork())
    }
}

/// The mixer stays usable whatever happened to another thread.
pub fn lock(mixer: &Mutex<Mixer>) -> MutexGuard<'_, Mixer> {
    mixer.lock().unwrap_or_else(PoisonError::into_inner)
}
