# Backlog

Bugs to fix and ideas to add, from the 0.9 beta to 1.0 and beyond. Not every task comes from here: the user can also give instructions directly in the discussion (see `AGENTS.md`).

## Rules
- The user says « ajoute au backlog : … » → add one entry in the right section, in English, with the date: `- The user says « Fais B07 » (or picks items) → follow `workflow.md` with the entry as the task. When done: delete the entry (git history keeps it), log design choices in `decisions/`.
- A task from the discussion gets an entry only if it stops before the end (`Handoff`, see `workflow.md`) or the user asks for one.
- Bugs before ideas unless the user says otherwise. Big ideas are split into several entries.
- `Before 1.0` lists what must be done before releasing `1.0.0`; the user decides when 1.0 comes.

## Bugs

## Ideas
- **I08** (2026-12-23) Proton versions managed silently by lico — download recent GE-Proton builds in the background, keep several, and use them for Heroic games without the user having to do anything.
  - **Why**: Heroic's `GE-Proton-latest` is only updated by hand in its Wine manager, and lico launches games without opening Heroic, so nobody sees the update. On the user's PC (2026-12-23) that folder holds GE-Proton10-34 (March 2026) while 11-19 is out; REANIMAL, IXION, Alba and Desperados all use it. REANIMAL (Unreal 5.4, DX12) has frame drops; old Proton is a suspect, not proven.
  - **Scope**: Heroic games set to `GE-Proton-latest` = automatic. A precise build chosen in Heroic is respected. Steam games excluded (Steam manages its own). Store-less games: lico's builds appear in the runner list (`launchers/src/runners.rs`), never changed automatically.
  - **Problems → solutions**:
    1. *New builds can be broken* (11-15: rendering bug, 11-18: missing patches, both marked "do not use" by their author) → take the newest stable release that is at least 7 days old and whose notes carry no withdrawal warning ("do not use"); re-read the notes of the installed build at each check, and leave a build withdrawn later.
    2. *Each change can rebuild shaders* (stutters for a while) → at most one change per 30 days, except to leave a withdrawn build.
    3. *A new build can break one game* → per-game choice in lico: automatic (default), or a pinned build; one action "back to the previous version" which also pins it. Keep the current and previous builds, plus every pinned one.
    4. *A newer Proton upgrades the prefix, going back is not guaranteed* → copy the prefix before a game's first launch with a new build (0.7–0.9 GB each here), keep one copy per game; show it as a step of the loading screen. Going back restores the copy but must keep the newer saves (they can be inside the prefix: use the `saves` versions). Check what Proton really does on a downgrade, and when Heroic itself starts the game with its older build.
    5. *Disk space* (download ~600 MB, ~1.4 GB unpacked; `/home` had 34 GB free, 97 % full) → check the free space before downloading and before copying a prefix, skip and log if short; remove builds no game uses.
    6. *Corrupted or partial download* → check the release's `.sha512sum`, unpack in a temporary folder on the same disk, check `proton` is there, then rename; clean leftovers at start. Refuse archive entries leaving the folder.
    7. *Must stay unnoticed* → check at most once a day, in a low-priority thread, never download or unpack while a game runs (pause or cancel if one starts), never delay a launch: a build becomes active at the next launch. Offline or GitHub error = keep the current build, log, retry later.
    8. *Heroic's folder belongs to Heroic* → own folder `<data>/proton/<version>`; at launch replace only the `proton` path in the wrapper (`heroic/launch.rs`). No build of ours yet = Heroic's, as today.
  - **Technical hints**: GitHub releases API of `GloriousEggroll/proton-ge-custom` (x86_64 asset; generic User-Agent, no personal data). See how `crates/saves/src/update.rs` downloads the Ludusavi manifest; `flate2`, `tar`, `sha2` are already dependencies. The choice of build (age, warning, 30 days, pins, what to delete) = pure, tested functions with the date passed in. The libxkbcommon preload (D059) must still work with 11.x (gamepad).
  - **UI**: silent, no notification. Desktop only: a switch "manage Proton automatically" in the settings (on by default), the version used, the per-game choice in the game's sheet.
  - **To settle with the user** (form): wording and place of the per-game choice. The 7 days, 30 days and "one previous build" were proposed to the user, who asked to follow them. Log the change to D027 (lico no longer always uses Heroic's build) in `decisions/launching.md`.
  - **Done when**: on this PC, a build is installed by itself, REANIMAL runs with it with the gamepad working, going back works with the saves kept, and frame times (MangoHud log, same scene, second run) are compared between 10-34 and the new build.
- **I05** (2026-12-22) Ajouter l'activation du mode performance (Au moment de fermer lico, on revient au mode utilisé avant l'activation de lico).
- **I04** (2026-12-22) Dedicated session without gamescope — KWin alone (`kwin_wayland` running lico) could light a TV that gamescope leaves black on NVIDIA (D052, D056), with the desktop really closed. Small gain expected on the user's PC (Plasma: ~0.2 GB of video memory out of 8); worth it if a heavy game lacks smoothness. Needs tests with the user (session closed).
- **I03** (2026-12-22) Dedicated session outside Plasma — needs a clean logout command per desktop (D045); other desktops use the fallback.
- **I01** (2026-12-21) Emulator updates — keep recent / in-development emulators up to date from lico where possible (Flatpak: `flatpak update <id>`; AppImages and others: research), else show how to update by hand; some emulators update themselves. More templates as emulators appear (one file in `crates/storage/templates/emulators`). See `decisions/launching.md` D029. Decide with the user (form); test the update path on one Flatpak emulator.

## Before 1.0
- **R01** Remaining manual tests — every entry still in `manual-tests.md` (real games, NAS, look and wording), run with the user.
- **R02** Resource audit — measure idle CPU (target ~0 %), RAM, startup time; fix regressions; document numbers in `decisions/` (see D034 for artwork memory).
- **R03** Release `1.0.0` — README without the beta notice, `scripts/release.sh 1.0`.
