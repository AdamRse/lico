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
| 06 | Release pipeline | DONE |
| 07 | UI kit (Nocturne theme, i18n) | DONE |
| 08 | Input layer | DONE |
| 09 | Console UI shell | DONE |
| 10 | Desktop UI shell | DONE |
| 11 | Game runtime and native launcher | DONE |
| 12 | Steam | DONE |
| 13 | Heroic | DONE |
| 14 | Emulators and ROMs | DONE |
| 15 | Labels, sorting and filters | DONE |
| 16 | Artwork and metadata | DONE |
| 17 | Session abstraction and fallback mode | DONE |
| 18 | SDDM dedicated session | DONE |
| 19 | Mode switching UX | DONE |
| 20 | Save location | DONE |
| 21 | Save versioning | DONE |
| 22 | NAS backend (rsync/SSH) | DONE |
| 23 | NAS sync features | DONE |
| 24 | Packaging complete | DONE |
| 25 | Beta release 0.9.0 | PARTIAL |

After step 25 the roadmap is closed: fixes and new features until 1.0 (and after) live in `backlog.md`.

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
Status: DONE · Depends: 02 · Read: `release.md`
- `scripts/release.sh` exactly as in `release.md`.
- `release.yml`: on PR merged from `release/v*` into `main` → checks, tag, build `.deb` (cargo-deb) + `.tar.gz` (binary + `install.sh`), GitHub release with assets.
- Minimal `install.sh` (install/upgrade into `/usr/local` or `~/.local`, keep user data). Session files are added in step 24.
Done when: a dry run (`release.sh` on a test version, PR merged) produces a release; document the manual test in `Result:`.
Result: `scripts/release.sh` (bump version, push `release/vX.Y.Z`), `scripts/package.sh` (`dist/*.deb` via cargo-deb + `dist/*.tar.gz` with `install.sh`), `packaging/install.sh` (install/upgrade/uninstall, `/usr/local` or `~/.local`, keeps user data), `.github/workflows/release.yml` (accepts `main` or `master`, D015). Dry run: PR `release/v0.1.1` merged on 2026-12-20 → release `v0.1.1` published with the `.deb` and `.tar.gz`.

## Phase 2 — UI base

### 07 — UI kit (Nocturne theme, i18n)
Status: DONE · Depends: 01 · Read: `design.md`, `stack.md`
- `ui-kit`: Slint `global Theme` with every token of `design.md` (console and desktop size sets), embedded Sora + Inter fonts.
- Components: Button (primary/secondary/danger), Chip, Tab, GameCard (focus states), Panel, HintBar + HintGlyph, Toast, ConfirmDialog, focusable wrapper with focus animation.
- i18n: `@tr` everywhere, gettext setup, French catalog, extraction script `scripts/i18n.sh`.
- Skia renderer if it builds; otherwise femtovg and log the reason in `decisions.md`.
- Small gallery binary/example (`cargo run -p ui-kit --example gallery`) to view components.
- Slint royalty-free license (see D004): provide the "Made with Slint" attribution component (Slint `AboutSlint`) for the About/settings screens of both UIs.
Done when: gallery shows all components with correct tokens; no literal colors outside `Theme`.
Result: `ui-kit` Slint library `ui/lib.slint` imported as `"@lico-ui"` (UI crates get the folder from `DEP_LICO_UI_KIT_UI_DIR`, `links = "lico-ui-kit"`): `Theme` global (all design.md tokens, `console` flag + `scale` for size sets), `FocusFrame`, text styles, `Button`/`ButtonKind`, `Chip`, `Tab`, `GameCard` (`monogram` placeholder), `Panel`, `Hint`/`HintGlyph`/`HintBar`, `Toast`/`ToastKind`, `ConfirmDialog` (cancel focused first, `activate()`), `SlintAttribution`. Fonts Sora/Inter static, Latin subset, in `fonts/` (OFL). Skia renderer. i18n: bundled gettext catalogs `i18n/<lang>/LC_MESSAGES/<crate>.po`, `scripts/i18n.sh`, `ui_kit::select_language`. Gallery: `cargo run -p ui-kit --example gallery [-- en|fr] [--focus N] [--dialog] [--desktop]`, checked by screenshots. Tests: theme = design.md colors, no literal colors in `.slint` files.

### 08 — Input layer
Status: DONE · Depends: 03, 04 · Read: `stack.md`
- `input`: unified `NavAction` (Up/Down/Left/Right/Confirm/Back/Options/Filter/Menu/Guide/EmergencyExit…) from gilrs (SDL mappings, Xbox first) and keyboard.
- Configurable bindings (from config), repeat on hold with delay, hot-plug of pads, battery level if available.
- evdev Guide button listener in its own thread (works when the game has focus); needs read access to `/dev/input` → document required group/udev rule.
- Events delivered via channel, blocking (no polling loop).
- Bindings and emergency exit shortcut come from `storage::config::Input` (key/button names as text, parse them here).
- User request (step 04): a CLI command sent to the running instance (e.g. `lico --action exit-console`, single-instance IPC over a Unix socket in `$XDG_RUNTIME_DIR`) so the user can bind a KDE Plasma shortcut to it.
Done when: mapping unit tests pass; manual test with an Xbox pad described in `Result:`.
Result: `input` crate: `NavAction` (+ Options/Filter/Previous/Next/Guide/EmergencyExit), `InputEvent` channel, `KeyboardMap`/`GamepadMap`/`SystemButtons` from `[input]` (new keys: `emergency_exit_gamepad` Select+Start, `emergency_exit_hold_ms` 3000, `guide`, `repeat_delay_ms`/`repeat_interval_ms`, actions options/filter/previous/next, left stick), gilrs thread (repeat, hot-plug, battery, Steam virtual pad ignored), evdev Guide + combo listener (works while navigation is paused), `ipc` single instance + `lico --action exit-console|show|menu`, `InputService`. udev rule `packaging/70-lico-gamepads.rules`. 41 tests. Manual test done with a virtual Xbox 360 pad: `cargo run -p input --example pad_monitor` + `cargo run -p input --example fake_pad` (A, d-pad repeat, stick, Guide, 3 s combo all received). Confirmed by the user on 2026-12-20 with a real wired Xbox One pad (`pad_monitor`): A/B, d-pad and stick in 4 directions, repeat on hold, Guide (evdev), Select+Start 3 s emergency exit.

### 09 — Console UI shell
Status: DONE · Depends: 05, 07, 08 · Read: `design.md`, `vision.md`
- Ask the user for the screen structure (home, library, game page, global menu) before coding.
- Fullscreen window (`--windowed` for dev), focus navigation engine driven by `NavAction`, screen stack with transitions, emergency exit.
- Library view fed by the DB (seed fake games in dev mode via `--demo`), game page, global menu (Guide), settings placeholder.
- Launch action wired to a stub.
Done when: navigable by pad and keyboard in windowed mode and in nested gamescope (`gamescope -- lico`).
Result: `ui-console` crate: `library` (entries + play stats, source filters, recent row ≤ 6, monogram) and `state` (screen stack, focus zones filters/recents/grid of 6 columns, Guide menu, confirm dialogs → `Effect`s) are pure and unit-tested; `view` pushes state to Slint (`ui/console.slint` + library/game-page/menu/settings/texts); `shell::run` forwards input and `GameEvent`s to the UI thread (channel + `invoke_pump`, no polling) and applies effects through core traits `GameControl` (launch/quit, events) and `PowerControl` (`session::SystemdPower`, `systemctl`). Layout chosen by the user: grid + filter chips + "recently played" row that scrolls away, full game page, left Guide panel (library, settings, quit game, back to desktop, sleep/restart/shut down with confirmation). "Back to desktop" and the emergency exit quit lico for now (real switch: step 19). `lico --demo` = in-memory DB with fake games (two native demo games really run `sleep 20` / `false`). Checked 2026-12-21 with screenshots: keyboard (ydotool) in windowed mode, and virtual pad walk `cargo run -p input --example fake_pad -- console` in `gamescope -W 1600 -H 900 -- target/debug/lico --mode console --demo` (navigation, page, menu via Start, settings, filters, Select+Start exit). Real pad and Guide inside gamescope: checked by the user 2026-12-21 (windowed, nested gamescope, fullscreen, sleep, power dialogs default to « Annuler », look approved; UI ideas may come later).

### 10 — Desktop UI shell
Status: DONE · Depends: 05, 07 · Read: `design.md`, `vision.md`
- Small resizable window (`lico --mode desktop`), sections: Library/labels, Emulators, Saves, NAS, Settings (placeholders filled by later steps).
- `.desktop` launcher entry for the desktop app.
- User request (step 08): settings must let the user edit the gamepad emergency exit (buttons + hold time, `[input]` keys) and show `SlintAttribution`.
Done when: window opens, sections navigable with mouse and keyboard.
Result: `ui-desktop` crate: `DesktopWindow` (`ui/desktop.slint`) with a left sidebar (user choice; Up/Down + click) and sections Library (read-only game list, store-less editing in step 11), Emulators/Saves/NAS (placeholders), Settings (gamepad emergency combo: on/off + up to 3 buttons + hold 1–10 s, keyboard shortcut shown, About + `SlintAttribution`). Pure form logic in `settings.rs` (≥ 2 different buttons); saving goes through the `SettingsStore` trait, implemented in `app/src/settings.rs` with `storage::config::set_values` (toml_edit, comments kept, invalid values refused). ui-kit gained `Sources.name` (shared source labels) and focusable themed fields `CheckBox`/`TextField`/`Choice`/`ActionButton` (std widgets avoided: they take the system accent color). Menu entry `packaging/lico.desktop` (+ "console mode" action) shipped by the .deb and `install.sh`. Checked 2026-12-21 with screenshots: keyboard (Tab, arrows, Enter) through sidebar and settings, invalid combo refused, valid one saved to a temporary `XDG_CONFIG_HOME` with comments intact. User checks 2026-12-21: mouse/look approved, LB+RB emergency exit set from settings works with the real pad, KDE menu entry + console action work after `install.sh`.

## Phase 3 — Library and launching

### 11 — Game runtime and native launcher
Status: DONE · Depends: 03, 05 · Read: `stack.md`
- `launchers`: process supervision (spawn, process group, detect end, kill tree), play-time recording, events to UI (started/ended/failed).
- Native launcher: command + args + env + working dir, optional Wine/Proton (prefix, runner path).
- Desktop UI: add/edit store-less games. Console: launch + "quit game" from Guide menu.
Done when: tests with mocked `ProcessRunner`; a real native game launches and its end is detected.
Result: core `ProcessControl` (terminate/kill, shareable) returned by `RunningProcess::control()`; store-less settings in `model::native` (`NativeGame`, `RunnerKind`, shell-like args/env split, never a shell). `launchers`: `SystemRunner` (own process group, output to `<cache>/last-game.log`), `adopt_orphans` (child subreaper, so launcher scripts that fork and exit still count as running), `GameSupervisor` (implements `GameControl`: one game at a time, session recorded at start/end, quit = SIGTERM to the group then SIGKILL after `[general] quit_game_timeout_s`, default 10), `NativeLauncher` (native / `wine` + `WINEPREFIX` / `proton run` + `STEAM_COMPAT_*`; default prefix `<data>/prefixes/<id>`), `runners::detect` (Wine in PATH, Proton builds in Steam `compatibilitytools.d` and `steamapps/common`). Desktop: store-less editor (`native_form.rs` pure + `library.rs`), runner list = Linux / detected builds / other Wine / other Proton, file dialogs via kdialog or zenity (`app/picker.rs`). Checked 2026-12-21: unit + 5 real-process tests; console demo launched `native:demo-timer` (`sleep 20`), Guide → Quitter le jeu ended it in ~5 s and the session was recorded; demo crash showed the error toast; desktop editor add/validate/edit/runner choice/file dialog/delete with screenshots. Not checked (user absent): a real game, Wine/Proton launch, real pad → `manual-tests.md`. 2026-12-21: real pad Guide + emergency combo received while a (Steam) game had focus; the menu opened behind the game → moved to step 19; real native/Proton game and editor review still pending (user had no game at hand).

### 12 — Steam
Status: DONE · Depends: 11 · Read: `stack.md`
- Detect Steam installs (native, and Flatpak path for reading only), parse `libraryfolders.vdf` + `appmanifest_*.acf`, skip tools/runtimes (Proton, Steamworks).
- Launch `steam -silent steam://rungameid/<id>`; detect game start/end (research: process tree / `SteamAppId` env / reaper) and record choice in `decisions.md`.
- Local artwork from Steam cache (for step 16).
Done when: parser tests on fixture files; manual launch without the store window appearing.
Result: `launchers::steam`: `vdf` (text KeyValues reader), `SteamScanner` (all roots incl. Flatpak, every library folder once, `StateFlags & 4`, tools skipped by `toolmanifest.vdf` + appid 228980; fixtures in `crates/launchers/tests/fixtures/steam`), `SteamLauncher` + `ProcessTable`/`ProcFs` (D025), `steam_command` (`steam` in PATH, else Flatpak). Core `refresh_library`/`sync_source` (D026) run at every start (not in `--demo`) and from the desktop *Actualiser* button; desktop lists installed games only. `[general] game_start_timeout_s` (default 120). `metadata::SteamCache` (`MetadataSource`: Steam user grid, then `appcache/librarycache`, current and old layouts), not wired to the UI yet (step 16). Checked 2026-12-21 with the user: 10 real games listed (Proton/runtimes skipped), launch with Steam open and closed (Steam starts silently, no store). The user saw lico lose the game (install-script reaper) and a double launch: fixed, then rechecked by the agent with the real launcher (Spelunky followed 20 s, quit closed it, no second launch); the user re-runs the quick check next time (`manual-tests.md`). Steam may still show its own small "launching / install scripts" dialog on a game's first run and its overlay notification (Steam settings → In game); not the store.

### 13 — Heroic
Status: DONE · Depends: 11 · Read: `stack.md`
- Read Heroic installed games (legendary, gogdl, nile) and per-game settings (wine/proton, env, prefix).
- Launch directly via legendary/gogdl/nile without opening Heroic; fall back to Heroic CLI only if direct launch is impossible (log + `decisions.md`).
Done when: fixture tests; manual launch of one Epic and one GOG game.
Result: `launchers::heroic` (D027): `HeroicScanner`/`HeroicLauncher` per `Store` (sources `epic`, `gog`, `amazon`; config `[sources.heroic]`), `settings::GameSettings` (GamesConfig over defaults), pure `launch::launch_spec`, Epic offline retry; fixtures in `crates/launchers/tests/fixtures/heroic`. `launchers::scope` (D028): every game started by `SystemRunner` runs in a systemd user scope (also fixes store-less Wine/Proton games). UI: Epic/GOG/Amazon filters. Checked 2026-12-21 with the user: Alba (Epic) and IXION (GOG, Proton) start without Heroic, end detected, play time recorded; Alba starts with the network off (offline retry); Spelunky (Steam) followed and closed, no second launch (step 12 check done). Agent: quit via the supervisor's control closed Alba/IXION and a store-less Proton game (`Ixion.exe`) in < 0.5 s. Desperados (GOG, Linux) crashes at start, also without lico (missing 32-bit GL libraries likely); lico just records a short session. Guide had no visible effect while a game was shown → step 19 (`manual-tests.md`). Amazon: fixtures only (the user has no Amazon game installed).

### 14 — Emulators and ROMs
Status: DONE · Depends: 11 · Read: `stack.md`
- Emulator profiles in TOML (`~/.config/lico/emulators/*.toml`): command template (`{rom}`, `{core}`, …), platforms, ROM extensions, save paths. Example profiles shipped as docs/templates, none hardcoded.
- ROM folder scanning per platform, ROM → game entries, platform auto-labels.
- Desktop UI: manage profiles and ROM folders.
Done when: templating and scan tests; manual launch of a ROM.
Result: core `model::emulator` (`EmulatorProfile` with `platform` and `command.flatpak`, `launch_spec`, `Installed`, `for_install`), `model::rom` (clean titles, `.m3u`, one game per ROM and platform listing every able profile, D029), `model::text` (`slug`, `unique_id`, `expand_home`), trait `EmulatorProfiles` (+ `MemoryProfiles`). `storage::config::ProfileFiles` + 13 templates in `crates/storage/templates/emulators` (RetroArch NES/SNES/GB/GBA/Mega Drive/N64/PS1, DuckStation, PCSX2, Dolphin GC/Wii, PPSSPP, melonDS). `launchers::emulator`: `EmulatorScanner` (depth 4, hidden skipped), `EmulatorLauncher` (profile read at each launch, Flatpak gets `--filesystem=<ROM folder>`), `detect_install`. `scope::ScopeWatch` follows a game that moves into its own scope (`flatpak run`, D030). Desktop *Émulateurs* section (`emulators.rs`, `emulator_form.rs`, `emulators.slint`, global `EmulatorPage`): template picker with install state, editor, ROM counts, *Chercher les ROM*. Checked 2026-12-21 with the user: RetroArch Flatpak (user install) + Tobu Tobu Girl (GB homebrew): template showed *Installé (Flatpak)*, saved, `1 ROM`; console launch ran the game, end detected, 52 s recorded. Agent: real Flatpak app followed to its end and closed by `terminate` in < 5 ms. RetroArch froze once on start (also when started without lico; NVIDIA Wayland EGL in the crash trace) → `manual-tests.md`.

### 15 — Labels, sorting and filters
Status: DONE · Depends: 09, 12 · Read: `vision.md`, `design.md`
- Auto labels (source, platform, genre from metadata, installed, recently played, never played) + manual labels; user-defined smart filters (rules combining labels).
- Sort orders (name, last played, play time, added) with DB indexes.
- Console: filter/sort UI (ask the user for UX). Desktop: label management.
Done when: rule engine tests; filters usable by pad.
Result: core `model::tag` (`Tag`, `has_tag`/`TagContext` for computed never/recently played, `label_uses`), `model::filter` (`SortOrder` name/last played/play time/added, `SmartFilter` with/without + optional sort), `services::labels` (`set_label`, `rename_label`, `delete_label`, smart filters follow), trait `FilterRepository`, `PlayHistory::all_play_stats`, `Game::added_at`, ROM file tags as auto labels (`rom::file_tags`), user attribute `emulator` kept across rescans. Storage schema v2 (`smart_filters`), sort in `settings`, `[general] recently_played_days` (14). Console: chips All + smart filters + sources; Y = side panel (`side-panel.slint`, `state_panel.rs`) with sort (remembered) and tags to tick; game page shows labels and ROM file, Y = tick/untick labels. Desktop: game sheet on any game (`game_sheet.rs`: labels, emulator choice, store-less launch editor), new *Étiquettes* section (`labels_page.rs`, `filter_form.rs`: rename/delete labels, smart filter editor, reorder). Checked 2026-12-21 by the agent with screenshots (`--demo`, keyboard via ydotool): panel sort/tick/scroll/clear, smart filter chip, labels from the game page, desktop sheet add/remove label, emulator choice saved, label rename, smart filter edit saved; migration v1→v2 on a copy of the user's DB (backup written, games kept). User: look and wording review → `manual-tests.md`.

### 16 — Artwork and metadata
Status: DONE · Depends: 05, 12 · Read: `stack.md`
- `metadata`: `MetadataSource` chain (user override → Steam/Heroic local cache → SteamGridDB → IGDB), rate limiting, background fetch thread, cache in `~/.cache/lico` resized to display size.
- Desktop UI: replace artwork manually; API keys in config.
Done when: chain priority tests with mocks; missing keys degrade gracefully.
Result: core `model::media` (`GameArt`, `attr::{GENRES, DESCRIPTION, METADATA_FETCHED}` kept across rescans, `apply_metadata`: genres become automatic labels), `fetch_metadata_report`, `ArtworkRepository::{fetched_artwork, set_fetched_artwork}` (online URLs, rows `user_override = 0`). `metadata` (D033): `Http` + `CurlHttp` (system curl, keys via stdin), `RateLimiter`, `ImageCache` (`~/.cache/lico/artwork/<sha256>.jpg`, cover 300×450, hero 1920×620), `HeroicCache` (store_cache JSON + Heroic `images-cache`), `SteamGridDb`, `Igdb`, `Resolver` (local → remembered online → online only for what is missing, once per `[metadata] retry_days`, default 30; failures retried), `MetadataWorker` (thread `lico-metadata`, disk artwork first in batches, then downloads). App `art.rs` wires it (console only; desktop gets offline previews). Console: covers on cards decoded only near the focus (`ui-console/src/art.rs`, D034), game page hero background + description. Desktop: sheet *Images* (preview, *Choisir…*, *Automatique*), *Paramètres* → *Images et infos des jeux* (SteamGridDB key, IGDB id/secret). `.deb` depends on `curl`. Checked 2026-12-21 by the agent (temporary XDG dirs, real library): 14 real games show their Steam/Epic/GOG covers (Epic/GOG ones downloaded from Heroic's URLs via curl), game page hero + description + genre labels, desktop sheet previews and user override winning; memory (release, software renderer) 67 MB vs 50 MB for the demo without artwork. Not checked: real SteamGridDB/IGDB answers (no keys on this machine) → `manual-tests.md`.

## Phase 4 — Session switching

### 17 — Session abstraction and fallback mode
Status: DONE · Depends: 09 · Read: `stack.md`, `vision.md`
- `session`: `SessionBackend` trait impl for the fallback: lico fullscreen on Plasma (console mode inside the desktop session).
- Detect environment via `loginctl`/`XDG_*` (session type, display manager); choose backend from settings with automatic fallback.
Done when: backend selection tests; fallback mode usable manually.
Result: rule (D035): `SessionBackend::switch_to` prepares the other mode, then the caller quits lico. `session::env` (`Environment`, `detect` through `Probe`: `XDG_*`, `loginctl show-session`, `display-manager.service` link; `in_lico_session` = desktop `lico`), `session::fallback` (`FallbackBackend`: console = `lico --mode console --replace` started detached, desktop = nothing), `session::select` (`Preference` from `[general] switch_mode`; dedicated backend if available, else fallback with a warning). App `modes.rs` picks the backend at start; leaving console always calls `switch_to(Desktop)`; desktop window ends with `DesktopExit::Console` on IPC `console` (`lico --action console`, or a second `lico --mode console`) and switches. `--replace` waits ≤ 5 s for the running lico to free the socket. Checked 2026-12-21 by the agent: environment detected here as wayland/kde/sddm (no dedicated backend yet → fallback); desktop → `lico --action console` and → second `lico --mode console` both closed the window and opened console mode; `--action exit-console` ended it.

### 18 — SDDM dedicated session
Status: DONE · Depends: 17 · Read: `stack.md`
- Wayland session file `lico.desktop` + launcher script (`gamescope` + `lico --mode console`), installed by packaging.
- Switch to console: research the most robust mechanism (SDDM autologin one-shot, `loginctl terminate-session`…), ask the user, log in `decisions.md`. Return to Plasma on quit.
- Safety: if the lico session crashes or fails to start, user lands back on Plasma/login screen; emergency exit always works.
Done when: manual test documented (switch, return, crash recovery). Requires user tests on the real machine.
Result: mechanism chosen without the user (asked for no stop), D036: one-shot SDDM autologin drop-in `/etc/sddm.conf.d/zz-lico.conf` written by `packaging/session/lico-session-helper` (root via `pkexec`, polkit action `org.lico.session.switch`, `allow_active=yes`; actions `console`, `desktop SESSION`, `restore`), then `loginctl terminate-session`. Session `lico.desktop` (Wayland, `DesktopNames=lico`) runs `lico-session`: `restore` first (crash = no loop), `gamescope $GAMESCOPE_ARGS -- lico --mode console` (default `-f` since D046, overridable in `~/.config/lico/session.env`, log `~/.local/state/lico/session.log`), then `desktop <return-session>` whatever ended gamescope; autostart `lico-session-restore.desktop` removes the drop-in once back on Plasma. `session::sddm::SddmBackend` (availability: SDDM + installed files + pkexec/gamescope/loginctl; console mode = inside the `lico` session; remembers `DESKTOP_SESSION` in `<data>/return-session`; undoes the autologin if the logout fails). App: `--mode console` from the desktop session switches through the dedicated session; `--windowed`/`--demo` always use the fallback (never log out). Packaged in the `.deb` (recommends gamescope, pkexec) and by `install.sh` as root. Checked 2026-12-21 by the agent: helper on temporary dirs (writes/removes, refuses unknown sessions and non-pkexec calls), the real session script with nested gamescope and a stub pkexec: lico console shown inside gamescope, `restore` at start, `desktop plasma` after `--action exit-console` and after `kill -9` of lico; `install.sh` user install skips the session. Not checked (logs the user out): the real switch, return and crash recovery → `manual-tests.md`.

### 19 — Mode switching UX
Status: DONE · Depends: 18, 10 · Read: `design.md`, `vision.md`
- Desktop: "Passer en mode console" action (desktop UI + `.desktop` action), warning that open apps will close, confirm.
- Console: "Retour au bureau" in global menu; setting to choose switch mode (dedicated session / fallback).
- Guide while a game has focus must bring lico's menu **above the game**.
Done when: both directions work from the UI; Guide → *Quitter le jeu* works over a running game.
Result: desktop sidebar button *Passer en mode console* → confirmation (warns that apps close when the dedicated session is used) → switch; the `.desktop` action stays immediate (user choice). Switch method (`[general] switch_mode`) settable in desktop *Paramètres* (saved at once, re-read before switching) and in console *Paramètres* (Left/Right/A). Guide over a game (D037): `ui-console::overlay` raises the window when the menu/dialog opens and hides it when they close (gamescope: remap = newest window focused); on Plasma `session::kwin::KwinStacking` (core trait `WindowStacking`) activates lico / the fullscreen game through KWin scripts, plus a second raise after 700 ms against Steam's *Guide button focuses Steam*. Checked 2026-12-22 by the agent with a virtual uinput pad and a fullscreen `ffplay` test game: Plasma fallback (menu over the game, back to the game on close, *Quitter le jeu* → lico back, also with Steam running) and nested gamescope (same sequence); desktop button → confirmation → fallback console; console settings toggle writes the config. Not checked: real Xbox pad + Steam Input, Guide in the real dedicated session, button switch in the dedicated session → `manual-tests.md`.

## Phase 5 — Saves and NAS

### 20 — Save location
Status: DONE · Depends: 05, 12, 13 · Read: `stack.md`
- Download/cache/parse the Ludusavi manifest (update periodically, not at every start); resolve paths (Wine prefixes, Steam userdata, Proton compatdata).
- Manual paths per game (override automatic); emulator save paths from profiles.
- Desktop UI: view/correct save locations.
Done when: resolution tests on fixtures.
Result: `saves` crate: streamed Ludusavi manifest parse (53k entries, ~0.3 s, ~45 MB peak while parsing, ~6 MB kept after), match by Steam/GOG id then normalized title/alias, rules stored per game (`manifest_saves`, schema v3), weekly background update thread (`[saves]` config). Resolution (`resolve`, `glob`): Linux paths always, Windows paths inside the game's Wine/Proton prefix (`launchers::StorePlaces`: Steam compatdata/userdata, Heroic prefixes, lico's own prefixes), case-insensitive globs there. Locators: manual (DB, wins), emulator profiles (`{rom_name}`/`{rom_dir}`), manifest. Desktop *Sauvegardes* section: search, locations with origin (files of one folder grouped), add folder/file (first correction starts from what was found), *Revenir en automatique*. Checked 2026-12-22 by the agent on this PC's Steam library (temporary XDG dirs): manifest downloaded, Clair Obscur saves found in its Proton prefix, BG3 Steam userdata, screenshots of the section. Real games of other stores and the look → `manual-tests.md`.

### 21 — Save versioning
Status: DONE · Depends: 20 · Read: `stack.md`
- Snapshot saves (compressed archive + metadata) before launch and after game end; retention policy (config); restore with confirmation (backup of current state first).
- Console: restore from game page. Desktop: browse versions.
Done when: snapshot/restore/retention tests.
Result: `saves::Versioner`: `tar.gz` of all save locations (saves + config tags, user choice) before launch and after game end through `GameHooks` on the supervisor (not in demo); skipped when the files fingerprint equals the newest version; size limit `max_version_mb` (500); keep `keep_versions` (10, user choice). Restore: current state versioned first, archive unpacked into a sibling staging folder then swapped in. Console: game page X → *Versions des sauvegardes* panel → A → confirmation (Cancel focused) → restore (refused while that game runs). Desktop: versions in the *Sauvegardes* game view (make one now, restore, delete with inline confirmation). Checked 2026-12-22 by the agent: test game with a manual save folder → before/after versions made, restore from the console with the virtual pad put the old file back; desktop *Faire une version maintenant* on Clair Obscur (67 KB, contents checked), second click = unchanged, delete. Real game restore and look → `manual-tests.md`.

### 22 — NAS backend (rsync/SSH)
Status: DONE · Depends: 04 · Read: `stack.md`
- `sync`: `RemoteStorage` rsync-over-SSH impl (key auth, host/path from config), connection test, push/pull, dry-run, progress events, timeouts.
Done when: tests with mocked command runner; manual test against the NAS.
Result: core `RemoteStorage` = folder push/pull (content, never deletes the other side), `list`, `delete`, `check`, dry run, progress callback, `RemoteError` with a `RemoteProblem` the UI can explain (unreachable, login, host key, no rsync, no space, local, failed). `sync::RsyncRemote` (ssh `BatchMode`, `accept-new`, `ConnectTimeout`/`ServerAlive*` + rsync `--timeout` from `[nas] timeout_secs`, `--partial-dir=.lico-partial`, `-rlpt`, progress from `--info=progress2`, counts from `--stats`) behind `CommandRunner`; `sync::FolderRemote` (backend `folder`: a mounted share, also the test double). `[nas]`: optional port/user/key (so `~/.ssh/config` aliases work), `saves_path` (default `lico/saves`, former `remote_path`), `library_path`, `timeout_secs` 15, `keep_versions` 30; `EditValue::Unset`. Tests: scripted runner, real rsync through a fake ssh (`tests/rsync_local.rs`), and `tests/real_nas.rs` (ignored; `LICO_NAS_HOST=… cargo test -p sync --test real_nas -- --ignored`) passed 2026-12-22 on the user's Asustor NAS (check 0.2 s, 4 MB push 0.8 s).

### 23 — NAS sync features
Status: DONE · Depends: 21, 22, 14 · Read: `vision.md`
- Sync saves (auto after session, conflict detection by timestamp/hash → ask user), store-less games, emulators, ROMs (on demand).
- Status in console (synced/pending/error), management in desktop UI.
Done when: conflict tests; manual sync round-trip.
Result: user choices: one PC (the NAS is a backup and a store), saves as the compressed versions (each with a `.info` description so a reinstalled PC can import them), emulators = profiles + a per-profile BIOS folder (`bios_dir`). `sync::SaveSync` sends new versions after each game (thread `lico-nas`, `GameHooks` after the save hook), at start (`SyncWaiting`, stops at once if the NAS is off) and on demand; keeps `keep_versions` (30) on the NAS; state per game in table `nas_sync` (schema v5: synced/pending/failed/conflict). Conflict = NAS versions newer than the last sync that this PC never had (e.g. restored from another install) → sticky until *Garder ce PC* / *Prendre le NAS*. `sync::LibrarySync`: store-less games (`games/<slug>` + `.lico-info` description, fetched into `[nas] games_dir` and added with moved paths), ROM folders per platform, emulator profiles, BIOS folders; preview by dry run, then copy with progress; never deletes. Console game page: « Sauvegardes sur le NAS » line (up to date / waiting / error / conflict). Desktop section *NAS*: connection form + test, save counts, conflicts, send now / fetch back, item list. Real round trip on the Asustor NAS 2026-12-22: versions sent after a console game, NAS off → waiting → sent at next start; game sent from the desktop; then on an empty install the game was fetched (added, runs from `games_dir`) and 3 versions imported. Pending user checks: `manual-tests.md` § Steps 22–23.

## Phase 6 — Delivery

### 24 — Packaging complete
Status: DONE · Depends: 06, 18 · Read: `release.md`
- `.deb`: binary, session file, launcher script, udev rule `packaging/70-lico-gamepads.rules` (to `/usr/lib/udev/rules.d/`, user choice in step 08), desktop entries, icons; in-place upgrade keeps user data.
- `install.sh`: same content, install/upgrade/uninstall.
Done when: install, upgrade and uninstall tested on the real machine.
Result: `.deb` and `install.sh` ship the icon (`packaging/lico.svg`), the udev rule and the cleanup on removal (`packaging/debian/`); windows use the app id `lico` (D044). Install, upgrade from v0.1.1, uninstall and purge checked in Ubuntu 26.10 containers; install, removal and reinstall of the `.deb` done on the real machine (2026-12-22).

### 25 — Beta release 0.9.0
Status: PARTIAL · Depends: all · Read: `vision.md`, `release.md`, `manual-tests.md`
- With the user: run the pending manual tests of steps 18 and 19 (dedicated session switch, Guide menu over a game); fix what fails. Other pending manual tests stay for later (`backlog.md`).
- French user README (install, usage, troubleshooting, emergency exit), stating it is a beta.
- Release `0.9.0` via `scripts/release.sh 0.9` (0.x versions are published as GitHub pre-releases).
- Close the roadmap: point `AGENTS.md` and `workflow.md` to `backlog.md` only.
Done when: steps 18–19 manual tests pass and the 0.9.0 pre-release is published.
Handoff (2026-12-22):
- Done: beta README; guided test script `scripts/beta-tests.sh` (covers steps 18–19 of `manual-tests.md` and step 24).
- First run by the user (2026-12-22): switch froze (SDDM + `terminate-session`), console shown on a disabled screen; both fixed (D045), not yet confirmed by a real switch. Guide "failure" = the user pressed Start; the real pad sends Guide correctly (045e:02ea through the `xdongled` service), and the menu over Spelunky was checked with an identical virtual pad and Steam running.
- Second run (2026-12-22): tests 1, 2, 6 pass; the switch works both ways and the gamepad emergency exit too, but the console was black: gamescope `-e`, removed (D046). Tests 3–4 proved nothing (fallback mode was still set; the script now sets the mode itself).
- Remaining: (1) the user runs the script (`dist/*.deb` must exist: `scripts/package.sh`); (2) read `outputs/beta-tests/` (`report.txt`, `testN.log`), fix failures; (3) delete the script and the step 18–19 entries of `manual-tests.md`; (4) close the roadmap (`AGENTS.md`, `workflow.md` → `backlog.md`), commit, push; (5) `scripts/release.sh 0.9`, the user merges the PR, check the pre-release.
