//! Form of the console setup: the wanted setup next to what is plugged in, and the lists shown
//! (screens, modes, sound outputs) with the choice each index stands for. Pure (no Slint).

use lico_core::model::setup::{
    ConsoleSetup, DetectedSetup, Screen, ScreenMode, SoundChoice, main_screen,
};

/// One screen of the list: plugged in, or only known from the settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub connector: String,
    pub screen: Option<Screen>,
}

/// What the section edits.
#[derive(Debug, Clone)]
pub struct SetupForm {
    pub setup: ConsoleSetup,
    pub rows: Vec<Row>,
    /// Sound choices with their label (empty for `Keep` and screens).
    pub sounds: Vec<(SoundChoice, String)>,
    /// Plug of the desktop's main screen.
    desktop_main: Option<String>,
}

impl SetupForm {
    /// `saved` as the starting point; never set up: suggests the screen left off on the desktop
    /// (a TV) alone, with its sound.
    pub fn new(saved: ConsoleSetup, found: DetectedSetup) -> Self {
        let desktop_main = main_screen(&found.screens).map(|s| s.connector.clone());
        let mut setup = saved;
        if setup.main_screen.is_empty() {
            let off = found.screens.iter().find(|s| !s.enabled);
            if let Some(plug) = off.map(|s| s.connector.clone()).or(desktop_main.clone()) {
                setup.screens = vec![plug.clone()];
                setup.sound = SoundChoice::Screen(plug.clone());
                setup.main_screen = plug;
            }
        }
        let mut rows: Vec<Row> = found
            .screens
            .into_iter()
            .map(|s| Row {
                connector: s.connector.clone(),
                screen: Some(s),
            })
            .collect();
        for plug in std::iter::once(&setup.main_screen).chain(&setup.screens) {
            if !plug.is_empty() && !rows.iter().any(|r| r.connector == *plug) {
                rows.push(Row {
                    connector: plug.clone(),
                    screen: None,
                });
            }
        }
        let mut sounds = vec![(SoundChoice::Keep, String::new())];
        sounds.extend(
            rows.iter()
                .map(|r| (SoundChoice::Screen(r.connector.clone()), String::new())),
        );
        sounds.extend(
            found
                .sounds
                .into_iter()
                .map(|s| (SoundChoice::Output(s.id), s.label)),
        );
        if !sounds.iter().any(|(choice, _)| *choice == setup.sound) {
            let label = match &setup.sound {
                SoundChoice::Output(id) => id.clone(),
                _ => String::new(),
            };
            sounds.push((setup.sound.clone(), label));
        }
        Self {
            setup,
            rows,
            sounds,
            desktop_main,
        }
    }

    /// Whether screen `row` is on in console mode.
    pub fn is_on(&self, row: &Row) -> bool {
        row.connector == self.setup.main_screen || self.setup.screens.contains(&row.connector)
    }

    pub fn is_desktop_main(&self, row: &Row) -> bool {
        self.desktop_main.as_ref() == Some(&row.connector)
    }

    /// Name of the screen on `connector` (model, else the plug).
    pub fn name(&self, connector: &str) -> String {
        self.rows
            .iter()
            .filter(|r| r.connector == connector)
            .find_map(|r| r.screen.as_ref())
            .map_or(connector, Screen::label)
            .to_owned()
    }

    pub fn main_index(&self) -> usize {
        self.rows
            .iter()
            .position(|r| r.connector == self.setup.main_screen)
            .unwrap_or(0)
    }

    fn main(&self) -> Option<&Screen> {
        self.rows.get(self.main_index())?.screen.as_ref()
    }

    /// Mode used by the automatic choice (first entry of the list).
    pub fn auto_mode(&self) -> Option<ScreenMode> {
        self.main()?.auto_mode()
    }

    /// Modes listed after "automatic", with the saved one even if it is not usually offered.
    pub fn modes(&self) -> Vec<ScreenMode> {
        let mut modes = self.main().map(Screen::choices).unwrap_or_default();
        if let Some(mode) = self.setup.mode
            && !modes.contains(&mode)
        {
            modes.push(mode);
        }
        modes
    }

    /// Index in the mode list (0 = automatic).
    pub fn mode_index(&self) -> usize {
        self.setup
            .mode
            .and_then(|mode| self.modes().iter().position(|m| *m == mode))
            .map_or(0, |i| i + 1)
    }

    pub fn sound_index(&self) -> usize {
        self.sounds
            .iter()
            .position(|(choice, _)| *choice == self.setup.sound)
            .unwrap_or(0)
    }

    pub fn toggle(&mut self, row: usize, on: bool) {
        let Some(row) = self.rows.get(row) else {
            return;
        };
        self.setup.screens.retain(|s| *s != row.connector);
        if on {
            self.setup.screens.push(row.connector.clone());
        }
    }

    /// Changes the main screen: the former one goes off, its mode no longer applies, and the
    /// sound follows if it went through it.
    pub fn set_main(&mut self, row: usize) {
        let Some(plug) = self.rows.get(row).map(|r| r.connector.clone()) else {
            return;
        };
        let former = std::mem::replace(&mut self.setup.main_screen, plug.clone());
        if former == plug {
            return;
        }
        self.setup.screens.retain(|s| *s != former && *s != plug);
        self.setup.screens.push(plug.clone());
        self.setup.mode = None;
        if self.setup.sound == SoundChoice::Screen(former) {
            self.setup.sound = SoundChoice::Screen(plug);
        }
    }

    pub fn set_mode(&mut self, index: usize) {
        self.setup.mode = index
            .checked_sub(1)
            .and_then(|i| self.modes().get(i).copied());
    }

    pub fn set_sound(&mut self, index: usize) {
        if let Some((choice, _)) = self.sounds.get(index) {
            self.setup.sound = choice.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::setup::SoundOutput;

    fn screen(connector: &str, enabled: bool, priority: u32) -> Screen {
        let modes: Vec<ScreenMode> = ["3840x2160@30", "1920x1080@60"]
            .iter()
            .filter_map(|m| ScreenMode::parse(m))
            .collect();
        Screen {
            connector: connector.into(),
            model: format!("Model {connector}"),
            enabled,
            priority,
            mode: modes.first().copied(),
            modes,
            x: 0,
            y: 0,
            scale: 1.0,
            portrait: false,
        }
    }

    fn found() -> DetectedSetup {
        DetectedSetup {
            screens: vec![
                screen("DP-2", true, 2),
                screen("HDMI-A-3", true, 1),
                screen("DP-3", false, 1),
            ],
            sounds: vec![SoundOutput {
                id: "pch".into(),
                label: "Speakers".into(),
            }],
        }
    }

    #[test]
    fn first_time_suggests_the_screen_that_is_off() {
        let form = SetupForm::new(ConsoleSetup::default(), found());
        assert_eq!(form.setup.main_screen, "DP-3");
        assert_eq!(form.setup.screens, ["DP-3"]);
        assert_eq!(form.setup.sound, SoundChoice::Screen("DP-3".into()));
        assert!(!form.setup.enabled, "only once the user asks for it");
        assert!(form.is_desktop_main(&form.rows[1]));
        assert_eq!((form.main_index(), form.sound_index()), (2, 3));
    }

    #[test]
    fn main_screen_takes_the_sound_along() {
        let mut form = SetupForm::new(ConsoleSetup::default(), found());
        form.set_mode(1);
        assert_eq!(form.setup.mode, ScreenMode::parse("3840x2160@30"));
        form.toggle(0, true);
        form.set_main(1);
        assert_eq!(form.setup.screens, ["DP-2", "HDMI-A-3"]);
        assert_eq!(form.setup.sound, SoundChoice::Screen("HDMI-A-3".into()));
        assert_eq!((form.setup.mode, form.mode_index()), (None, 0));
        form.toggle(0, false);
        assert_eq!(form.setup.screens, ["HDMI-A-3"]);
        form.set_sound(4);
        form.set_main(2);
        assert_eq!(form.setup.sound, SoundChoice::Output("pch".into()));
    }

    #[test]
    fn unplugged_choices_stay_listed() {
        let saved = ConsoleSetup {
            enabled: true,
            screens: vec!["DP-9".into()],
            main_screen: "DP-9".into(),
            mode: ScreenMode::parse("1280x720@50"),
            sound: SoundChoice::Output("usb".into()),
            full_volume: false,
        };
        let form = SetupForm::new(saved.clone(), found());
        assert_eq!(form.setup, saved);
        assert_eq!((form.main_index(), form.rows.len()), (3, 4));
        assert_eq!(form.mode_index(), 1);
        assert_eq!(form.sounds[form.sound_index()].1, "usb");
        assert_eq!(form.name("DP-9"), "DP-9");
        assert_eq!(form.name("DP-3"), "Model DP-3");
    }
}
