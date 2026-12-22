//! Description of a store-less game sent next to its files (`games/.lico-info/<id>.info` on the
//! NAS): id, title, the folder it came from and its launch attributes, so it can be added back
//! on a reinstalled PC with paths moved to the new folder. Plain `key=value` lines.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lico_core::model::{Game, GameId, SourceId};

const HEADER: &str = "lico-game 1";

/// A store-less game as described on the NAS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameInfo {
    pub id: GameId,
    pub title: String,
    /// Folder the files were sent from.
    pub folder: PathBuf,
    pub attributes: BTreeMap<String, String>,
}

/// Values are single lines.
fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

impl GameInfo {
    /// Description of `game` whose files are in `folder`.
    pub fn of(game: &Game, folder: &Path) -> Self {
        Self {
            id: game.id.clone(),
            title: game.title.clone(),
            folder: folder.to_owned(),
            attributes: game.attributes.clone(),
        }
    }

    pub fn render(&self) -> String {
        let mut text = format!(
            "{HEADER}\nid={}\ntitle={}\nfolder={}\n",
            self.id,
            one_line(&self.title),
            one_line(&self.folder.to_string_lossy())
        );
        for (k, v) in &self.attributes {
            text.push_str(&format!("attr.{}={}\n", one_line(k), one_line(v)));
        }
        text
    }

    /// Reads a description (`None` if it is not one or not a store-less game).
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let (mut id, mut title, mut folder) = (None, None, None);
        let mut attributes = BTreeMap::new();
        for line in lines {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key {
                "id" => id = GameId::parse(value),
                "title" => title = Some(value.to_owned()),
                "folder" => folder = Some(PathBuf::from(value)),
                _ => {
                    if let Some(attr) = key.strip_prefix("attr.") {
                        attributes.insert(attr.to_owned(), value.to_owned());
                    }
                }
            }
        }
        let id = id.filter(|id| id.source() == SourceId::NATIVE)?;
        Some(Self {
            id,
            title: title?,
            folder: folder?,
            attributes,
        })
    }

    /// The game to add once its files are in `folder`: attribute paths inside the old folder
    /// are moved to the new one.
    pub fn game_in(&self, folder: &Path) -> Game {
        let old = self.folder.to_string_lossy().into_owned();
        let new = folder.to_string_lossy().into_owned();
        let external = self
            .id
            .as_str()
            .split_once(':')
            .map_or(self.id.as_str(), |(_, e)| e);
        let mut game = Game::new(SourceId::NATIVE, external, &self.title);
        game.installed = true;
        game.attributes = self
            .attributes
            .iter()
            .map(|(k, v)| {
                let moved = match v.strip_prefix(&old) {
                    Some(rest) if !old.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
                        format!("{new}{rest}")
                    }
                    _ => v.clone(),
                };
                (k.clone(), moved)
            })
            .collect();
        game.install_dir = game
            .attribute("command")
            .and_then(|c| Path::new(c).parent())
            .filter(|p| p.is_absolute())
            .map(PathBuf::from);
        game
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_moves_paths() {
        let mut game = Game::new(SourceId::NATIVE, "hollow", "Hollow\nLantern");
        game.attributes
            .insert("command".into(), "/old/games/hollow/run.sh".into());
        game.attributes
            .insert("working_dir".into(), "/old/games/hollow".into());
        game.attributes.insert("args".into(), "--fast".into());
        game.attributes
            .insert("prefix".into(), "/old/games/hollow-2/pfx".into());
        let info = GameInfo::of(&game, Path::new("/old/games/hollow"));
        let back = GameInfo::parse(&info.render()).unwrap();
        assert_eq!(back.title, "Hollow Lantern");
        assert_eq!(back.attributes, game.attributes);
        let moved = back.game_in(Path::new("/home/me/Games/hollow"));
        assert_eq!(moved.id, game.id);
        assert_eq!(
            moved.attribute("command"),
            Some("/home/me/Games/hollow/run.sh")
        );
        assert_eq!(
            moved.attribute("working_dir"),
            Some("/home/me/Games/hollow")
        );
        assert_eq!(moved.attribute("args"), Some("--fast"));
        assert_eq!(
            moved.attribute("prefix"),
            Some("/old/games/hollow-2/pfx"),
            "not inside"
        );
        assert_eq!(
            moved.install_dir,
            Some(PathBuf::from("/home/me/Games/hollow"))
        );
        assert_eq!(
            GameInfo::parse("lico-game 1\nid=steam:1\ntitle=x\nfolder=/a\n"),
            None
        );
    }
}
