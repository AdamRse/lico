# Decisions — Repo, crates, CI, quality, AI docs and workflow

## D001 — AI docs layout (2026-12-20, setup)
`AGENTS.md` is the single entry point (`CLAUDE.md` imports it); all agent docs in `docs/ai/`. Original brief archived in `docs/history/` and must not be read: its content was rewritten into `vision.md`, `stack.md`, `workflow.md`, `conventions.md`, `release.md`.

## D003 — Extra crates `input` and `ui-kit` (2026-12-20, setup)
Added to the crate list of the brief: `input` isolates gilrs/evdev from the UI; `ui-kit` holds the shared Slint theme and components used by both UIs.

## D005 — `core` crate package named `lico-core` (2026-12-20, step 01)
`core` is Rust's built-in crate name; a package with that name shadows it and breaks `::core` paths used by macros. Folder stays `crates/core`, import as `lico_core`. Other crates keep their short names.

## D006 — Workspace setup details (2026-12-20, step 01)
Edition 2024 (latest stable), resolver 3. Dependencies are declared in `[workspace.dependencies]` only when first used: Cargo now warns on unused deps (`cargo::unused_dependencies`), which fails `-D warnings` workflows. Workspace lints: `unsafe_code = forbid`, clippy `unwrap_used`/`expect_used` (allowed in tests via `clippy.toml`). Release profile: thin LTO, stripped (smaller binary). Log filter priority: `--log-level` > `$RUST_LOG` > `info`. `tracing-subscriber` without default features (lighter).

## D007 — CI setup (2026-12-20, step 02)
Single Ubuntu job running `scripts/check.sh`, so local and CI checks are identical. System deps installed up front (fontconfig, freetype, xkbcommon, wayland, X11, GL, udev, sqlite) to avoid CI breaking when Slint/gilrs/rusqlite land. Cache via `Swatinem/rust-cache`. Check status without `gh`: `curl -s https://api.github.com/repos/AdamRse/lico/actions/runs?per_page=1`.

## D010 — Errors and mocks (2026-12-20, step 03)
Single `CoreError` (thiserror) for traits; adapters wrap failures with `CoreError::backend(context, err)`. Mocks live in `lico_core::testing`, enabled by feature `testing` (other crates: `lico-core = { workspace/path, features = ["testing"] }` in dev-deps); core's own integration tests use a self dev-dependency. New deps: `thiserror` (compile-time only), `tracing` in core. The app's CLI `Mode` must map to `lico_core::model::Mode` when wiring.

## D031 — Agents test real behaviour themselves (2026-12-21, workflow)
User choice: agents run the real-world checks themselves (app run with temporary `XDG_*` dirs, scripted input, logs, screenshots, real games on this machine); the user tests only what an agent cannot do or judge (physical gamepad buttons, logout-causing session switches, missing hardware, look/wording approval), grouped in one session per step. Rules in `workflow.md` § Real-world checks.

## D043 — Beta 0.9.0 first, then a backlog instead of a roadmap (2026-12-22, planning)
User choices (form): release a beta before 1.0, numbered `0.9.0` (the release script works unchanged; `release.yml` publishes every `0.x` as a GitHub pre-release), then `0.9.y` fixes until `1.0.0`. Step 25 became "Beta release 0.9.0" (steps 18–19 manual tests with the user, French README marked beta, release); after it the roadmap is closed and work goes through `docs/ai/backlog.md` (bugs `Bxx`, ideas `Ixx`, `Before 1.0` items `Rxx`), a file in the repo so agents read it directly. Moved to the backlog: the other pending manual tests (R01), the resource audit (R02, before 1.0), emulator updates (I01, was step 26).

## D047 — Work from the discussion or the backlog, roadmap as history (2026-12-22, AI docs)
User choice, completes D043: a task is an instruction in the discussion or a backlog entry; agents pick the docs the task needs from the map in `AGENTS.md`. `roadmap.md` stays in `docs/ai/` (not `docs/history/`, which is never read) but is opened only when needed and no longer updated. An unfinished discussion task gets a backlog entry to hold its handoff.

## D048 — Repo organised for low-context work (2026-12-22, cleanup)
User goal: agents find what to change without reading much. `code-map.md` gives feature → files and recipes; file lists are generated from the headers (`scripts/map.sh`), so they cannot go stale. The decisions log is split by area. `scripts/check-structure.sh` (in `check.sh`) refuses a source file without header or over 450 lines, and doc paths or decision ids that do not exist.

## D057 — README for newcomers, developer part in `DEVELOPMENT.md` (2026-12-22, docs)
User choice: the README addresses non-technical users (purpose, install, features with screenshots); build, CLI options and release go to `DEVELOPMENT.md` at the root. Both in French. The developer part is there for forks: don't invite contributions, and don't write that they are refused either (user choice). Screenshots (`docs/images/*.webp`, 1600 px at most) show an invented library with generated covers: no private data, no copyrighted artwork. Taken in a nested `kwin_wayland --virtual` with a temporary `HOME`, so the user's desktop is untouched. The packages ship the README without the images (alt text shown): not worth the size.

## D080 — Audit of the whole repo: only the friction removed (2026-12-24, user request)
- `scripts/check.sh` runs its checks at the same time (tests in three `cargo test` runs, same tests as one) and `check-structure.sh` no longer starts processes per file: 10 s instead of 20–23 s when nothing has to be rebuilt.
- Decisions are read by title first: the files of `session` and `launching` are near 20 KB.
- Left as is, on purpose: crates, file layout and running code. Measured (release, 1080p virtual screen, 3 Steam games): first image 0.21–0.35 s after the start, idle CPU 0.1–0.2 %, a cover or wide image shown again ~1 µs (Slint's cache). No optimisation there is worth more code.

## D082 — Screenshots of the README taken by a script (2026-12-24, user request)
The first ones (D057) were made by hand and their tools lost: the library picture was outdated two days later. `scripts/screenshots.sh` rebuilds everything: `bwrap` sandbox (empty home `/home/alex`, no network), virtual KWin per picture, invented library with drawn covers, keys and clicks through KWin's fake input protocol. Python with Pillow, for agents only: not built, not shipped, not in CI (needs Plasma). Rejected: `--demo` (no covers, nothing to install, no NAS), `ydotool` (would act on the user's desktop).
