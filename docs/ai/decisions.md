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
