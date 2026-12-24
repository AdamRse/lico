//! Store-less games ("native" source): how their launch settings are stored in
//! `Game::attributes` (`NativeGame`), the runner kinds (Linux, Wine, Proton) and the parsing of
//! the argument / environment fields typed by the user (shell-like quoting, never run by a shell).

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::Game;

/// Attribute keys of a native game.
pub mod attr {
    pub const COMMAND: &str = "command";
    pub const ARGS: &str = "args";
    pub const ENV: &str = "env";
    pub const WORKING_DIR: &str = "working_dir";
    pub const RUNNER: &str = "runner";
    pub const RUNNER_PATH: &str = "runner_path";
    pub const PREFIX: &str = "prefix";
    /// gog.com product id, for the games lico installed from GOG's offline installers.
    pub const GOG_ID: &str = "gog_id";
    /// Archive of the NAS the game was installed from (file name), its size and date (seconds
    /// since 1970): tells when the NAS has a newer one.
    pub const NAS_ARCHIVE: &str = "nas_archive";
    pub const NAS_SIZE: &str = "nas_size";
    pub const NAS_DATE: &str = "nas_date";
    /// Folder an archive was unpacked in, or another installer filled (the program may be deeper).
    pub const NAS_FOLDER: &str = "nas_folder";
    /// Set when the game was added where it was: its folder is not lico's to replace.
    pub const IN_PLACE: &str = "in_place";
    /// End of the last installation (seconds since 1970): what changed since is the player's.
    pub const INSTALLED_AT: &str = "installed_at";
}

/// What runs the game's executable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RunnerKind {
    /// Linux executable or script, started directly.
    #[default]
    Native,
    /// Windows game through Wine.
    Wine,
    /// Windows game through a Proton build (Valve, GE...), outside Steam.
    Proton,
}

impl RunnerKind {
    /// Name stored in the attributes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Wine => "wine",
            Self::Proton => "proton",
        }
    }

    /// Parses a stored name; unknown names are `None`.
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Native, Self::Wine, Self::Proton]
            .into_iter()
            .find(|k| k.as_str() == name)
    }
}

/// A Wine or Proton build found on the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedRunner {
    pub kind: RunnerKind,
    /// Display name (`Wine (system)`, `GE-Proton10-34`...).
    pub name: String,
    /// `wine` binary or `proton` script.
    pub path: PathBuf,
}

/// Launch settings of a store-less game, as typed by the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeGame {
    /// Executable (Linux binary/script or Windows `.exe`).
    pub command: String,
    /// Arguments, shell-like quoting (`-w "My Save"`).
    pub args: String,
    /// `KEY=VALUE` pairs separated by spaces, shell-like quoting.
    pub env: String,
    pub working_dir: Option<String>,
    pub runner: RunnerKind,
    /// `wine` binary or `proton` script; `None` = system `wine` (Proton needs one).
    pub runner_path: Option<String>,
    /// Wine/Proton prefix; `None` = lico's default folder for this game.
    pub prefix: Option<String>,
}

impl NativeGame {
    /// Reads the settings from a game's attributes (missing keys keep defaults).
    pub fn from_game(game: &Game) -> Self {
        let text = |key| game.attribute(key).unwrap_or_default().to_owned();
        let opt = |key| {
            game.attribute(key)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        Self {
            command: text(attr::COMMAND),
            args: text(attr::ARGS),
            env: text(attr::ENV),
            working_dir: opt(attr::WORKING_DIR),
            runner: game
                .attribute(attr::RUNNER)
                .and_then(RunnerKind::parse)
                .unwrap_or_default(),
            runner_path: opt(attr::RUNNER_PATH),
            prefix: opt(attr::PREFIX),
        }
    }

    /// Writes the settings into `game.attributes` (empty values are removed).
    pub fn apply_to(&self, game: &mut Game) {
        let set = |game: &mut Game, key: &str, value: Option<&str>| match value
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            Some(v) => {
                game.attributes.insert(key.to_owned(), v.to_owned());
            }
            None => {
                game.attributes.remove(key);
            }
        };
        set(game, attr::COMMAND, Some(&self.command));
        set(game, attr::ARGS, Some(&self.args));
        set(game, attr::ENV, Some(&self.env));
        set(game, attr::WORKING_DIR, self.working_dir.as_deref());
        set(game, attr::RUNNER, Some(self.runner.as_str()));
        set(game, attr::RUNNER_PATH, self.runner_path.as_deref());
        set(game, attr::PREFIX, self.prefix.as_deref());
    }

    /// Arguments split into a list.
    pub fn arg_list(&self) -> Result<Vec<String>, String> {
        split_args(&self.args)
    }

    /// Environment variables as a map.
    pub fn env_map(&self) -> Result<BTreeMap<String, String>, String> {
        parse_env(&self.env)
    }
}

/// Splits like a shell: spaces separate, quotes group, backslash escapes (no expansion).
pub fn split_args(text: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"') | None, '\\') => {
                current.push(chars.next().ok_or("ends with a lone `\\`")?);
                in_word = true;
            }
            (Some(_), c) => current.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                in_word = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_word {
                    args.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            (None, c) => {
                current.push(c);
                in_word = true;
            }
        }
    }
    if let Some(q) = quote {
        return Err(format!("missing closing {q}"));
    }
    if in_word {
        args.push(current);
    }
    Ok(args)
}

/// Inverse of `split_args`: one line where each item stays one argument (quoted if needed).
pub fn join_args<S: AsRef<str>>(args: &[S]) -> String {
    let quote = |arg: &str| {
        let plain = !arg.is_empty()
            && !arg
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
        if plain {
            arg.to_owned()
        } else if !arg.contains('\'') {
            format!("'{arg}'")
        } else {
            format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\""))
        }
    };
    args.iter()
        .map(|a| quote(a.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parses `KEY=VALUE KEY2="a b"` into a map; keys must be non-empty without spaces.
pub fn parse_env(text: &str) -> Result<BTreeMap<String, String>, String> {
    split_args(text)?
        .into_iter()
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) if !k.is_empty() => Ok((k.to_owned(), v.to_owned())),
            _ => Err(format!("`{pair}` is not KEY=VALUE")),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceId;

    #[test]
    fn splits_like_a_shell() {
        assert_eq!(
            split_args(r#" -w  "My Save" 'a b' c\ d "x\"y" "#).unwrap(),
            vec!["-w", "My Save", "a b", "c d", "x\"y"]
        );
        assert_eq!(split_args("").unwrap(), Vec::<String>::new());
        assert_eq!(split_args(r#""""#).unwrap(), vec![""]);
        assert!(split_args("\"open").is_err());
    }

    #[test]
    fn join_args_round_trips() {
        let cases: [&[&str]; 4] = [
            &["-L", "{core}", "{rom}"],
            &["a b", "", "it's", "say \"hi\" \\ now"],
            &["--name=x y"],
            &[],
        ];
        for args in cases {
            let line = join_args(args);
            assert_eq!(split_args(&line).unwrap(), args, "{line}");
        }
        assert_eq!(join_args(&["-f", "a b"]), "-f 'a b'");
    }

    #[test]
    fn parses_env_pairs() {
        let env = parse_env(r#"DXVK_HUD=fps WINEDLLOVERRIDES="d3d9=n,b" EMPTY="#).unwrap();
        assert_eq!(env["DXVK_HUD"], "fps");
        assert_eq!(env["WINEDLLOVERRIDES"], "d3d9=n,b");
        assert_eq!(env["EMPTY"], "");
        assert!(parse_env("NOVALUE").is_err());
        assert!(parse_env("=x").is_err());
    }

    #[test]
    fn round_trips_through_attributes() {
        let native = NativeGame {
            command: "/games/x/game.exe".into(),
            args: "-windowed".into(),
            env: String::new(),
            working_dir: Some(" ".into()),
            runner: RunnerKind::Proton,
            runner_path: Some("/proton/proton".into()),
            prefix: None,
        };
        let mut game = Game::new(SourceId::NATIVE, "x", "X");
        game.attributes.insert(attr::PREFIX.into(), "/old".into());
        native.apply_to(&mut game);
        assert!(!game.attributes.contains_key(attr::ENV));
        assert!(!game.attributes.contains_key(attr::WORKING_DIR));
        assert!(!game.attributes.contains_key(attr::PREFIX));
        let read = NativeGame::from_game(&game);
        assert_eq!(read.working_dir, None);
        assert_eq!(
            NativeGame {
                working_dir: None,
                ..native
            },
            read
        );
    }

    #[test]
    fn unknown_runner_falls_back_to_native() {
        let mut game = Game::new(SourceId::NATIVE, "x", "X");
        game.attributes.insert(attr::RUNNER.into(), "dosbox".into());
        assert_eq!(NativeGame::from_game(&game).runner, RunnerKind::Native);
        assert_eq!(RunnerKind::parse("wine"), Some(RunnerKind::Wine));
    }
}
