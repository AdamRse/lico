//! Store-less game editor logic: runner choices (Linux, detected Wine/Proton builds, manual
//! Wine/Proton path), form <-> `Game` conversion, validation and new game ids.
//! Pure: the shell feeds it detected runners and existing ids.

use std::path::{Path, PathBuf};

use lico_core::model::programs::is_windows;
use lico_core::model::{DetectedRunner, Game, GameId, NativeGame, RunnerKind, SourceId, text};

/// One entry of the "Run with" choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunnerChoice {
    /// Linux executable.
    Native,
    /// A detected Wine/Proton build.
    Detected(DetectedRunner),
    /// Wine or Proton whose path the user types or picks.
    Manual(RunnerKind),
}

impl RunnerChoice {
    fn kind(&self) -> RunnerKind {
        match self {
            Self::Native => RunnerKind::Native,
            Self::Detected(r) => r.kind,
            Self::Manual(kind) => *kind,
        }
    }
}

/// Choices in display order: Linux, detected builds, then manual Wine and Proton.
pub fn runner_choices(detected: &[DetectedRunner]) -> Vec<RunnerChoice> {
    std::iter::once(RunnerChoice::Native)
        .chain(detected.iter().cloned().map(RunnerChoice::Detected))
        .chain([
            RunnerChoice::Manual(RunnerKind::Wine),
            RunnerChoice::Manual(RunnerKind::Proton),
        ])
        .collect()
}

/// Editor fields, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeForm {
    pub title: String,
    pub command: String,
    pub args: String,
    pub env: String,
    pub working_dir: String,
    pub prefix: String,
    /// Index in `runner_choices`.
    pub runner: usize,
    /// Path for a manual runner choice.
    pub runner_path: String,
}

/// Why the form cannot be saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormError {
    NoTitle,
    NoCommand,
    NoRunnerPath,
    BadArgs(String),
    BadEnv(String),
}

impl NativeForm {
    /// Fields for a new game started by `program`: a Windows one runs with the first build found.
    pub fn for_program(program: &Path, choices: &[RunnerChoice]) -> Self {
        let windows = is_windows(program);
        let runner = choices.iter().position(|c| match c {
            RunnerChoice::Native => !windows,
            _ => windows,
        });
        let name = program.file_stem().unwrap_or_default();
        Self {
            title: name.to_string_lossy().into_owned(),
            command: program.to_string_lossy().into_owned(),
            runner: runner.unwrap_or(0),
            ..Self::default()
        }
    }

    /// Fields of an existing game; its runner is matched against `choices`.
    pub fn from_game(game: &Game, choices: &[RunnerChoice]) -> Self {
        let native = NativeGame::from_game(game);
        let path = native.runner_path.clone().unwrap_or_default();
        let detected = choices.iter().position(|c| match c {
            RunnerChoice::Detected(r) => {
                r.kind == native.runner
                    && (r.path.to_string_lossy() == path
                        || (path.is_empty() && native.runner == RunnerKind::Wine))
            }
            _ => false,
        });
        let runner = match native.runner {
            RunnerKind::Native => Some(0),
            _ => detected.or_else(|| {
                choices
                    .iter()
                    .position(|c| *c == RunnerChoice::Manual(native.runner))
            }),
        };
        let manual = runner
            .and_then(|i| choices.get(i))
            .is_some_and(|c| matches!(c, RunnerChoice::Manual(_)));
        Self {
            title: game.title.clone(),
            command: native.command,
            args: native.args,
            env: native.env,
            working_dir: native.working_dir.unwrap_or_default(),
            prefix: native.prefix.unwrap_or_default(),
            runner: runner.unwrap_or(0),
            runner_path: if manual { path } else { String::new() },
        }
    }

    /// Whether the chosen runner needs a typed path.
    pub fn needs_runner_path(&self, choices: &[RunnerChoice]) -> bool {
        matches!(choices.get(self.runner), Some(RunnerChoice::Manual(_)))
    }

    /// Whether the chosen runner uses a Wine prefix.
    pub fn uses_prefix(&self, choices: &[RunnerChoice]) -> bool {
        choices
            .get(self.runner)
            .is_some_and(|c| c.kind() != RunnerKind::Native)
    }

    /// Builds the game to store. `existing`: the edited game (keeps its id, labels, other
    /// attributes); `None` creates one with an id not in `taken`.
    pub fn to_game(
        &self,
        existing: Option<&Game>,
        choices: &[RunnerChoice],
        taken: &[GameId],
    ) -> Result<Game, FormError> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err(FormError::NoTitle);
        }
        if self.command.trim().is_empty() {
            return Err(FormError::NoCommand);
        }
        let choice = choices.get(self.runner).unwrap_or(&RunnerChoice::Native);
        let runner_path = match choice {
            RunnerChoice::Native => None,
            RunnerChoice::Detected(r) => Some(r.path.to_string_lossy().into_owned()),
            RunnerChoice::Manual(_) => {
                let path = self.runner_path.trim();
                if path.is_empty() {
                    return Err(FormError::NoRunnerPath);
                }
                Some(path.to_owned())
            }
        };
        let native = NativeGame {
            command: self.command.trim().to_owned(),
            args: self.args.trim().to_owned(),
            env: self.env.trim().to_owned(),
            working_dir: Some(self.working_dir.clone()),
            runner: choice.kind(),
            runner_path,
            prefix: self.uses_prefix(choices).then(|| self.prefix.clone()),
        };
        native.arg_list().map_err(FormError::BadArgs)?;
        native.env_map().map_err(FormError::BadEnv)?;
        let mut game = match existing {
            Some(g) => g.clone(),
            None => Game::new(SourceId::NATIVE, new_id(title, taken), title),
        };
        game.title = title.to_owned();
        game.installed = true;
        let command = PathBuf::from(&native.command);
        // The executable may be deep in the game's folder (games installed by lico).
        let kept = game.install_dir.take().filter(|d| command.starts_with(d));
        game.install_dir = kept.or_else(|| {
            command
                .parent()
                .filter(|p| p.is_absolute())
                .map(PathBuf::from)
        });
        native.apply_to(&mut game);
        Ok(game)
    }
}

/// Readable, stable id from the title (`hollow-lantern`, then `hollow-lantern-2`...).
pub fn new_id(title: &str, taken: &[GameId]) -> String {
    let slug = text::slug(title);
    let base = if slug.is_empty() { "game" } else { &slug };
    text::unique_id(base, |id| {
        !taken.contains(&GameId::new(&SourceId::NATIVE, id))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::native::attr;

    fn detected() -> Vec<DetectedRunner> {
        vec![
            DetectedRunner {
                kind: RunnerKind::Wine,
                name: "Wine".into(),
                path: "/usr/bin/wine".into(),
            },
            DetectedRunner {
                kind: RunnerKind::Proton,
                name: "GE-Proton10-34".into(),
                path: "/c/GE-Proton10-34/proton".into(),
            },
        ]
    }

    fn form(runner: usize) -> NativeForm {
        NativeForm {
            title: "  Hollow Lantern ".into(),
            command: "/games/hl/hl.exe".into(),
            args: "-windowed".into(),
            runner,
            ..NativeForm::default()
        }
    }

    #[test]
    fn choices_order() {
        let c = runner_choices(&detected());
        assert_eq!(c.len(), 5);
        assert_eq!(c[0], RunnerChoice::Native);
        assert_eq!(c[4], RunnerChoice::Manual(RunnerKind::Proton));
    }

    #[test]
    fn new_native_game() {
        let c = runner_choices(&[]);
        let game = form(0).to_game(None, &c, &[]).unwrap();
        assert_eq!(game.id.as_str(), "native:hollow-lantern");
        assert_eq!(game.title, "Hollow Lantern");
        assert_eq!(game.install_dir, Some(PathBuf::from("/games/hl")));
        assert_eq!(game.attribute(attr::RUNNER), Some("native"));
        assert_eq!(game.attribute(attr::RUNNER_PATH), None);
        assert_eq!(game.attribute(attr::PREFIX), None);
    }

    #[test]
    fn detected_proton_round_trips() {
        let c = runner_choices(&detected());
        let mut f = form(2);
        f.prefix = "/pfx".into();
        let game = f.to_game(None, &c, &[]).unwrap();
        assert_eq!(
            game.attribute(attr::RUNNER_PATH),
            Some("/c/GE-Proton10-34/proton")
        );
        assert_eq!(game.attribute(attr::PREFIX), Some("/pfx"));
        let back = NativeForm::from_game(&game, &c);
        assert_eq!(back.runner, 2);
        assert_eq!(back.runner_path, "");
        assert_eq!(back.title, "Hollow Lantern");
    }

    #[test]
    fn unknown_proton_path_becomes_manual() {
        let c = runner_choices(&detected());
        let mut f = form(4);
        assert!(f.needs_runner_path(&c));
        assert_eq!(f.to_game(None, &c, &[]), Err(FormError::NoRunnerPath));
        f.runner_path = "/old/Proton 8".into();
        let game = f.to_game(None, &c, &[]).unwrap();
        let back = NativeForm::from_game(&game, &c);
        assert_eq!(
            (back.runner, back.runner_path.as_str()),
            (4, "/old/Proton 8")
        );
    }

    #[test]
    fn wine_without_path_matches_detected_wine() {
        let c = runner_choices(&detected());
        let mut game = Game::new(SourceId::NATIVE, "x", "X");
        game.attributes.insert(attr::RUNNER.into(), "wine".into());
        assert_eq!(NativeForm::from_game(&game, &c).runner, 1);
        let none = runner_choices(&[]);
        assert_eq!(NativeForm::from_game(&game, &none).runner, 1, "manual Wine");
    }

    #[test]
    fn editing_keeps_id_and_other_data() {
        let c = runner_choices(&[]);
        let mut existing = Game::new(SourceId::NATIVE, "old-id", "Old");
        existing.attributes.insert("custom".into(), "kept".into());
        existing.install_dir = Some("/games".into());
        let game = form(0).to_game(Some(&existing), &c, &[]).unwrap();
        assert_eq!(game.id.as_str(), "native:old-id");
        assert_eq!(game.attribute("custom"), Some("kept"));
        assert_eq!(game.install_dir, Some(PathBuf::from("/games")));
        existing.install_dir = Some("/elsewhere".into());
        let moved = form(0).to_game(Some(&existing), &c, &[]).unwrap();
        assert_eq!(moved.install_dir, Some(PathBuf::from("/games/hl")));
        assert_eq!(game.title, "Hollow Lantern");
    }

    #[test]
    fn validation_errors() {
        let c = runner_choices(&[]);
        let mut f = form(0);
        f.title = " ".into();
        assert_eq!(f.to_game(None, &c, &[]), Err(FormError::NoTitle));
        let mut f = form(0);
        f.command.clear();
        assert_eq!(f.to_game(None, &c, &[]), Err(FormError::NoCommand));
        let mut f = form(0);
        f.args = "\"open".into();
        assert!(matches!(
            f.to_game(None, &c, &[]),
            Err(FormError::BadArgs(_))
        ));
        let mut f = form(0);
        f.env = "NOEQUAL".into();
        assert!(matches!(
            f.to_game(None, &c, &[]),
            Err(FormError::BadEnv(_))
        ));
    }

    #[test]
    fn ids_are_slugs_and_unique() {
        let taken = [
            GameId::new(&SourceId::NATIVE, "half-life"),
            GameId::new(&SourceId::NATIVE, "half-life-2"),
        ];
        assert_eq!(new_id("Half-Life", &taken), "half-life-3");
        assert_eq!(new_id("Été 2: Le Retour!", &[]), "ete-2-le-retour");
        assert_eq!(new_id("???", &[]), "game");
    }
}
