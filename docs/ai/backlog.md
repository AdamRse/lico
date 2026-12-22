# Backlog

Bugs to fix and ideas to add, from the 0.9 beta to 1.0 and beyond. Not every task comes from here: the user can also give instructions directly in the discussion (see `AGENTS.md`).

## Rules
- The user says « ajoute au backlog : … » → add one entry in the right section, in English, with the date: `- **B07** (2026-12-23) Short title — details, how to reproduce, user's words if useful.` IDs: `Bxx` bugs, `Ixx` ideas, never reused.
- The user says « Fais B07 » (or picks items) → follow `workflow.md` with the entry as the task. When done: delete the entry (git history keeps it), log design choices in `decisions/`.
- A task from the discussion gets an entry only if it stops before the end (`Handoff`, see `workflow.md`) or the user asks for one.
- Bugs before ideas unless the user says otherwise. Big ideas are split into several entries.
- `Before 1.0` lists what must be done before releasing `1.0.0`; the user decides when 1.0 comes.

## Bugs
- **B07** (2026-12-23) Mouse cursor stays visible in the middle of some games — seen by the user with REANIMAL (Heroic/GOG, Proton). Wanted: hide it completely, without moving it. Lead: KWin's built-in `hidecursor` effect (off by default; `isEffectSupported` is true on the user's PC), loaded while a game runs through D-Bus (`org.kde.KWin /Effects`, `loadEffect`/`unloadEffect`) as a `GameHooks` like `session::fullscreen`; leave it as it was if the user already enabled it, restore it after a lico crash. The cursor should come back when the mouse moves (mouse games). To check: the delay before hiding (5 s by default?) and whether it hides if the mouse never moved. Dedicated session: gamescope `--hide-cursor-delay`.

## Ideas
- **I07** (2026-12-23) Script updating the installed lico with the local dev version — new file in `scripts/`: release build, `.deb` (`cargo deb`, see `scripts/package.sh`), install over the current one (the version number is often the same: must reinstall anyway), restart lico as it was running (`--background --replace`). User data and config untouched; asks for the password (sudo) only to install; refuses to stop lico while a game runs. Document it in `DEVELOPMENT.md`.
- **I06** (2026-12-23) Steam games start with Steam invisible — the user wants neither Steam's interface nor its launch popup (« Il faut que ce soit invisible »), as Playnite did. Steam still runs in the background, already asked with `-silent` (D025): first reproduce which windows show, with Steam closed and already running. Hide the launch popup, for example with a KWin script (like `session::fullscreen`); if impossible, keep it behind lico's window in console mode (loading screen, D060). Windows waiting for an answer (cloud conflict, licence, login, error) must stay reachable, else the game looks stuck: find how to tell them apart. Check the dedicated session (gamescope, no KWin) too.
- **I05** (2026-12-22) Ajouter l'activation du mode performance (Au moment de fermer lico, on revient au mode utilisé avant l'activation de lico).
- **I04** (2026-12-22) Dedicated session without gamescope — KWin alone (`kwin_wayland` running lico) could light a TV that gamescope leaves black on NVIDIA (D052, D056), with the desktop really closed. Small gain expected on the user's PC (Plasma: ~0.2 GB of video memory out of 8); worth it if a heavy game lacks smoothness. Needs tests with the user (session closed).
- **I03** (2026-12-22) Dedicated session outside Plasma — needs a clean logout command per desktop (D045); other desktops use the fallback.
- **I01** (2026-12-21) Emulator updates — keep recent / in-development emulators up to date from lico where possible (Flatpak: `flatpak update <id>`; AppImages and others: research), else show how to update by hand; some emulators update themselves. More templates as emulators appear (one file in `crates/storage/templates/emulators`). See `decisions/launching.md` D029. Decide with the user (form); test the update path on one Flatpak emulator.

## Before 1.0
- **R01** Remaining manual tests — every entry still in `manual-tests.md` (real games, NAS, look and wording), run with the user.
- **R02** Resource audit — measure idle CPU (target ~0 %), RAM, startup time; fix regressions; document numbers in `decisions/` (see D034 for artwork memory).
- **R03** Release `1.0.0` — README without the beta notice, `scripts/release.sh 1.0`.
