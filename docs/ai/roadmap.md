# Roadmap

Statuses: `TODO` · `PARTIAL` (see Handoff) · `DONE`. Do steps in order unless `Depends` allows otherwise.
Each step: `Read` = docs to read besides `workflow.md` + `conventions.md`. UI layout of each screen is decided with the user during the step (form), the charter only fixes look.

| # | Step | Status |
|---|---|---|
| 01 | Workspace skeleton | DONE |
| 02 | Quality gate and CI | DONE |
| 03 | Domain model and service traits | DONE |
| 04 | Config and XDG paths | DONE |
| 05 | SQLite storage and migrations | DONE |
| 06 | Release pipeline | PARTIAL |
| 07 | UI kit (Nocturne theme, i18n) | DONE |
| 08 | Input layer | DONE |
| 09 | Console UI shell | TODO |
| 10 | Desktop UI shell | TODO |
| 11 | Game runtime and native launcher | TODO |
| 12 | Steam | TODO |
| 13 | Heroic | TODO |
| 14 | Emulators and ROMs | TODO |
| 15 | Labels, sorting and filters | TODO |
| 16 | Artwork and metadata | TODO |
| 17 | Session abstraction and fallback mode | TODO |
| 18 | SDDM dedicated session | TODO |
| 19 | Mode switching UX | TODO |
| 20 | Save location | TODO |
| 21 | Save versioning | TODO |
| 22 | NAS backend (rsync/SSH) | TODO |
| 23 | NAS sync features | TODO |
| 24 | Packaging complete | TODO |
| 25 | Resource audit and 1.0 | TODO |

---

## Phase 1 — Foundations

### 01 — Workspace skeleton
Status: DONE · Depends: — · Read: `stack.md`
- Cargo workspace with all crates from `stack.md` (empty libs with `//!` headers), binary crate `app` producing `lico`. Shared `[workspace.package]` (version `0.1.0`, edition, license) and `[workspace.dependencies]`.
- `rust-toolchain.toml` (stable), `rustfmt.toml`, clippy config, `.gitignore`, `.editorconfig`.
- `lico` CLI (clap): `--windowed`, `--mode console|desktop`, `--log-level`. `tracing` init (env filter).
- Short `README.md` in French (what lico is, how to build/run).
- Branch: default branch is `main` (rename `master` if needed, push to `origin`).
Done when: `cargo build` and `cargo test` pass; `cargo run -p app -- --help` shows the options.
Result: workspace with 12 crates (`crates/*`, core package = `lico-core`), binary `lico` with clap CLI (`crates/app/src/cli.rs`) and tracing setup (`logging.rs`), 8 unit tests, toolchain/fmt/clippy/editor configs, French `README.md`, `LICENSE.md` (PolyForm NC). Branch `main`.

### 02 — Quality gate and CI
Status: DONE · Depends: 01 · Read: —
- `scripts/check.sh`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -q`; quiet output, non-zero exit on failure.
- GitHub Actions `ci.yml` on push/PR: system deps for Slint/gilrs (fontconfig, xkbcommon, udev…), cargo cache, runs `scripts/check.sh`.
- Optional git pre-commit hook installer `scripts/install-hooks.sh`.
Done when: CI is green on `main`.
Result: `scripts/check.sh` (prints `ok/FAIL` per tool, full output only on failure), `.github/workflows/ci.yml` (Ubuntu, apt deps for Slint/gilrs/SQLite, `Swatinem/rust-cache`), `scripts/install-hooks.sh` (pre-commit runs check.sh). CI green on `main`.

### 03 — Domain model and service traits
Status: DONE · Depends: 01 · Read: `stack.md`, `vision.md`
- In `core`: `Game`, `GameId`, `Source` (Steam/Heroic/Emulator/Native, extensible), `Label` (kind: auto/manual), `LaunchSpec`, `PlaySession`, errors.
- Traits: `Launcher`, `LibraryScanner`, `MetadataSource`, `SaveLocator`, `RemoteStorage`, `SessionBackend`, `ProcessRunner`, `Clock`. Registry pattern to plug implementations by source id.
- Mock implementations behind `#[cfg(test)]` or a `testing` feature for other crates.
Done when: traits documented, unit tests on domain rules (e.g. label rules, launch spec templating).
Result: `lico-core` has `model/` (Game, GameId `source:external_id`, open `SourceId`, LabelSet rules, CommandTemplate→LaunchSpec, PlaySession, Mode, SaveLocation + "manual wins", Metadata merge), `services/` (all 8 traits + Registry, `fetch_metadata`, `locate_saves`), `testing/` mocks (feature `testing`), `error.rs` (`CoreError`). 34 tests.

### 04 — Config and XDG paths
Status: DONE · Depends: 03 · Read: `stack.md`
- In `storage`: XDG path resolver (`config`, `data`, `cache`), overridable for tests.
- `config.toml` schema with `serde` + defaults + validation + `config_version`; sections: general (language, switch mode), input bindings, sources, emulators (profile files in `emulators/`), nas, metadata (API keys).
- Missing file → write commented default. Invalid file → clear error, keep running with defaults (logged).
Done when: round-trip and invalid-config tests pass.
Result: `storage::paths` (`Paths`: XDG resolution, `~` expansion, `Paths::under` for tests), `storage::config` (`Config` sections general/input/sources/emulators/nas/metadata, `load_or_init` writes commented `default_config.toml`, broken section → defaults + `ConfigIssue` logged, `save` atomic), emulator profiles (`emulators/*.toml`, `load_or_init_profiles`, disabled RetroArch example written once). `lico` loads both at startup (`app/src/startup.rs`); `--mode` overrides `general.start_mode`. 39 storage tests.

### 05 — SQLite storage and migrations
Status: DONE · Depends: 03, 04 · Read: `stack.md`
- rusqlite (bundled), migration runner with numbered SQL files and `user_version`; auto-run at startup; backup of DB file before migrating.
- Schema v1: games, sources, labels, game_labels, artworks, play_sessions, save_locations, settings; indexes for sorting/filtering.
- Repository implementations of `core` traits. WAL mode.
Done when: migration tests (fresh + upgrade), repository CRUD tests pass.
Result: core repository traits (`GameRepository`, `PlayHistory`, `SaveRepository`, `ArtworkRepository`, `PlayStats`; mocks `testing::MemoryRepos`). `storage::db::Database` (one `Mutex<Connection>`, WAL, foreign keys) implements them plus `SaveLocator` ("manual") and `MetadataSource` ("user" artwork); storage-only `setting`/`set_setting`, `record_scan`/`last_scan`, `prune_labels`. Migrations: `db/migrations/NNNN_*.sql` listed in `db/migrate.rs`, `user_version`, backup `lico.db.v<old>.bak` before upgrading. `lico` opens `~/.local/share/lico/lico.db` at startup. Tests: `storage/tests/db.rs`.

### 06 — Release pipeline
Status: PARTIAL · Depends: 02 · Read: `release.md`
- `scripts/release.sh` exactly as in `release.md`.
- `release.yml`: on PR merged from `release/v*` into `main` → checks, tag, build `.deb` (cargo-deb) + `.tar.gz` (binary + `install.sh`), GitHub release with assets.
- Minimal `install.sh` (install/upgrade into `/usr/local` or `~/.local`, keep user data). Session files are added in step 24.
Done when: a dry run (`release.sh` on a test version, PR merged) produces a release; document the manual test in `Result:`.
Handoff (2026-12-20):
- Done: `scripts/release.sh`, `scripts/package.sh` (builds `dist/*.deb` + `dist/*.tar.gz`, tested locally: deb content OK, `install.sh` install/upgrade/uninstall OK in a temp prefix), `packaging/install.sh`, `[package.metadata.deb]` in `crates/app/Cargo.toml`, `.github/workflows/release.yml`. Branch `release/v0.1.1` pushed by `release.sh` as the dry run (contains steps 06-08).
- Remaining: (1) the user opens and merges the PR `release/v0.1.1` → `master` on GitHub (agents have no GitHub write tool); (2) check the Release workflow run and that release `v0.1.1` has the `.deb` and `.tar.gz` (`curl -s https://api.github.com/repos/AdamRse/lico/releases/latest`); (3) `git pull` so local `main` gets the version bump; (4) set DONE with a `Result:` line (fix the workflow first if it failed).
- Notes: the GitHub default branch is `master` (local `main` tracks `origin/master`), so workflows accept both names (D015).

## Phase 2 — UI base

### 07 — UI kit (Nocturne theme, i18n)
Status: TODO · Depends: 01 · Read: `design.md`, `stack.md`
- `ui-kit`: Slint `global Theme` with every token of `design.md` (console and desktop size sets), embedded Sora + Inter fonts.
- Components: Button (primary/secondary/danger), Chip, Tab, GameCard (focus states), Panel, HintBar + HintGlyph, Toast, ConfirmDialog, focusable wrapper with focus animation.
- i18n: `@tr` everywhere, gettext setup, French catalog, extraction script `scripts/i18n.sh`.
- Skia renderer if it builds; otherwise femtovg and log the reason in `decisions.md`.
- Small gallery binary/example (`cargo run -p ui-kit --example gallery`) to view components.
- Slint royalty-free license (see D004): provide the "Made with Slint" attribution component (Slint `AboutSlint`) for the About/settings screens of both UIs.
Done when: gallery shows all components with correct tokens; no literal colors outside `Theme`.
Result: `ui-kit` Slint library `ui/lib.slint` imported as `"@lico-ui"` (UI crates get the folder from `DEP_LICO_UI_KIT_UI_DIR`, `links = "lico-ui-kit"`): `Theme` global (all design.md tokens, `console` flag + `scale` for size sets), `FocusFrame`, text styles, `Button`/`ButtonKind`, `Chip`, `Tab`, `GameCard` (`monogram` placeholder), `Panel`, `Hint`/`HintGlyph`/`HintBar`, `Toast`/`ToastKind`, `ConfirmDialog` (cancel focused first, `activate()`), `SlintAttribution`. Fonts Sora/Inter static, Latin subset, in `fonts/` (OFL). Skia renderer. i18n: bundled gettext catalogs `i18n/<lang>/LC_MESSAGES/<crate>.po`, `scripts/i18n.sh`, `ui_kit::select_language`. Gallery: `cargo run -p ui-kit --example gallery [-- en|fr] [--focus N] [--dialog] [--desktop]`, checked by screenshots. Tests: theme = design.md colors, no literal colors in `.slint` files.

### 08 — Input layer
Status: TODO · Depends: 03, 04 · Read: `stack.md`
- `input`: unified `NavAction` (Up/Down/Left/Right/Confirm/Back/Options/Filter/Menu/Guide/EmergencyExit…) from gilrs (SDL mappings, Xbox first) and keyboard.
- Configurable bindings (from config), repeat on hold with delay, hot-plug of pads, battery level if available.
- evdev Guide button listener in its own thread (works when the game has focus); needs read access to `/dev/input` → document required group/udev rule.
- Events delivered via channel, blocking (no polling loop).
- Bindings and emergency exit shortcut come from `storage::config::Input` (key/button names as text, parse them here).
- User request (step 04): a CLI command sent to the running instance (e.g. `lico --action exit-console`, single-instance IPC over a Unix socket in `$XDG_RUNTIME_DIR`) so the user can bind a KDE Plasma shortcut to it.
Done when: mapping unit tests pass; manual test with an Xbox pad described in `Result:`.
Result: `input` crate: `NavAction` (+ Options/Filter/Previous/Next/Guide/EmergencyExit), `InputEvent` channel, `KeyboardMap`/`GamepadMap`/`SystemButtons` from `[input]` (new keys: `emergency_exit_gamepad` Select+Start, `emergency_exit_hold_ms` 3000, `guide`, `repeat_delay_ms`/`repeat_interval_ms`, actions options/filter/previous/next, left stick), gilrs thread (repeat, hot-plug, battery, Steam virtual pad ignored), evdev Guide + combo listener (works while navigation is paused), `ipc` single instance + `lico --action exit-console|show|menu`, `InputService`. udev rule `packaging/70-lico-gamepads.rules`. 41 tests. Manual test done with a virtual Xbox 360 pad: `cargo run -p input --example pad_monitor` + `cargo run -p input --example fake_pad` (A, d-pad repeat, stick, Guide, 3 s combo all received). Still to do by the user with a real Xbox pad: run `pad_monitor`, press buttons, Guide, hold View+Menu 3 s.

### 09 — Console UI shell
Status: TODO · Depends: 05, 07, 08 · Read: `design.md`, `vision.md`
- Ask the user for the screen structure (home, library, game page, global menu) before coding.
- Fullscreen window (`--windowed` for dev), focus navigation engine driven by `NavAction`, screen stack with transitions, emergency exit.
- Library view fed by the DB (seed fake games in dev mode via `--demo`), game page, global menu (Guide), settings placeholder.
- Launch action wired to a stub.
- Notes from 07/08: `Startup` already holds `events: Receiver<InputEvent>` (gamepad, Guide, emergency combo, IPC `Remote` commands) and `input: InputService` in console mode; forward the receiver to the UI thread with `slint::invoke_from_event_loop` from a thread (blocking `recv`). Keyboard: in a `FocusScope`, call `InputService::keyboard_actions(event.text, modifiers)`. Pause gamepad navigation while a game runs (`set_navigation_paused`). Set `Theme.scale` from the window height but give the window fixed min sizes (a content-driven size makes a scale feedback loop). Call `ui_kit::select_language(config.general.language)` after creating the first component. Generated Slint code needs `#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used)]` on the `include_modules!` module (see the gallery). Show `SlintAttribution` in settings/about.
Done when: navigable by pad and keyboard in windowed mode and in nested gamescope (`gamescope -- lico`).

### 10 — Desktop UI shell
Status: TODO · Depends: 05, 07 · Read: `design.md`, `vision.md`
- Small resizable window (`lico --mode desktop`), sections: Library/labels, Emulators, Saves, NAS, Settings (placeholders filled by later steps).
- `.desktop` launcher entry for the desktop app.
- User request (step 08): settings must let the user edit the gamepad emergency exit (buttons + hold time, `[input]` keys) and show `SlintAttribution`.
Done when: window opens, sections navigable with mouse and keyboard.

## Phase 3 — Library and launching

### 11 — Game runtime and native launcher
Status: TODO · Depends: 03, 05 · Read: `stack.md`
- `launchers`: process supervision (spawn, process group, detect end, kill tree), play-time recording, events to UI (started/ended/failed).
- Native launcher: command + args + env + working dir, optional Wine/Proton (prefix, runner path).
- Desktop UI: add/edit store-less games. Console: launch + "quit game" from Guide menu.
Done when: tests with mocked `ProcessRunner`; a real native game launches and its end is detected.

### 12 — Steam
Status: TODO · Depends: 11 · Read: `stack.md`
- Detect Steam installs (native, and Flatpak path for reading only), parse `libraryfolders.vdf` + `appmanifest_*.acf`, skip tools/runtimes (Proton, Steamworks).
- Launch `steam -silent steam://rungameid/<id>`; detect game start/end (research: process tree / `SteamAppId` env / reaper) and record choice in `decisions.md`.
- Local artwork from Steam cache (for step 16).
Done when: parser tests on fixture files; manual launch without the store window appearing.

### 13 — Heroic
Status: TODO · Depends: 11 · Read: `stack.md`
- Read Heroic installed games (legendary, gogdl, nile) and per-game settings (wine/proton, env, prefix).
- Launch directly via legendary/gogdl/nile without opening Heroic; fall back to Heroic CLI only if direct launch is impossible (log + `decisions.md`).
Done when: fixture tests; manual launch of one Epic and one GOG game.

### 14 — Emulators and ROMs
Status: TODO · Depends: 11 · Read: `stack.md`
- Emulator profiles in TOML (`~/.config/lico/emulators/*.toml`): command template (`{rom}`, `{core}`, …), platforms, ROM extensions, save paths. Example profiles shipped as docs/templates, none hardcoded.
- ROM folder scanning per platform, ROM → game entries, platform auto-labels.
- Desktop UI: manage profiles and ROM folders.
Done when: templating and scan tests; manual launch of a ROM.

### 15 — Labels, sorting and filters
Status: TODO · Depends: 09, 12 · Read: `vision.md`, `design.md`
- Auto labels (source, platform, genre from metadata, installed, recently played, never played) + manual labels; user-defined smart filters (rules combining labels).
- Sort orders (name, last played, play time, added) with DB indexes.
- Console: filter/sort UI (ask the user for UX). Desktop: label management.
Done when: rule engine tests; filters usable by pad.

### 16 — Artwork and metadata
Status: TODO · Depends: 05, 12 · Read: `stack.md`
- `metadata`: `MetadataSource` chain (user override → Steam/Heroic local cache → SteamGridDB → IGDB), rate limiting, background fetch thread, cache in `~/.cache/lico` resized to display size.
- Desktop UI: replace artwork manually; API keys in config.
Done when: chain priority tests with mocks; missing keys degrade gracefully.

## Phase 4 — Session switching

### 17 — Session abstraction and fallback mode
Status: TODO · Depends: 09 · Read: `stack.md`, `vision.md`
- `session`: `SessionBackend` trait impl for the fallback: lico fullscreen on Plasma (console mode inside the desktop session).
- Detect environment via `loginctl`/`XDG_*` (session type, display manager); choose backend from settings with automatic fallback.
Done when: backend selection tests; fallback mode usable manually.

### 18 — SDDM dedicated session
Status: TODO · Depends: 17 · Read: `stack.md`
- Wayland session file `lico.desktop` + launcher script (`gamescope` + `lico --mode console`), installed by packaging.
- Switch to console: research the most robust mechanism (SDDM autologin one-shot, `loginctl terminate-session`…), ask the user, log in `decisions.md`. Return to Plasma on quit.
- Safety: if the lico session crashes or fails to start, user lands back on Plasma/login screen; emergency exit always works.
Done when: manual test documented (switch, return, crash recovery). Requires user tests on the real machine.

### 19 — Mode switching UX
Status: TODO · Depends: 18, 10 · Read: `design.md`, `vision.md`
- Desktop: "Passer en mode console" action (desktop UI + `.desktop` action), warning that open apps will close, confirm.
- Console: "Retour au bureau" in global menu; setting to choose switch mode (dedicated session / fallback).
Done when: both directions work from the UI.

## Phase 5 — Saves and NAS

### 20 — Save location
Status: TODO · Depends: 05, 12, 13 · Read: `stack.md`
- Download/cache/parse the Ludusavi manifest (update periodically, not at every start); resolve paths (Wine prefixes, Steam userdata, Proton compatdata).
- Manual paths per game (override automatic); emulator save paths from profiles.
- Desktop UI: view/correct save locations.
Done when: resolution tests on fixtures.

### 21 — Save versioning
Status: TODO · Depends: 20 · Read: `stack.md`
- Snapshot saves (compressed archive + metadata) before launch and after game end; retention policy (config); restore with confirmation (backup of current state first).
- Console: restore from game page. Desktop: browse versions.
Done when: snapshot/restore/retention tests.

### 22 — NAS backend (rsync/SSH)
Status: TODO · Depends: 04 · Read: `stack.md`
- `sync`: `RemoteStorage` rsync-over-SSH impl (key auth, host/path from config), connection test, push/pull, dry-run, progress events, timeouts.
Done when: tests with mocked command runner; manual test against the NAS.

### 23 — NAS sync features
Status: TODO · Depends: 21, 22, 14 · Read: `vision.md`
- Sync saves (auto after session, conflict detection by timestamp/hash → ask user), store-less games, emulators, ROMs (on demand).
- Status in console (synced/pending/error), management in desktop UI.
Done when: conflict tests; manual sync round-trip.

## Phase 6 — Delivery

### 24 — Packaging complete
Status: TODO · Depends: 06, 18 · Read: `release.md`
- `.deb`: binary, session file, launcher script, udev rule `packaging/70-lico-gamepads.rules` (to `/usr/lib/udev/rules.d/`, user choice in step 08), desktop entries, icons; in-place upgrade keeps user data.
- `install.sh`: same content, install/upgrade/uninstall.
Done when: install, upgrade and uninstall tested on the real machine.

### 25 — Resource audit and 1.0
Status: TODO · Depends: all · Read: `vision.md`
- Measure idle CPU (target ~0 %), RAM, startup time; fix regressions; document numbers in `decisions.md`.
- French user README (install, usage, troubleshooting, emergency exit). Release `1.0.0` via `scripts/release.sh`.
Done when: targets met and release published.
