# Code map

Find where to work without exploring the code. The file lists are generated, not written here:
- `scripts/map.sh`: crates, size, purpose. `scripts/map.sh <crate>...`: files of a crate, one line each.
- Then read the header of the candidate files, then only the bodies you change.
- What a service offers: its trait in `crates/core/src/services/` (short files). Who builds it: `crates/app/src/` (one wiring file per area).

## Feature → files
| Area | Logic | Console UI | Desktop UI | Wiring (`crates/app/src/`) | Decisions |
|---|---|---|---|---|---|
| Library, labels, filters | core `model/{game,label,tag,filter}.rs`, `services/{library,labels}.rs` | `library.rs`, `state/library.rs`, `state/panel.rs` | `library/`, `labels/` | `games.rs` | `library` |
| Launching, end of game | `launchers` (`supervisor.rs`, `scope.rs`, `proton.rs`, one module per source) | `shell/launch.rs`, `state/launch.rs`, `ui/launch.slint` (loading screen) | `library/native_form.rs` | `games.rs` | `launching` |
| Proton builds of Heroic games | core `model/proton.rs` (rules), `services/proton.rs`; launchers `builds/`; storage `config/proton.rs` | `ui/launch.slint` (copy step) | `library/sheet_proton.rs`, `settings/proton.rs`, `ui/proton.slint` | `proton.rs` | `launching` |
| Adding and installing store-less games | core `model/{release,title,twin}.rs` (file names, title, already there?), `services/install.rs`; launchers `install/` (`files.rs` = what the chosen file leads to, `program.rs` = nature of a program, `setup.rs` = installers with a window, `replace.rs` = reinstalling, `job.rs`, `archive.rs`); sync `library/archive_installer.rs` | – | `library/install.rs` (form), `library/install_run.rs` (progress, result), `ui/install.slint` | `games.rs` | `launching` |
| Saving them on the NAS | core `model/backup.rs` (conflict rules), `services/backup.rs`; sync `backup/` | – | `library/backup.rs`, `ui/backup.slint` | `nas.rs` | `saves-nas` |
| Emulators, ROMs | core `model/{emulator,rom}.rs`, launchers `emulator.rs`, storage `config/emulator.rs` | – | `emulators/` | `games.rs` | `launching` |
| Gamepad support, games hidden in console | core `model/gamepad.rs`, `services/gamepad.rs`, `metadata` (`gamepad.rs`, `steam_store.rs`, `gog_store.rs`) | `library.rs`, `state/panel.rs` | `library/sheet_gamepad.rs` | `gamepad.rs`, `art.rs` | `library` |
| Artwork, game info | `metadata` | `art.rs` | `library/sheet_art.rs` | `art.rs` | `artwork` |
| Saves | `saves`, launchers `places.rs` | `state/panel.rs`, `shell/effects.rs` | `saves/` | `saves.rs` | `saves-nas` |
| NAS | `sync` (`sftp/`, `rsync/`, `library/` = install from the NAS), core `model/{nas_sync,nas_item,file_stamp,programs}.rs`; password: storage `secrets.rs` | `view.rs` (`nas_code`) | `nas/` | `nas.rs`, `askpass.rs` | `saves-nas` |
| Console ↔ desktop, help during a game (`during_game.rs`: `fullscreen.rs`, `cursor.rs`, `steam_windows/`) | `session`, `packaging/session/` | `shell/window.rs`, `shell/overlay.rs` | `settings/` | `modes.rs`, `main.rs` | `session` |
| Performance power mode in console mode | session `performance.rs` | – | `settings/mod.rs` | `main.rs` | `session` |
| Sounds and intro of console mode | core `services/sound.rs` (`Cue`), `audio` (`mixer.rs`, `sounds/`), storage `config/ambience.rs` | `shell/sounds.rs` (what is heard when), `ui/intro.slint` | – | `sound.rs` | `ui` |
| Screens and sound output in console mode | core `model/setup.rs`, `services/setup.rs`, session `setup/`, storage `config/console_setup.rs` | – | `screens/` | `setup.rs`, `modes.rs` | `session` |
| Icon at login, gamepad combo starting console mode | input `launch.rs`, session `autostart.rs`, `lock.rs`, storage `config/background.rs` | – | `settings/background.rs` | `background/` | `session` |
| Gamepad, keyboard, `--action` | `input` | `shell/mod.rs` | – | `startup.rs`, `cli.rs`, `instance.rs` | `ui` |
| Config, database | `storage` | – | `settings/` | `settings.rs`, `startup.rs` | `storage` |

UI paths are relative to `crates/ui-console/src/` and `crates/ui-desktop/src/`.

## How the UIs work
- **Both**: Rust sends codes and data, Slint turns codes into `@tr` texts. A new code = the Rust `match` + the Slint text function named in its comment.
- **Console**: `NavAction` → `State::handle` (pure, `state/`) → new state + `Effect`s → `shell/effects.rs` calls the services → `view.rs` pushes the state to `ui/console.slint`.
- **Desktop**: a section = `ui/<section>.slint` (component + global `XxxPage`: properties, callbacks) + `src/<section>/mod.rs` (`connect` binds the global with the `bind.rs` helpers) + a pure, tested `form`/`rules` file. File dialogs: `picker::pick_path`.

## Recipes
Every list ends with: tests, `scripts/i18n.sh` if a text changed, `scripts/check.sh`.

- **Setting in `config.toml`**: field + default + validation in `crates/storage/src/config/` (`sections.rs`, or the section's file), same default with its comment in `crates/storage/src/config/default_config.toml` (a test compares both), use it in the wiring file.
- **… editable in the desktop**: also `crates/ui-desktop/src/settings/store.rs` (trait), `crates/app/src/settings.rs` (impl), `crates/ui-desktop/src/settings/mod.rs`, `crates/ui-desktop/ui/settings.slint`.
- **Field in a desktop section**: property in the section's global, `show_form`/`read_form` in its `mod.rs`, validation in its `form.rs`.
- **Desktop section**: files above, then `crates/ui-desktop/ui/desktop.slint` (sidebar entry, component, `shown`), `crates/ui-desktop/src/shell.rs` (`connect`), a case in `crates/ui-desktop/src/shell_tests.rs`.
- **Console action** (menu entry, panel, dialog, effect): `state/types.rs`, the `state/` file of the screen, `shell/effects.rs`, code in `view.rs`, text in `crates/ui-console/ui/texts.slint`, case in `state/tests.rs`.
- **Console message (toast)**: code in `Texts.toast` (`crates/ui-console/ui/texts.slint`), `self.toast(code, detail)` in `shell/effects.rs`.
- **Console sound**: `scripts/import-sound.sh`, its line in `crates/audio/src/sounds.rs` (random loading sounds: nothing else to do), a `Cue` in `crates/core/src/services/sound.rs`, played in `crates/audio/src/player.rs`, sent by `crates/ui-console/src/shell/sounds.rs`. Listen: `cargo run -p audio --example cues`.
- **Navigation action** (button/key): `crates/input/src/action.rs`, default bindings in `crates/storage/src/config/input.rs` and `default_config.toml`, then `state/`.
- **Remote command** (`lico --action x`): `RemoteCommand` in `crates/input/src/action.rs`, `crates/app/src/cli.rs`, handled in both shells.
- **Game source** (store): `SourceId` const in `crates/core/src/model/game.rs`, module in `crates/launchers/src/` (`LibraryScanner` + `Launcher`), register both in `crates/app/src/games.rs`, default in `default_sources` (`crates/storage/src/config/sections.rs`), name in `crates/ui-kit/ui/sources.slint`, chip order in `crates/ui-console/src/library.rs`, save places in `crates/launchers/src/places.rs`.
- **Emulator template**: a TOML file in `crates/storage/templates/emulators/` + its line in `TEMPLATES` (`crates/storage/src/config/emulator.rs`).
- **Artwork source**: `MetadataSource` in `crates/metadata/src/`, added to the chain in `crates/app/src/art.rs`.
- **Gamepad support source**: `GamepadSource` in `crates/metadata/src/`, added to `lookup` in `crates/app/src/gamepad.rs`.
- **NAS backend**: `RemoteStorage` in `crates/sync/src/`, a name in `remote` (`crates/app/src/nas.rs`).
- **NAS request**: `NasJob`/`NasEvent` in `crates/core/src/services/nas.rs`, `crates/sync/src/worker.rs`, `crates/ui-desktop/src/nas/mod.rs`.
- **Display manager** (login screen): `Manager` in `crates/session/src/manager.rs`, its `autologin_x` in `packaging/session/lico-session-helper` (and `restore`), a case in `crates/session/tests/session_helper.rs`.
- **Desktop** (closed for the dedicated session): an entry of `DESKTOPS` in `crates/session/src/desktops.rs`.
- **Stored data**: new numbered file in `crates/storage/src/db/migrations/` + its line in `crates/storage/src/db/migrate.rs` (never edit an old one), repository trait in `crates/core/src/services/repository.rs`, impl in `crates/storage/src/db/`, mock in `crates/core/src/testing/repos.rs`.
- **Shared widget or text**: `crates/ui-kit/ui/`, exported in `crates/ui-kit/ui/lib.slint`.
