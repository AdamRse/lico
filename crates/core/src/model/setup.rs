//! Screens and sound of the console: what is plugged in (`Screen`, `SoundOutput`, `DetectedSetup`),
//! what the user wants in console mode (`ConsoleSetup`) and the resulting layout (`ScreenTarget`).
//! Pure rules; reading and changing the real screens is done by `SetupControl` implementations.

use std::fmt;

/// Below this refresh rate a mode is not picked automatically: games would be jerky (4K TVs often
/// prefer 24 or 30 Hz behind an adapter).
const SMOOTH_MHZ: u32 = 50_000;
/// Smallest height offered to the user.
const MIN_HEIGHT: u32 = 720;

/// A resolution and refresh rate, written `1920x1080@60` or `1920x1080@59.94`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScreenMode {
    pub width: u32,
    pub height: u32,
    /// Refresh rate in thousandths of Hz.
    pub refresh_mhz: u32,
}

impl ScreenMode {
    /// Reads `1920x1080@60`; `None` if malformed.
    pub fn parse(text: &str) -> Option<Self> {
        let (size, hz) = text.trim().split_once('@')?;
        let (width, height) = size.split_once('x')?;
        let hz: f64 = hz.parse().ok()?;
        let mode = Self {
            width: width.parse().ok()?,
            height: height.parse().ok()?,
            refresh_mhz: mhz(hz)?,
        };
        (mode.width > 0 && mode.height > 0).then_some(mode)
    }

    /// Refresh rate in whole Hz (59.94 → 60).
    pub fn hz(&self) -> u32 {
        (self.refresh_mhz + 500) / 1000
    }

    fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// Hz to thousandths of Hz; `None` outside 1–1000 Hz.
pub fn mhz(hz: f64) -> Option<u32> {
    // In range, so the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (1.0..=1000.0)
        .contains(&hz)
        .then(|| (hz * 1000.0).round() as u32)
}

impl fmt::Display for ScreenMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hz = format!("{:.2}", f64::from(self.refresh_mhz) / 1000.0);
        let hz = hz.trim_end_matches('0').trim_end_matches('.');
        write!(f, "{}x{}@{hz}", self.width, self.height)
    }
}

/// A screen plugged into the PC, as the desktop uses it now.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    /// Name of the plug (`DP-3`, `HDMI-A-1`), used to configure it.
    pub connector: String,
    /// Model announced by the screen (`LG TV`); empty if unknown.
    pub model: String,
    /// Turned on in the desktop.
    pub enabled: bool,
    /// Order among screens: the enabled one with the lowest is the main screen.
    pub priority: u32,
    pub mode: Option<ScreenMode>,
    pub modes: Vec<ScreenMode>,
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    /// Turned by a quarter: width and height are swapped.
    pub portrait: bool,
}

impl Screen {
    /// Model, or the plug when the model is unknown.
    pub fn label(&self) -> &str {
        if self.model.is_empty() {
            &self.connector
        } else {
            &self.model
        }
    }

    /// Best mode for games: the largest one that is smooth, at its highest refresh rate; without
    /// any smooth mode, the largest one.
    pub fn auto_mode(&self) -> Option<ScreenMode> {
        let best = |min: u32| {
            self.modes
                .iter()
                .filter(|m| m.refresh_mhz >= min)
                .max_by_key(|m| (m.area(), m.refresh_mhz))
                .copied()
        };
        best(SMOOTH_MHZ).or_else(|| best(0))
    }

    /// The available mode closest to `wanted` (same size), else the automatic one.
    pub fn pick_mode(&self, wanted: Option<ScreenMode>) -> Option<ScreenMode> {
        wanted
            .and_then(|w| {
                self.modes
                    .iter()
                    .filter(|m| (m.width, m.height) == (w.width, w.height))
                    .min_by_key(|m| m.refresh_mhz.abs_diff(w.refresh_mhz))
                    .copied()
            })
            .or_else(|| self.auto_mode())
    }

    /// Modes worth offering: each size once, at its highest refresh rate, largest first.
    pub fn choices(&self) -> Vec<ScreenMode> {
        let mut modes: Vec<ScreenMode> = self
            .modes
            .iter()
            .filter(|m| m.height >= MIN_HEIGHT)
            .copied()
            .collect();
        modes.sort_by_key(|m| std::cmp::Reverse((m.area(), m.width, m.refresh_mhz)));
        modes.dedup_by_key(|m| (m.width, m.height));
        modes
    }
}

/// The main screen of the desktop: the enabled one with the best priority (0 = none set).
pub fn main_screen(screens: &[Screen]) -> Option<&Screen> {
    screens.iter().filter(|s| s.enabled).min_by_key(|s| {
        if s.priority == 0 {
            u32::MAX
        } else {
            s.priority
        }
    })
}

/// A sound output that does not depend on a screen (speakers, headset...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundOutput {
    pub id: String,
    pub label: String,
}

/// What is plugged in now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DetectedSetup {
    pub screens: Vec<Screen>,
    pub sounds: Vec<SoundOutput>,
}

/// Where the sound goes in console mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SoundChoice {
    /// Same output as the desktop.
    #[default]
    Keep,
    /// Through the video cable of the screen on this plug.
    Screen(String),
    /// A `SoundOutput` id.
    Output(String),
}

impl SoundChoice {
    /// Reads the config form: empty, `screen:<plug>` or `output:<id>`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.split_once(':') {
            None if text.is_empty() => Some(Self::Keep),
            Some(("screen", c)) if !c.is_empty() => Some(Self::Screen(c.to_owned())),
            Some(("output", id)) if !id.is_empty() => Some(Self::Output(id.to_owned())),
            _ => None,
        }
    }
}

impl fmt::Display for SoundChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keep => Ok(()),
            Self::Screen(connector) => write!(f, "screen:{connector}"),
            Self::Output(id) => write!(f, "output:{id}"),
        }
    }
}

/// Screens and sound the user wants in console mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSetup {
    /// Off: console mode leaves screens and sound alone.
    pub enabled: bool,
    /// Plugs of the screens turned on; every other one is turned off.
    pub screens: Vec<String>,
    /// Plug of the main screen (always turned on).
    pub main_screen: String,
    /// Mode of the main screen, `None` = automatic.
    pub mode: Option<ScreenMode>,
    pub sound: SoundChoice,
    /// Volume of the PC at 100 % (the TV's remote sets the real one).
    pub full_volume: bool,
}

impl Default for ConsoleSetup {
    fn default() -> Self {
        Self {
            enabled: false,
            screens: Vec::new(),
            main_screen: String::new(),
            mode: None,
            sound: SoundChoice::Keep,
            full_volume: true,
        }
    }
}

/// How one screen must be set; screens without a target are turned off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenTarget {
    pub connector: String,
    pub mode: Option<ScreenMode>,
    pub x: i32,
    pub y: i32,
    /// 1 = main screen.
    pub priority: u32,
}

impl ConsoleSetup {
    /// Layout for console mode: main screen first, the others to its right in the desktop's order.
    /// `None` when the main screen is not plugged in: turning the others off would leave the user
    /// without any picture.
    pub fn layout(&self, screens: &[Screen]) -> Option<Vec<ScreenTarget>> {
        let main = screens.iter().find(|s| s.connector == self.main_screen)?;
        let mut others: Vec<&Screen> = screens
            .iter()
            .filter(|s| s.connector != main.connector && self.screens.contains(&s.connector))
            .collect();
        others.sort_by_key(|s| (!s.enabled, s.x));
        let mut x = 0;
        let mut targets = Vec::new();
        for (priority, screen) in (1..).zip(std::iter::once(main).chain(others)) {
            let mode = if priority == 1 {
                screen.pick_mode(self.mode)
            } else {
                screen.mode.or_else(|| screen.auto_mode())
            };
            targets.push(ScreenTarget {
                connector: screen.connector.clone(),
                mode,
                x,
                y: 0,
                priority,
            });
            x += mode.map_or(0, |m| logical_width(screen, m));
        }
        Some(targets)
    }
}

/// Width taken by a screen on the desktop, after rotation and scaling.
fn logical_width(screen: &Screen, mode: ScreenMode) -> i32 {
    let pixels = if screen.portrait {
        mode.height
    } else {
        mode.width
    };
    let scale = if screen.scale > 0.0 {
        screen.scale
    } else {
        1.0
    };
    // Screen sizes are far below i32::MAX.
    #[allow(clippy::cast_possible_truncation)]
    let width = (f64::from(pixels) / scale).ceil() as i32;
    width
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
