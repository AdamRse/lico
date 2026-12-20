//! Integration tests of `config.toml` on a real (temporary) filesystem.
#![allow(clippy::unwrap_used)] // test helpers outside #[test] functions

use storage::Paths;
use storage::config::{self, Config, DEFAULT_CONFIG_TOML, StartMode};

fn temp_paths() -> (tempfile::TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    (dir, paths)
}

#[test]
fn missing_file_is_created_with_comments() {
    let (_dir, paths) = temp_paths();
    let loaded = config::load_or_init(&paths.config_file());
    assert!(loaded.issues.is_empty());
    assert_eq!(loaded.config, Config::default());
    let written = std::fs::read_to_string(paths.config_file()).unwrap();
    assert_eq!(written, DEFAULT_CONFIG_TOML);
}

#[test]
fn saved_config_is_loaded_back() {
    let (_dir, paths) = temp_paths();
    let mut cfg = Config::default();
    cfg.general.start_mode = StartMode::Console;
    config::save(&cfg, &paths.config_file()).unwrap();
    let loaded = config::load_or_init(&paths.config_file());
    assert!(loaded.issues.is_empty());
    assert_eq!(loaded.config, cfg);
}

#[test]
fn unreadable_file_gives_defaults_and_an_issue() {
    let (_dir, paths) = temp_paths();
    // A directory where the file should be: reading fails, nothing is overwritten.
    std::fs::create_dir_all(paths.config_file()).unwrap();
    let loaded = config::load_or_init(&paths.config_file());
    assert_eq!(loaded.config, Config::default());
    assert_eq!(loaded.issues.len(), 1);
    assert!(paths.config_file().is_dir());
}

#[test]
fn invalid_file_is_kept_untouched() {
    let (_dir, paths) = temp_paths();
    std::fs::create_dir_all(&paths.config).unwrap();
    std::fs::write(paths.config_file(), "[general\n").unwrap();
    let loaded = config::load_or_init(&paths.config_file());
    assert_eq!(loaded.issues.len(), 1);
    assert_eq!(
        std::fs::read_to_string(paths.config_file()).unwrap(),
        "[general\n"
    );
}
