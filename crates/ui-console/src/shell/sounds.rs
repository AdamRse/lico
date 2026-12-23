//! What is heard in the console: compares the state before and after (`Focus` for the buttons,
//! `Scene` for the intro and the loading screen) and sends the matching `Cue`. The sounds themselves: crate `audio`.

use lico_core::services::Cue;

use super::Shell;
use crate::state::{PanelKind, Screen, State, Zone};

/// Where the user is, and what is focused there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Focus {
    /// Screen, then what is open over it: panel, menu, dialog.
    place: (Screen, Option<PanelKind>, bool, bool),
    library: (Zone, usize, usize),
    panel: usize,
    menu: usize,
    confirm: bool,
    dedicated_session: bool,
}

impl Focus {
    pub(super) fn of(state: &State) -> Self {
        Self {
            place: (
                state.screen(),
                state.panel.map(|p| p.kind),
                state.menu.is_some(),
                state.dialog.is_some(),
            ),
            library: (state.zone, state.index, state.library.active_filter),
            panel: state.panel.map_or(0, |p| p.index),
            menu: state.menu.as_ref().map_or(0, |m| m.index),
            confirm: state.dialog.is_some_and(|d| d.confirm_focused),
            dedicated_session: state.dedicated_session,
        }
    }

    /// The sound of going from here to `next`: a game opened, or a move in the same place.
    pub(super) fn cue_to(&self, next: &Self) -> Option<Cue> {
        if self.place != next.place {
            let opened = self.place.0 == Screen::Library && next.place.0 == Screen::Game;
            return opened.then_some(Cue::GameSelected);
        }
        (self != next).then_some(Cue::Moved)
    }
}

/// Full-screen moments with their own sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Scene {
    intro: bool,
    loading: bool,
}

impl Scene {
    fn of(state: &State) -> Self {
        Self {
            intro: state.intro,
            loading: state.launch.is_some(),
        }
    }

    fn cues_to(self, next: Self) -> impl Iterator<Item = Cue> {
        let intro = (self.intro && !next.intro).then_some(Cue::IntroSkipped);
        let loading = (self.loading != next.loading).then_some(if next.loading {
            Cue::LoadingStarted
        } else {
            Cue::LoadingEnded
        });
        intro.into_iter().chain(loading)
    }
}

impl Shell {
    pub(super) fn cue(&self, cue: Cue) {
        if let Some(sounds) = &self.services.sounds {
            sounds.play(cue);
        }
    }

    /// Sends the cues of a scene that started or ended since the last render.
    pub(super) fn follow_scene(&self) {
        let next = Scene::of(&self.state);
        for cue in self.scene.replace(next).cues_to(next) {
            self.cue(cue);
        }
    }

    /// The intro played to its end: the last notes of its sound go on over the library.
    pub(super) fn on_intro_ended(&mut self) {
        self.state.intro = false;
        self.scene.set(Scene::of(&self.state));
        self.render(false);
    }
}

#[cfg(test)]
#[path = "sounds_tests.rs"]
mod tests;
