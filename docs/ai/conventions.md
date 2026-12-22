# Conventions

## Architecture
- Cargo workspace, crates under `crates/`. Dependency direction: `app` → (`ui-*`, adapters) → `core`. `core` has no UI, no I/O to external tools; it holds the domain model and the service traits.
- Every external dependency (Steam, Heroic, rsync, gamescope, SDDM, filesystem layout, clock, process spawning) sits behind a trait so tests use mocks. One implementation per source/backend (`Launcher`, `SessionBackend`, `RemoteStorage`, `MetadataSource`, …).
- Nothing hardcoded: paths, commands, emulators, bindings, timeouts come from config (TOML) or the DB with sensible defaults in one place.
- Extensibility first: adding a source/backend/option = adding one module + registering it, no edits scattered across the code.
- Design patterns where they help (strategy via traits, registry, repository for DB access). No premature abstraction beyond that.

## Code readable by agents
- Each file starts with a header (`//!`, `//` in Slint; 2–4 lines): first sentence = purpose (shown by `scripts/map.sh`), then main types and what it must not do. Agents read headers before bodies.
- A new kind of extension, or a moved file: update `code-map.md`.
- Small files (aim < 300 lines, 450 refused by `scripts/check-structure.sh`), one responsibility per module, explicit names, no clever macros.
- Public items get a one-line `///` doc. Comments explain *why*, not *what*.

## Rust
- Stable toolchain, latest edition. `cargo fmt`; `cargo clippy --all-targets -- -D warnings`.
- Errors: `thiserror` in libraries, `anyhow` only in the binary. No `unwrap()`/`expect()` outside tests except proven invariants (comment why).
- Concurrency: plain threads + channels. `tokio` only if justified in `decisions/`.
- Logging: `tracing` (`debug!` for detail, `info!` for lifecycle, `warn!/error!` with context).

## Resources (hard requirement)
lico must stay very light: no polling loops (block on events/channels), lazy loading, image cache at display size, no background work when idle. Mention resource impact in `decisions/` for any new dependency or thread.

## UI
- All user-facing strings through Slint `@tr(...)` (gettext), English source, French catalog required. After changing strings: `scripts/i18n.sh`, then translate the empty `msgstr` in `i18n/fr/LC_MESSAGES/*.po`. No hardcoded text (only exception: the tray menu, D053).
- Colors, radii, fonts, motion only from the theme tokens (`design.md`), never literal values in components.
- Console mode: everything reachable by gamepad **and** keyboard; emergency exit shortcut always active.

## Tests
- Unit tests next to the code; integration tests in `crates/<name>/tests/`. Mock external tools via the traits.
- Keep context small: run the targeted crate/test first (`cargo test -p <crate> <filter> -q`), read only failing output.
- Real-world checks are done by the agent itself whenever possible (see `workflow.md` § Real-world checks); the user tests only what the agent cannot. Real session switching logs the user out, so it is checked with the user; if the user is away, list it in `manual-tests.md`.

## Git
- Before each commit: `scripts/check.sh` must pass (fmt check, clippy, tests).
- Conventional Commits in English: `feat(launchers): add Steam launcher`, `fix:`, `refactor:`, `test:`, `docs:`, `ci:`, `chore:`.
- One sub-step = one commit. Never commit secrets (API keys live in user config only).
