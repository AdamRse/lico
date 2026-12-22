//! ROM scanning on a temporary folder and launching with a recording runner.
#![allow(clippy::unwrap_used)] // test helpers outside #[test] functions

use std::path::Path;
use std::sync::Arc;

use launchers::{EmulatorLauncher, EmulatorScanner};
use lico_core::model::rom::attr;
use lico_core::model::{EmulatorProfile, Game, ProfileCommand, SourceId};
use lico_core::services::{Launcher, LibraryScanner};
use lico_core::testing::{MemoryProfiles, RecordingRunner};

fn profile(id: &str, platform: &str, roms: &str, ext: &[&str]) -> EmulatorProfile {
    EmulatorProfile {
        id: id.into(),
        name: id.into(),
        platform: platform.into(),
        enabled: true,
        extensions: ext.iter().map(|e| (*e).to_owned()).collect(),
        roms_dir: Some(roms.into()),
        command: ProfileCommand {
            program: format!("{id}-bin"),
            args: vec!["{rom}".into()],
            ..ProfileCommand::default()
        },
        vars: Default::default(),
        save_paths: Vec::new(),
        bios_dir: None,
    }
}

fn touch(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn scans_enabled_profiles_with_subfolders_and_playlists() {
    let home = tempfile::tempdir().unwrap();
    let psx = home.path().join("Roms/psx");
    touch(&psx, "Crash (Europe).cue", "");
    touch(&psx, "Crash (Europe).bin", "");
    touch(&psx, "FF7/Final Fantasy VII (Disc 1).cue", "");
    touch(&psx, "FF7/Final Fantasy VII (Disc 2).cue", "");
    touch(
        &psx,
        "FF7/Final Fantasy VII.m3u",
        "Final Fantasy VII (Disc 1).cue\nFinal Fantasy VII (Disc 2).cue\n",
    );
    touch(&psx, ".hidden/Secret.cue", "");
    touch(&psx, "a/b/c/d/e/Too Deep.cue", "");
    let snes = home.path().join("snes");
    touch(&snes, "Mario (USA).SFC", "");

    let mut disabled = profile("off", "SNES", "~/snes", &["sfc"]);
    disabled.enabled = false;
    let profiles = MemoryProfiles::with([
        profile("duck", "PlayStation", "~/Roms/psx", &["cue", "m3u"]),
        profile("ra-psx", "PlayStation", &psx.to_string_lossy(), &["cue"]),
        profile("missing", "PlayStation", "~/nowhere", &["cue"]),
        disabled,
    ]);
    let scanner = EmulatorScanner {
        profiles: Arc::new(profiles),
        home: Some(home.path().to_path_buf()),
    };
    let games = scanner.scan().unwrap();
    let ids: Vec<&str> = games.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "emulator:playstation/Crash (Europe).cue",
            "emulator:playstation/FF7/Final Fantasy VII (Disc 1).cue",
            "emulator:playstation/FF7/Final Fantasy VII (Disc 2).cue",
            "emulator:playstation/FF7/Final Fantasy VII.m3u",
        ],
        "ra-psx has no m3u: it lists the discs itself"
    );
    let crash = &games[0];
    assert_eq!(crash.title, "Crash");
    assert_eq!(crash.attribute(attr::EMULATORS), Some("duck,ra-psx"));
    assert_eq!(games[3].title, "Final Fantasy VII");
}

#[test]
fn launches_with_the_first_enabled_emulator() {
    let home = tempfile::tempdir().unwrap();
    touch(home.path(), "psx/Game.cue", "");
    let rom = home.path().join("psx/Game.cue");
    let mut first = profile("a", "PS", "~/psx", &["cue"]);
    first.enabled = false;
    let runner = Arc::new(RecordingRunner::exiting(0));
    let launcher = EmulatorLauncher {
        runner: runner.clone(),
        profiles: Arc::new(MemoryProfiles::with([
            first,
            profile("b", "PS", "~/psx", &["cue"]),
        ])),
        home: Some(home.path().to_path_buf()),
    };
    let mut game = Game::new(SourceId::EMULATOR, "ps/Game.cue", "Game");
    game.attributes.insert(attr::EMULATORS.into(), "a,b".into());
    assert!(launcher.launch(&game).is_err(), "no ROM attribute");
    game.attributes
        .insert(attr::ROM.into(), rom.to_string_lossy().into_owned());
    launcher.launch(&game).unwrap();
    let spec = &runner.spawned()[0];
    assert_eq!(spec.program, "b-bin");
    assert_eq!(spec.args, [rom.to_string_lossy().into_owned()]);

    game.attributes.insert(attr::EMULATORS.into(), "a".into());
    assert!(launcher.launch(&game).is_err(), "only a disabled emulator");
    std::fs::remove_file(&rom).unwrap();
    game.attributes.insert(attr::EMULATORS.into(), "b".into());
    assert!(launcher.launch(&game).is_err(), "ROM deleted");
}

#[test]
fn detects_system_and_flatpak_installs() {
    use launchers::emulator::detect_install;
    use lico_core::model::Installed;
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    touch(&bin, "emu-bin", "");
    use std::os::unix::fs::PermissionsExt;
    let exe = bin.join("emu-bin");
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut p = profile("emu", "X", "~/r", &["x"]);
    p.command.program = "emu-bin".into();
    let path = Some(bin.as_os_str());
    let home_dir = Some(home.path());
    assert_eq!(detect_install(&p, path, home_dir), Installed::System);
    p.command.program = "~/bin/emu-bin".into();
    assert_eq!(detect_install(&p, None, home_dir), Installed::System);
    p.command.program = "absent".into();
    assert_eq!(detect_install(&p, path, home_dir), Installed::Missing);
    p.command.flatpak = Some("org.example.Emu".into());
    assert_eq!(detect_install(&p, path, home_dir), Installed::Missing);
    std::fs::create_dir_all(home.path().join(".local/share/flatpak/app/org.example.Emu")).unwrap();
    assert_eq!(detect_install(&p, path, home_dir), Installed::Flatpak);
}
