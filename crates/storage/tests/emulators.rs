//! Integration tests of emulator profile files on a real (temporary) filesystem.
#![allow(clippy::unwrap_used)] // test helpers outside #[test] functions

use std::path::Path;

use storage::config::{EXAMPLE_PROFILE_TOML, load_or_init_profiles};

const VALID: &str = "name = \"PS1\"\nextensions = [\"cue\"]\n[command]\nprogram = \"duckstation\"\nargs = [\"{rom}\"]\n";

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

#[test]
fn new_folder_gets_the_disabled_example_once() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("emulators");
    let loaded = load_or_init_profiles(&dir);
    assert!(loaded.issues.is_empty());
    assert_eq!(loaded.profiles.len(), 1);
    assert_eq!(loaded.profiles[0].id, "retroarch-snes");
    assert!(!loaded.profiles[0].enabled);
    assert_eq!(
        std::fs::read_to_string(dir.join("retroarch-snes.toml")).unwrap(),
        EXAMPLE_PROFILE_TOML
    );

    std::fs::remove_file(dir.join("retroarch-snes.toml")).unwrap();
    assert!(load_or_init_profiles(&dir).profiles.is_empty());
}

#[test]
fn broken_files_are_skipped_others_kept_and_sorted() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    write(dir, "zz-ps1.toml", VALID);
    write(dir, "aa-ps1.toml", VALID);
    write(dir, "syntax.toml", "name = ");
    write(dir, "unknown-key.toml", &format!("colour = 1\n{VALID}"));
    write(dir, "notes.txt", "not a profile");
    let loaded = load_or_init_profiles(dir);
    let ids: Vec<_> = loaded.profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["aa-ps1", "zz-ps1"]);
    let bad: Vec<_> = loaded
        .issues
        .iter()
        .map(|i| i.file.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(bad, vec!["syntax.toml", "unknown-key.toml"]);
}
