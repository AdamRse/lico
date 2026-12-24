//! The `goggame-<id>.info` files GOG's installers leave in the game's folder: which game it is and
//! what starts it (`installed`). Must not trust their paths: only files inside the folder are used.

use std::fs;
use std::path::{Component, Path, PathBuf};

use lico_core::model::native::join_args;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    game_id: String,
    #[serde(default)]
    name: String,
    root_game_id: Option<String>,
    #[serde(default)]
    play_tasks: Vec<Task>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    #[serde(default)]
    is_primary: bool,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    working_dir: String,
    #[serde(default)]
    arguments: String,
}

/// What starts a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub program: PathBuf,
    /// Quoted as `NativeGame::args` wants them.
    pub args: String,
    pub working_dir: Option<PathBuf>,
}

/// What a folder holds, once the installers have run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    Game {
        /// gog.com product id.
        id: String,
        title: String,
        start: Option<Start>,
    },
    /// Add-ons without their game.
    AddonOnly,
    /// No GOG information.
    Unknown,
}

/// Reads the information files of `dir`.
pub fn installed(dir: &Path) -> Installed {
    let mut infos: Vec<Info> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("goggame-") && name.ends_with(".info")
        })
        .filter_map(|e| {
            let text = fs::read_to_string(e.path()).ok()?;
            serde_json::from_str(text.trim_start_matches('\u{feff}'))
                .inspect_err(|err| tracing::warn!(file = %e.path().display(), %err, "unreadable"))
                .ok()
        })
        .collect();
    if infos.is_empty() {
        return Installed::Unknown;
    }
    infos.retain(|i| {
        i.root_game_id
            .as_ref()
            .is_none_or(|root| *root == i.game_id)
    });
    infos.sort_by(|a, b| a.game_id.cmp(&b.game_id));
    let started = infos.iter().find_map(|i| Some((i, i.start(dir)?)));
    match (started, infos.first()) {
        (Some((info, start)), _) => Installed::Game {
            id: info.game_id.clone(),
            title: info.name.clone(),
            start: Some(start),
        },
        (None, Some(info)) => Installed::Game {
            id: info.game_id.clone(),
            title: info.name.clone(),
            start: None,
        },
        (None, None) => Installed::AddonOnly,
    }
}

impl Info {
    fn start(&self, dir: &Path) -> Option<Start> {
        let files = || self.play_tasks.iter().filter(|t| t.kind == "FileTask");
        let mut tasks = files()
            .filter(|t| t.is_primary)
            .chain(files().filter(|t| !t.is_primary));
        tasks.find_map(|task| {
            Some(Start {
                program: inside(dir, &task.path).filter(|p| p.is_file())?,
                args: join_args(&split_windows(&task.arguments)),
                working_dir: Some(task.working_dir.as_str())
                    .filter(|d| !d.is_empty())
                    .and_then(|d| inside(dir, d))
                    .filter(|d| d.is_dir()),
            })
        })
    }
}

/// The file `path` (Windows writing: `\`, any letter case) of `dir`; `None` if it does not
/// exist or is outside.
fn inside(dir: &Path, path: &str) -> Option<PathBuf> {
    let path = path.replace('\\', "/");
    let mut found = dir.to_owned();
    for part in Path::new(&path).components() {
        let name = match part {
            Component::Normal(name) => name,
            Component::CurDir => continue,
            _ => return None,
        };
        let exact = found.join(name);
        found = if exact.exists() {
            exact
        } else {
            fs::read_dir(&found)
                .ok()?
                .flatten()
                .find(|e| {
                    e.file_name().to_string_lossy().to_lowercase()
                        == name.to_string_lossy().to_lowercase()
                })?
                .path()
        };
    }
    Some(found)
}

/// Splits arguments like Windows programs do: `\` is an ordinary character.
fn split_windows(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            current.get_or_insert_default();
        } else if c.is_whitespace() && !quoted {
            args.extend(current.take());
        } else {
            current.get_or_insert_default().push(c);
        }
    }
    args.extend(current);
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use lico_core::model::native::split_args;

    fn write(dir: &Path, file: &str, text: &str) {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn finds_the_game_among_its_addons() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(installed(dir), Installed::Unknown);
        write(
            dir,
            "goggame-1.info",
            r#"{"gameId": "1", "rootGameId": "9", "playTasks": []}"#,
        );
        assert_eq!(installed(dir), Installed::AddonOnly);
        write(
            dir,
            "goggame-9.info",
            r#"{"gameId": "9", "rootGameId": "9", "playTasks": [
                {"type": "URLTask", "link": "http://x"},
                {"type": "FileTask", "path": "tool.exe"},
                {"type": "FileTask", "isPrimary": true, "path": "Bin\\win64/Game.exe",
                 "workingDir": "bin", "arguments": "-conf \"..\\my dos.conf\" -x"}]}"#,
        );
        write(dir, "tool.exe", "");
        write(dir, "bin/Win64/game.exe", "");
        let Installed::Game { id, start, .. } = installed(dir) else {
            panic!("no game");
        };
        let start = start.unwrap();
        assert_eq!(id, "9");
        assert_eq!(start.program, dir.join("bin/Win64/game.exe"));
        assert_eq!(start.working_dir, Some(dir.join("bin")));
        assert_eq!(
            split_args(&start.args).unwrap(),
            ["-conf", "..\\my dos.conf", "-x"]
        );
    }

    #[test]
    fn refuses_programs_outside_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "evil.exe", "");
        let dir = tmp.path().join("game");
        write(
            &dir,
            "goggame-9.info",
            "\u{feff}{\"gameId\": \"9\", \"playTasks\": [
                {\"type\": \"FileTask\", \"isPrimary\": true, \"path\": \"../evil.exe\"},
                {\"type\": \"FileTask\", \"path\": \"/bin/sh\"},
                {\"type\": \"FileTask\", \"path\": \"gone.exe\"}]}",
        );
        assert_eq!(
            installed(&dir),
            Installed::Game {
                id: "9".into(),
                title: String::new(),
                start: None
            }
        );
    }
}
