//! Description file of a save version (`<archive>.info`, next to the archive): everything the
//! database knows about it, so a versions folder copied back from the NAS (reinstalled PC) can
//! be imported. Plain `key=value` lines; unknown keys are ignored (newer lico).

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use lico_core::model::{GameId, SaveVersion, VersionReason};

/// File name suffix of a description.
pub const SUFFIX: &str = ".info";
/// First line of a description.
const HEADER: &str = "lico-save-version 1";

/// Description path of an archive.
pub fn path_of(archive: &Path) -> PathBuf {
    let mut name = archive.as_os_str().to_owned();
    name.push(SUFFIX);
    PathBuf::from(name)
}

/// Text of the description of `v`.
pub fn render(v: &SaveVersion) -> String {
    let millis = v
        .created_at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let mut text = format!(
        "{HEADER}\ngame={}\ncreated_ms={millis}\nreason={}\nfile={}\nsize={}\nfingerprint={}\n",
        v.game,
        v.reason.as_str(),
        v.file,
        v.size,
        v.fingerprint
    );
    for l in &v.locations {
        text.push_str("location=");
        text.push_str(&l.to_string_lossy());
        text.push('\n');
    }
    text
}

/// Reads a description (`None` if it is not one or is incomplete). The id is 0.
pub fn parse(text: &str) -> Option<SaveVersion> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let (mut game, mut created, mut reason, mut file) = (None, None, None, None);
    let (mut size, mut fingerprint, mut locations) = (0, String::new(), Vec::new());
    for line in lines {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "game" => game = GameId::parse(value),
            "created_ms" => created = value.parse::<u64>().ok(),
            "reason" => reason = Some(VersionReason::parse(value)),
            "file" => file = Some(value.to_owned()),
            "size" => size = value.parse().unwrap_or(0),
            "fingerprint" => fingerprint = value.to_owned(),
            "location" => locations.push(PathBuf::from(value)),
            _ => {}
        }
    }
    Some(SaveVersion {
        id: 0,
        game: game?,
        created_at: UNIX_EPOCH + Duration::from_millis(created?),
        reason: reason?,
        file: file?,
        size,
        fingerprint,
        locations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_other_files() {
        let v = SaveVersion {
            id: 7,
            game: GameId::parse("native:my-game").unwrap(),
            created_at: UNIX_EPOCH + Duration::from_millis(1_766_400_000_123),
            reason: VersionReason::AfterGame,
            file: "1766400000123-after-game.tar.gz".into(),
            size: 42,
            fingerprint: "abc".into(),
            locations: vec!["/home/me/a b".into(), "/x=y".into()],
        };
        let back = parse(&render(&v)).unwrap();
        assert_eq!(back, SaveVersion { id: 0, ..v });
        assert_eq!(parse("hello"), None);
        assert_eq!(parse("lico-save-version 1\ngame=native:x\n"), None);
        assert_eq!(
            path_of(Path::new("/v/1-manual.tar.gz")),
            Path::new("/v/1-manual.tar.gz.info")
        );
    }
}
