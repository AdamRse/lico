//! Sound outputs through `pactl -f json` (PipeWire or PulseAudio): lists them, finds the one of a
//! screen, and what must be put back after console mode (`SavedSound`).
//! Pure (text in, values out); `setup` runs the commands.

use std::collections::BTreeMap;

use lico_core::model::setup::SoundOutput;
use serde::{Deserialize, Serialize};

/// A sound card (`pactl list cards`).
#[derive(Debug, Clone, Deserialize)]
pub struct Card {
    pub name: String,
    #[serde(default)]
    pub active_profile: String,
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
    #[serde(default)]
    pub ports: BTreeMap<String, Port>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub priority: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Port {
    #[serde(default)]
    pub availability: String,
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
    #[serde(default)]
    pub profiles: Vec<String>,
}

/// A usable output (`pactl list sinks`).
#[derive(Debug, Clone, Deserialize)]
pub struct Sink {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub active_port: Option<String>,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub channel_map: String,
    #[serde(default)]
    pub volume: BTreeMap<String, Volume>,
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Volume {
    pub value: u32,
}

/// Parses `pactl -f json list cards` or `list sinks`.
pub fn parse<T: serde::de::DeserializeOwned>(json: &str) -> Option<Vec<T>> {
    serde_json::from_str(json).ok()
}

impl Sink {
    /// Goes through a video cable: exists only while the screen is on.
    fn is_screen(&self) -> bool {
        self.active_port
            .as_deref()
            .is_some_and(|p| p.starts_with("hdmi"))
    }

    fn label(&self) -> String {
        // pactl writes "(null)" for names with accents.
        self.description
            .as_deref()
            .filter(|d| !d.is_empty() && *d != "(null)")
            .or_else(|| {
                self.properties
                    .get("device.description")
                    .map(String::as_str)
            })
            .unwrap_or(&self.name)
            .to_owned()
    }

    /// Volume of each channel in the order `pactl set-sink-volume` wants.
    fn channel_volumes(&self) -> Vec<u32> {
        self.channel_map
            .split(',')
            .filter_map(|channel| self.volume.get(channel).map(|v| v.value))
            .collect()
    }
}

/// Outputs that do not depend on a screen, for the settings.
pub fn outputs(sinks: &[Sink]) -> Vec<SoundOutput> {
    sinks
        .iter()
        .filter(|s| !s.is_screen())
        .map(|s| SoundOutput {
            id: s.name.clone(),
            label: s.label(),
        })
        .collect()
}

/// Where the sound of a screen is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenSound {
    /// The sink to use.
    Ready(String),
    /// The card must be switched to this profile first (one output at a time on graphics cards).
    Profile { card: String, profile: String },
    /// The card does not see the screen (yet: it takes a moment after turning it on).
    Missing,
}

/// Finds the sound output of the screen announcing `model`.
pub fn of_screen(model: &str, cards: &[Card], sinks: &[Sink]) -> ScreenSound {
    let port = cards.iter().find_map(|card| {
        card.ports
            .iter()
            .find(|(_, p)| {
                p.availability != "not available"
                    && p.properties
                        .get("device.product.name")
                        .is_some_and(|n| n == model)
            })
            .map(|(name, port)| (card, name, port))
    });
    let Some((card, name, port)) = port else {
        return ScreenSound::Missing;
    };
    let prefix = card.name.replacen("alsa_card.", "alsa_output.", 1);
    if let Some(sink) = sinks
        .iter()
        .find(|s| s.active_port.as_ref() == Some(name) && s.name.starts_with(&prefix))
    {
        return ScreenSound::Ready(sink.name.clone());
    }
    port.profiles
        .iter()
        .max_by_key(|p| card.profiles.get(*p).map_or(0, |p| p.priority))
        .map_or(ScreenSound::Missing, |profile| ScreenSound::Profile {
            card: card.name.clone(),
            profile: profile.clone(),
        })
}

/// Sound state to put back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSound {
    pub default_sink: Option<String>,
    /// Card → profile.
    pub profiles: BTreeMap<String, String>,
    /// Sink → muted, volume of each channel.
    pub volumes: BTreeMap<String, (bool, Vec<u32>)>,
}

impl SavedSound {
    pub fn new(default_sink: Option<String>, cards: &[Card], sinks: &[Sink]) -> Self {
        Self {
            default_sink,
            profiles: cards
                .iter()
                .filter(|c| !c.active_profile.is_empty())
                .map(|c| (c.name.clone(), c.active_profile.clone()))
                .collect(),
            volumes: sinks
                .iter()
                .map(|s| (s.name.clone(), (s.mute, s.channel_volumes())))
                .collect(),
        }
    }

    /// Cards on another profile than before: (card, profile to set).
    pub fn changed_profiles(&self, cards: &[Card]) -> Vec<(String, String)> {
        cards
            .iter()
            .filter_map(|c| {
                let before = self.profiles.get(&c.name)?;
                (*before != c.active_profile).then(|| (c.name.clone(), before.clone()))
            })
            .collect()
    }

    /// `pactl` commands putting the volumes back, only for sinks that changed.
    pub fn volume_commands(&self, sinks: &[Sink]) -> Vec<Vec<String>> {
        let mut commands = Vec::new();
        for sink in sinks {
            let Some((mute, volumes)) = self.volumes.get(&sink.name) else {
                continue;
            };
            if *volumes != sink.channel_volumes() && !volumes.is_empty() {
                let mut command = vec!["set-sink-volume".to_owned(), sink.name.clone()];
                command.extend(volumes.iter().map(ToString::to_string));
                commands.push(command);
            }
            if *mute != sink.mute {
                let state = if *mute { "1" } else { "0" };
                commands.push(vec![
                    "set-sink-mute".into(),
                    sink.name.clone(),
                    state.into(),
                ]);
            }
        }
        commands
    }
}

/// Default output chosen by the user, from `pw-metadata`'s text: unlike `pactl
/// get-default-sink`, right even while that output is missing.
pub fn configured_default(text: &str) -> Option<String> {
    let value = text
        .lines()
        .find(|l| l.contains("key:'default.configured.audio.sink'"))?
        .split_once("value:'")?
        .1
        .split_once('\'')?
        .0;
    let value: serde_json::Value = serde_json::from_str(value).ok()?;
    value.get("name")?.as_str().map(str::to_owned)
}
