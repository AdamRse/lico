//! `[ambience]` section of `config.toml` (`Ambience`): the sounds and the intro animation of
//! console mode. Must not play anything.

use serde::{Deserialize, Serialize};

use super::Section;

/// `[ambience]`: what gives console mode its atmosphere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ambience {
    /// Volume of lico's own sounds in percent (0 = none).
    pub sound_volume: u8,
    /// Intro animation when console mode starts.
    pub intro: bool,
}

impl Default for Ambience {
    fn default() -> Self {
        Self {
            sound_volume: 100,
            intro: true,
        }
    }
}

impl Section for Ambience {
    const NAME: &'static str = "ambience";

    fn validate(&self) -> Result<(), String> {
        if self.sound_volume > 100 {
            return Err("`sound_volume` must be between 0 and 100".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_is_a_percentage() {
        assert!(Ambience::default().validate().is_ok());
        let loud = Ambience {
            sound_volume: 101,
            ..Ambience::default()
        };
        assert!(loud.validate().is_err());
    }
}
