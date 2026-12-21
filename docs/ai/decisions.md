# Decisions log

Append-only. One entry per decision, newest last. Format:
`## D### — Title (YYYY-MM-DD, step XX)` then 1–4 lines: choice, why, consequences/rejected alternatives.

## D001 — AI docs layout (2026-12-20, setup)
`AGENTS.md` is the single entry point (`CLAUDE.md` imports it); all agent docs in `docs/ai/`. Original brief archived in `docs/history/` and must not be read: its content was rewritten into `vision.md`, `stack.md`, `workflow.md`, `conventions.md`, `release.md`.

## D002 — Graphic charter "Nocturne" (2026-12-20, setup)
Chosen by the user among 10 proposals (night blue + cyan). The charter covers colors and shapes only; layouts are designed per feature. Spec: `design.md`.

## D003 — Extra crates `input` and `ui-kit` (2026-12-20, setup)
Added to the crate list of the brief: `input` isolates gilrs/evdev from the UI; `ui-kit` holds the shared Slint theme and components used by both UIs.

## D004 — License PolyForm Noncommercial 1.0.0 (2026-12-20, step 01)
Chosen by the user: code freely reusable except for commercial purposes. Not OSI open source, so Slint's GPL option is unusable: lico relies on the Slint Royalty-free license, which requires showing the "Made with Slint" attribution in the UI (task added to step 07). `LICENSE.md` keeps the `Required Notice:` line.

## D005 — `core` crate package named `lico-core` (2026-12-20, step 01)
`core` is Rust's built-in crate name; a package with that name shadows it and breaks `::core` paths used by macros. Folder stays `crates/core`, import as `lico_core`. Other crates keep their short names.

## D006 — Workspace setup details (2026-12-20, step 01)
Edition 2024 (latest stable), resolver 3. Dependencies are declared in `[workspace.dependencies]` only when first used: Cargo now warns on unused deps (`cargo::unused_dependencies`), which fails `-D warnings` workflows. Workspace lints: `unsafe_code = forbid`, clippy `unwrap_used`/`expect_used` (allowed in tests via `clippy.toml`). Release profile: thin LTO, stripped (smaller binary). Log filter priority: `--log-level` > `$RUST_LOG` > `info`. `tracing-subscriber` without default features (lighter).

## D007 — CI setup (2026-12-20, step 02)
Single Ubuntu job running `scripts/check.sh`, so local and CI checks are identical. System deps installed up front (fontconfig, freetype, xkbcommon, wayland, X11, GL, udev, sqlite) to avoid CI breaking when Slint/gilrs/rusqlite land. Cache via `Swatinem/rust-cache`. Check status without `gh`: `curl -s https://api.github.com/repos/AdamRse/lico/actions/runs?per_page=1`.

## D008 — Domain model shape (2026-12-20, step 03)
`SourceId` is an open string newtype (consts for steam/heroic/emulator/native) instead of an enum: new sources need no core edit. `GameId` = `<source>:<external_id>`, stable across rescans. Labels: case/space-insensitive; manual labels survive rescans, user-removed auto labels are stored as suppressions and never re-added (`LabelSet`). No label categories yet (step 15 decides). Metadata chain and save locators are ordered lists (`fetch_metadata`, `locate_saves`, failures logged and skipped); only per-source traits (`Launcher`, `LibraryScanner`, via `Sourced`) use `Registry`.

## D009 — Templates and launching (2026-12-20, step 03)
`CommandTemplate` is rendered per argument (program, args, env, working dir), never through a shell: values with spaces stay one argument, no injection. `{name}`, `{{`/`}}` escapes, unknown names are errors (`validate` checks config at load). `Launcher::launch` returns a `RunningProcess` handle whose blocking `wait` is called from a thread (no polling); each launcher owns its `ProcessRunner` so Steam can watch the real game process.

## D010 — Errors and mocks (2026-12-20, step 03)
Single `CoreError` (thiserror) for traits; adapters wrap failures with `CoreError::backend(context, err)`. Mocks live in `lico_core::testing`, enabled by feature `testing` (other crates: `lico-core = { workspace/path, features = ["testing"] }` in dev-deps); core's own integration tests use a self dev-dependency. New deps: `thiserror` (compile-time only), `tracing` in core. The app's CLI `Mode` must map to `lico_core::model::Mode` when wiring.

## D011 — Config loading rules (2026-12-20, step 04)
User choice: a broken section of `config.toml` falls back to its defaults alone (reported as `ConfigIssue`, logged); a TOML syntax error ignores the whole file. Sections use `deny_unknown_fields` so typos are reported instead of silently ignored. The file is never overwritten when invalid; `save` rewrites it without comments (desktop UI may switch to `toml_edit` if comments must survive). Default file = hand-written `default_config.toml`, a test guarantees it equals `Config::default()`. Deps: `serde`, `toml` 1.x (parse only at startup, no runtime cost), `tempfile` (tests).

## D012 — Config contents (2026-12-20, step 04)
`[sources]` is a map keyed by source id (new sources need no schema change). Input bindings are text names per action (keyboard names, gilrs button names), missing actions keep the device default; emergency exit default `Ctrl+Alt+Escape` (user choice). Emulator profiles: one file per emulator, id = file stem, built-in placeholders `{rom}` `{rom_dir}` `{rom_name}` plus `[vars]`; a disabled RetroArch example is written only when the folder is created (user choice). `general.start_mode` (default desktop) is the mode when no `--mode` is given. Config comments in English like the code.

## D013 — Repositories in core, one SQLite connection (2026-12-20, step 05)
Persistence goes through core traits (`GameRepository`, `PlayHistory`, `SaveRepository`, `ArtworkRepository`) so other crates test with `MemoryRepos`. `storage::Database` implements all of them on a single `Mutex<Connection>`: lico's DB work is tiny, a pool would cost memory for nothing. Rules stay in core: play totals via `PlayStats::from_sessions`, label keys via `label_key`; the DB also acts as the "manual" `SaveLocator` and the "user" `MetadataSource`. Dep: `rusqlite` 0.44 `bundled` (static SQLite, ~1 MB binary, no system lib needed).

## D014 — Schema and migration rules (2026-12-20, step 05)
Schema v1 (`0001_initial.sql`): STRICT tables, times in Unix ms, children `ON DELETE CASCADE` with their game (play history goes too). Label suppressions stored in `game_labels` with kind `suppressed`; labels table keyed by normalized key. Paths stored as UTF-8 text (non-UTF-8 paths are converted lossily). Each migration runs in one transaction with its `user_version`; before upgrading an existing DB a `VACUUM INTO` copy `lico.db.v<old>.bak` is written (one per version, no rotation needed). A DB from a newer lico is refused (`NewerSchema`) and lico stops with a clear error rather than risk damaging it.

## D015 — Release pipeline (2026-12-20, step 06)
`scripts/package.sh` builds both packages (used by CI and locally); `release.yml` runs on a merged PR from `release/v*`, re-runs the quality gate and creates tag + release in one `gh release create`. GitHub's default branch is `master` while the local branch is `main` (it tracks `origin/master`), so both workflows accept `[main, master]` instead of renaming the remote branch. `.deb` dependencies are computed by cargo-deb (`$auto`). `install.sh` prefix: root → `/usr/local`, user → `~/.local` (user choice). Workspace lint `unsafe_code` is now `deny`, not `forbid`: Slint-generated code needs a local `allow`; our own code still cannot use `unsafe`.

## D016 — UI kit structure and i18n (2026-12-20, step 07)
The kit is a Slint library (`ui/lib.slint`, import path `"@lico-ui"`); UI crates find it through Cargo `links` metadata (`DEP_LICO_UI_KIT_UI_DIR`), no hardcoded relative paths. Components take `focused` from the shell (one focus engine driven by `NavAction`), not Slint's native focus. Size sets: `Theme.console` + `Theme.scale` (window height / 1080). Source strings are English, French catalog first; translations are **bundled** in the binary (`with_bundled_translations`, no `.mo` files to install), one catalog per UI crate because Slint uses the crate name as gettext domain; no default translation context. Fonts: static Sora 600/800 and Inter 400/500/700 generated from the variable fonts and subset to Latin (~330 KB total).

## D017 — Slint renderer (2026-12-20, step 07)
Slint 1.19, default features off: `backend-winit` + `renderer-skia` only (no Qt, no femtovg, no accessibility stack). Skia builds from prebuilt binaries (no clang needed). Winit's Skia renderer also compiles wgpu (compile time + binary size only). Measured on the gallery (Intel + NVIDIA PC): Skia GPU ~135–195 MB RSS (mostly GPU driver mappings), Skia software ~37 MB. GPU stays the default for smooth focus/halo animations; `SLINT_BACKEND=winit-skia-software` is the low-memory fallback. Revisit in step 25.

## D018 — Input layer design (2026-12-20, step 08)
Threads, all blocking (no polling): `lico-gamepad` (gilrs `next_event_blocking`, epoll; timeout only while a direction repeats), `lico-guide` coordinator (channel `recv`, timeout only while the emergency combo is held) + one `lico-guide-pad` evdev reader per pad, `lico-ipc` (socket `accept`). Guide and the gamepad emergency combo come only from evdev so they work while a game has focus and while gamepad navigation is paused; gilrs ignores the Guide button. Steam Input's virtual pad (28de:11ff) is ignored, otherwise each press arrives twice. Pads are detected by BTN_SOUTH + ABS_X and no letter keys (ydotool's virtual device declares all keys). Keyboard keys arrive from the UI as Slint key text, converted in `input::keys` (Slint's documented codes, no UI dependency). Repeat and combo rules are pure state machines (`timing`) tested with fake `Instant`s. Deps: `gilrs` 0.11, `evdev` 0.13 (both small; libudev at runtime, already present on desktops).

## D019 — Single instance and `--action` (2026-12-20, step 08)
Unix socket `$XDG_RUNTIME_DIR/lico.sock` (user-only folder): the first lico serves it; a second `lico` sends `show` and exits; `lico --action exit-console|show|menu` sends one line and prints an error if lico isn't running. Stale sockets (crash) are detected by a failed connect and replaced. Commands arrive as `InputEvent::Remote` on the same channel as input. Gamepad input threads start only in console mode; IPC runs in both modes. Holding Select+Start also emits `Menu` (Start) before `EmergencyExit`: the UI should ignore that menu when the exit follows.

## D020 — Console UI architecture (2026-12-21, step 09)
Layout chosen by the user (form): library grid 6 per line + source filter chips + "recently played" row above that scrolls away; Ⓐ opens a full game page; Guide opens a left panel (library, settings, quit game, back to desktop, sleep/restart/shut down, power and quit always confirmed). All navigation rules live in a pure Rust state machine (`ui-console/src/state.rs`, unit-tested); Slint only renders properties and reports keys/clicks. Rust sends codes (source id, menu item, dialog kind, minutes, days) and Slint turns them into `@tr` texts, so every user string stays extractable. Events from other threads reach the UI through an mpsc channel plus a `pump` callback invoked with `upgrade_in_event_loop` (no timer/polling). Gamepad navigation is paused while a game runs unless the menu or a dialog is open.

## D021 — Console services and dev mode (2026-12-21, step 09)
New core traits: `GameControl` (launch/quit/running, one game at a time, `GameEvent` Started/Ended/Failed on a channel) and `PowerControl` (`PowerAction`). Power uses `systemctl suspend|reboot|poweroff` (`session::SystemdPower`): logind lets the active local user do it without a password; no new dependency. "Back to desktop" and the emergency exit quit lico until session switching exists (step 19). `--demo` uses an in-memory database seeded with invented titles, so the user's library is never touched.

## D022 — Desktop UI widgets and settings writing (2026-12-21, step 10)
Every Slint std-widgets style (fluent, cosmic, material, cupertino) tints widgets with the system accent read from the XDG portal (yellow on the user's KDE), and there is no API to turn it off; the charter allows only cyan. So the desktop UI uses ui-kit fields (`CheckBox`, `TextField`, `Choice`, `ActionButton`) built on raw elements; only `ScrollView` comes from std-widgets (neutral colors). Settings are written with `toml_edit` (format-preserving, parse+display features only, small) through `storage::config::set_values`, which re-parses the result and refuses a change that would break its section. Changes apply at the next console start (the running config is not reloaded).

## D023 — Game supervision (2026-12-21, step 11)
A game runs in its own process group and lico is a child subreaper (`prctl`, via `rustix`, no `unsafe`): many launchers (scripts, Wine) fork and exit, so the game is "running" until every process of the group has exited (`waitpid(-pgid)` until `ECHILD`), not just the first one. Quit sends SIGTERM to the group, then SIGKILL after `quit_game_timeout_s` (user choice: 10 s, configurable 1–120). Play sessions are written at start and end, so a crash of lico leaves at worst an open session. Game stdout/stderr go to `<cache>/last-game.log` (overwritten), never to lico's journal. Args and env are split shell-like but never run through a shell (no injection, paths with spaces work with quotes).

## D024 — Store-less editor, Wine/Proton choice, file dialogs (2026-12-21, step 11)
User choice: Wine/Proton = auto-detection plus a manual pick. The runner list shows Linux, every detected build (Wine in PATH, Proton in Steam folders, newest names first), then "other Wine" (program) and "other Proton" (folder). The selected detected build is stored by path, so it keeps working if the list changes. Proton runs as `proton run` with `STEAM_COMPAT_DATA_PATH` = prefix (default `<data>/prefixes/<id>`), like Steam does. File dialogs come from `kdialog`, else `zenity` (already on KDE/GNOME, no new Rust dependency; the xdg portal would need D-Bus + async crates); without either, the user types the path and a hint is shown. Store-less ids are `native:<slug of the title>` (accents folded, `-2`, `-3`… on clashes) and never change on rename.

