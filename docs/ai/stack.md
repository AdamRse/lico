# Stack and architecture (settled)

## Language and workspace
Rust stable, latest edition. Workspace crates (`crates/`):
| Crate | Role |
|---|---|
| `core` (package `lico-core`) | Domain model (Game, Source, Label, LaunchSpec…), service traits, business rules. No UI, no external I/O. |
| `storage` | SQLite (rusqlite) repositories + versioned migrations; TOML config; XDG paths. |
| `launchers` | `Launcher` impls: Steam, Heroic, emulator, native; process supervision. |
| `metadata` | `MetadataSource` chain and image cache. |
| `saves` | Save location (Ludusavi manifest + manual paths) and versioning. |
| `sync` | `RemoteStorage` impls (rsync over SSH first). |
| `session` | `SessionBackend` impls (dedicated session, fallback), mode switching, screens, sound and power mode of console mode. |
| `audio` | Sounds of console mode: embedded files, live mixing, PipeWire/PulseAudio output (D067). |
| `input` | Gamepad (gilrs) + keyboard → unified navigation actions; evdev Guide listener. |
| `ui-kit` | Slint theme tokens (Nocturne), fonts, shared components. |
| `ui-console` | Console mode UI. |
| `ui-desktop` | Small desktop management UI. |
| `app` | Binary `lico`: CLI, wiring, dependency injection. |
Default: plain threads, no async runtime (add `tokio` only if justified).

## UI
Slint, Skia renderer if possible, shared components between both UIs. Allowed effects: animations, state transitions, halos (blurred colored shadows), gradients, rotation/scale. Not allowed: shaders, particles, background blur. Charter: `design.md`.

## Input
gilrs (SDL mappings, Xbox pad first). Keyboard navigation always on (arrows, Enter, Esc, emergency exit shortcut). evdev listener for the Guide button (global menu / quit game). Bindings configurable.

## Storage
- SQLite: library, labels, smart filters, play sessions, small UI state (sort order). Versioned migrations, applied automatically at startup.
- TOML: hand-editable config (emulators, NAS, shortcuts, sources, API keys).
- XDG: `~/.config/lico`, `~/.local/share/lico`, `~/.cache/lico`.

## Console/desktop switching (two modes, chosen in settings)
- **Default — dedicated session**: a Wayland session "lico" (gamescope + lico) through the display manager. The desktop is closed, lico session opens; quitting returns to the desktop. Desktop apps are closed on switch; return takes ~5–15 s.
- **Fallback**: lico fullscreen on top of the desktop (unknown desktop or login screen, no gamescope, or switching broken by an update).
- Trait `SessionBackend`: `dedicated` for SDDM, Plasma Login Manager, GDM, LightDM and greetd/COSMIC (D068), and `fallback`. Use `loginctl` and freedesktop session files; what is special to a desktop (logout, lock screen) is data in `desktops.rs`, its main screen in `main_screen.rs`; screens of the console setup: Plasma only (D051). `switch_to` prepares the other mode, then lico quits (D035). One-shot autologin via a pkexec helper + a clean logout of the desktop, never `loginctl terminate-session` (D036, D045). Guide menu over a game: window remap in gamescope, KWin script in Plasma fallback (D037).
- Dev: `--windowed` mode and nested gamescope (`gamescope -- lico`). Only the real switch is tested manually.

## Launchers (`Launcher` trait, one impl per source)
- Steam: `steam -silent steam://rungameid/<id>`, store never shown.
- Heroic: direct launch via legendary / gogdl / nile, Heroic not opened. Each game runs in a systemd user scope (D028). Games on `GE-Proton-latest` use builds lico downloads itself (D064).
- Emulators: TOML profiles (one emulator + one platform) with templated command (`{rom}`, `{core}`…), run directly or through Flatpak; shipped templates are data, no emulator hardcoded (D029).
- Native / store-less: command + environment, optional Wine/Proton. Windows games bought on GOG are installed by lico from their offline installers, without Heroic, and become store-less games (D071); so are games in archives (D075) and those of other installers, opened in their window (D078). A known game is reinstalled, not duplicated (D079).

## Saves
Two coexisting locators: Ludusavi manifest (automatic) and user-defined/corrected paths (manual wins). Emulators: paths in their profile. Saves are versioned. Manifest: weekly download to `~/.cache/lico/ludusavi`, streamed parse (`saphyr-parser`), rules per game stored in the DB and resolved at use time through `PlacesProvider` (D039). Versions: `tar.gz` per snapshot (`tar` + `flate2`) in `<data>/lico/save-versions`, before/after each game launched by lico, last 10 kept (D040).

## NAS
Trait `RemoteStorage`: SFTP by default (own client over the system's `ssh`, works with an account limited to one folder), rsync over SSH, or a mounted folder (`folder`); key or encrypted password login (D070, D073). One folder on the NAS holds everything (`[nas] path`, D072). Never deletes on the destination, never replaces a newer file. Used for saves, store-less games, emulators, ROMs (D041). Saves: versions (+ `.info` sidecar) sent after each game by thread `lico-nas`, state per game in `nas_sync`, conflict = unknown newer NAS versions → user choice; games, ROMs, emulators, profiles and BIOS copied or installed on demand, with what is newer on each side (D042, D074).

## Artwork and metadata
Trait `MetadataSource`, priority chain: user override (always first) → local Steam/Heroic cache → SteamGridDB → IGDB. Local cache (`~/.cache/lico/artwork`, resized JPEGs); manual replacement in the desktop UI. API keys in user config, never in the repo. HTTP through the system `curl` (D033).

## Quality
`cargo fmt`, `cargo clippy -D warnings`, `cargo test` before each commit and in GitHub Actions CI. `tracing` logs. External tools mocked in tests.

## Distribution
`.deb` (cargo-deb) and `.tar.gz` + `install.sh`, built on Ubuntu 22.04 (glibc 2.35 and later, D069). No Flatpak (sandbox prevents session switching). Details: `release.md`.
