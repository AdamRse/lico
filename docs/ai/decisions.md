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
