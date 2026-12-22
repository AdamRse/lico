# Backlog

Bugs to fix and ideas to add, from the 0.9 beta to 1.0 and beyond. Not every task comes from here: the user can also give instructions directly in the discussion (see `AGENTS.md`).

## Rules
- The user says « ajoute au backlog : … » → add one entry in the right section, in English, with the date: `- **B07** (2026-12-23) Short title — details, how to reproduce, user's words if useful.` IDs: `Bxx` bugs, `Ixx` ideas, never reused.
- The user says « Fais B07 » (or picks items) → follow `workflow.md` with the entry as the task. When done: delete the entry (git history keeps it), log design choices in `decisions/`.
- A task from the discussion gets an entry only if it stops before the end (`Handoff`, see `workflow.md`) or the user asks for one.
- Bugs before ideas unless the user says otherwise. Big ideas are split into several entries.
- `Before 1.0` lists what must be done before releasing `1.0.0`; the user decides when 1.0 comes.

## Bugs
- **B01** (2026-12-22) `/etc/sddm.conf` overrides lico's autologin — SDDM reads that file after `/etc/sddm.conf.d/`, so an `[Autologin]` section there makes the dedicated session fail (the desktop comes back). Only documented in the README; `SddmBackend::missing` could detect it and use the fallback.
- **B02** (2026-12-22) Slow return to the desktop — leaving the dedicated session shows a black screen for ~25–30 s: gamescope 3.16.24 hangs while closing (`libseat: Could not close device: Connection timed out`), then crashes. Idea: `lico-session` kills gamescope ~2 s after lico ended; needs a real test (session closed, NVIDIA).

## Ideas
- **I02** (2026-12-22) Choose the console screen — setting (both UIs) for the screen used by console mode; today: Plasma's main screen at switch time, or `-O` in `session.env` (D045). User: « J'ajouterai une option plus tard ».
- **I03** (2026-12-22) Dedicated session outside Plasma — needs a clean logout command per desktop (D045); other desktops use the fallback.
- **I01** (2026-12-21) Emulator updates — keep recent / in-development emulators up to date from lico where possible (Flatpak: `flatpak update <id>`; AppImages and others: research), else show how to update by hand; some emulators update themselves. More templates as emulators appear (one file in `crates/storage/templates/emulators`). See `decisions/launching.md` D029. Decide with the user (form); test the update path on one Flatpak emulator.

## Before 1.0
- **R01** Remaining manual tests — every entry still in `manual-tests.md` (real games, NAS, look and wording), run with the user.
- **R02** Resource audit — measure idle CPU (target ~0 %), RAM, startup time; fix regressions; document numbers in `decisions/` (see D034 for artwork memory).
- **R03** Release `1.0.0` — README without the beta notice, `scripts/release.sh 1.0`.
