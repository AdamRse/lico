# Decisions — Theme, Slint, i18n, console and desktop UI, input

## D002 — Graphic charter "Nocturne" (2026-12-20, setup)
Chosen by the user among 10 proposals (night blue + cyan). The charter covers colors and shapes only; layouts are designed per feature. Spec: `design.md`.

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

## D049 — UI code layout (2026-12-22, cleanup)
Desktop: one folder per section, every section talks to Slint through its own global (no properties relayed by `DesktopWindow`), shared `bind.rs` and `picker.rs`; a rescan goes through `Library::rescan` whatever the section. Console: `state/` and `shell/` split by responsibility. Desktop wiring is tested headless with `i-slint-backend-testing` (dev-dependency only, already used by Slint; pinned to Slint's exact version, bump both together).

## D067 — Sounds, intro and disc of console mode (2026-12-23, user request)
The user supplied the sounds and asked for a 5 s intro and a CD as loader.
- **Crate `audio`** behind core's `SoundPlayer`: the UI sends a `Cue`, never a file name. The console compares its state before and after a button press (`Focus`), so every present and future list tics without code of its own.
- **`pulseaudio` crate** (pure Rust, speaks to PipeWire and PulseAudio): nothing to install for users or CI, and lico already relies on `pactl`. Rejected: `rodio`/`cpal` (need ALSA's development package to build and libasound to run), starting `pw-play` for each sound (late, no mixing or fades).
- **Own mixer** (~200 lines): random loading sounds are drawn while playing, 0.6 to 2.5 s between two starts, so they may overlap. It counts frames: no timer.
- **Ogg Vorbis in the binary** (~0.5 MB instead of 5.5 MB of WAV), decoded by `lewton`. The two interface sounds stay in memory; the others are decoded when needed, then freed. Silence at the start was cut (85 ms on the tic).
- **Resources**: two threads (ours, the client's), blocked when idle. After 2 s of silence the stream is paused, so the sound card can sleep while a game runs. Measured: ~1.5 % of a core while playing, 0 % otherwise.
- **Intro start**: 150 ms after the window has the focus, 1.5 s at most without it. Slint's rendering notifier, the obvious signal, is never called with Skia on Vulkan.
- `[ambience]` in `config.toml`: `sound_volume` (0 = no sound, no thread), `intro`. Not in the desktop settings (not asked).
- Checked in a headless gamescope, with a recording of the sound output. **Warning for such tests**: use `--windowed` or `--demo`; without them lico really asks SDDM to switch the user's session.
