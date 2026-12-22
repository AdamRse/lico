# Backlog

Bugs to fix and ideas to add, from the 0.9 beta to 1.0 and beyond. Not every task comes from here: the user can also give instructions directly in the discussion (see `AGENTS.md`).

## Rules
- The user says « ajoute au backlog : … » → add one entry in the right section, in English, with the date: `- **B07** (2026-12-23) Short title — details, how to reproduce, user's words if useful.` IDs: `Bxx` bugs, `Ixx` ideas, never reused.
- The user says « Fais B07 » (or picks items) → follow `workflow.md` with the entry as the task. When done: delete the entry (git history keeps it), log design choices in `decisions/`.
- A task from the discussion gets an entry only if it stops before the end (`Handoff`, see `workflow.md`) or the user asks for one.
- Bugs before ideas unless the user says otherwise. Big ideas are split into several entries.
- `Before 1.0` lists what must be done before releasing `1.0.0`; the user decides when 1.0 comes.

## Bugs
Seen together on 2026-12-22 at 23:05, with REANIMAL (`gog:1209105161`, Heroic, GE-Proton, Unreal Engine) in console mode, fallback session on Plasma Wayland, Xbox One S pad. B05 and B06 may share a cause (window state or focus): look at them together.
- **B04** (2026-12-22) No feedback while a game starts — the game took ~20 s to appear and nothing showed that it was starting. Wanted: show on the interface where the launch is at, and show « Quitter le jeu » only once the game has really started. Lead: `shell/effects.rs` calls `set_running` as soon as the process is spawned, so `game-page.slint` shows "Quit game" at once; a "starting" state is missing.
- **B05** (2026-12-22) Game not fullscreen, the Plasma panel stays visible — the user wants games to be fullscreen every time ("systématiquement"). Alt+Tab to the game and clicking in its window changed nothing. Facts: the game's `GameUserSettings.ini` has `FullscreenMode=1` (borderless in Unreal) at 1920x1080; Heroic's Wine Wayland is off, so the game should be an XWayland window. Lead (not checked): KWin may not see the window as fullscreen; `session::kwin` already runs KWin scripts.
- **B06** (2026-12-22) Gamepad works in lico but not in the game — Alt+Tab to the game and clicking in its window changed nothing. The pad was still read by lico during the game (the combo closed it at 23:06:16). Cause unknown; to compare: same game started from Heroic, another Proton game started from lico.

## Ideas
- **I05** (2026-12-22) Ajouter l'activation du mode performance (Au moment de fermer lico, on revient au mode utilisé avant l'activation de lico).
- **I04** (2026-12-22) Dedicated session without gamescope — KWin alone (`kwin_wayland` running lico) could light a TV that gamescope leaves black on NVIDIA (D052, D056), with the desktop really closed. Small gain expected on the user's PC (Plasma: ~0.2 GB of video memory out of 8); worth it if a heavy game lacks smoothness. Needs tests with the user (session closed).
- **I03** (2026-12-22) Dedicated session outside Plasma — needs a clean logout command per desktop (D045); other desktops use the fallback.
- **I01** (2026-12-21) Emulator updates — keep recent / in-development emulators up to date from lico where possible (Flatpak: `flatpak update <id>`; AppImages and others: research), else show how to update by hand; some emulators update themselves. More templates as emulators appear (one file in `crates/storage/templates/emulators`). See `decisions/launching.md` D029. Decide with the user (form); test the update path on one Flatpak emulator.

## Before 1.0
- **R01** Remaining manual tests — every entry still in `manual-tests.md` (real games, NAS, look and wording), run with the user.
- **R02** Resource audit — measure idle CPU (target ~0 %), RAM, startup time; fix regressions; document numbers in `decisions/` (see D034 for artwork memory).
- **R03** Release `1.0.0` — README without the beta notice, `scripts/release.sh 1.0`.
