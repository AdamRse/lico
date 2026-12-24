# Backlog

Bugs to fix and ideas to add, from the 0.9 beta to 1.0 and beyond. Not every task comes from here: the user can also give instructions directly in the discussion (see `AGENTS.md`).

## Rules
- The user says « ajoute au backlog : … » → add one entry in the right section, in English, with the date: `- **B07** (2026-12-23) Short title — details, how to reproduce, user's words if useful.` IDs: `Bxx` bugs, `Ixx` ideas, never reused (used ones: `git log -p --all -- docs/ai/backlog.md | grep -oE '\b[BI][0-9]{2}\b' | sort -u`).
- The user says « Fais B07 » (or picks items) → follow `workflow.md` with the entry as the task. When done: delete the entry (git history keeps it), log design choices in `decisions/`.
- A task from the discussion gets an entry only if it stops before the end (`Handoff`, see `workflow.md`) or the user asks for one.
- Bugs before ideas unless the user says otherwise. Big ideas are split into several entries.
- `Before 1.0` lists what must be done before releasing `1.0.0`; the user decides when 1.0 comes.

## Bugs

## Ideas
- **I01** (2026-12-21) Emulator updates — keep recent / in-development emulators up to date from lico where possible (Flatpak: `flatpak update <id>`; AppImages and others: research), else show how to update by hand; some emulators update themselves. More templates as emulators appear (one file in `crates/storage/templates/emulators`). See `decisions/launching.md` D029. Decide with the user (form); test the update path on one Flatpak emulator.

## Before 1.0
- **R01** Remaining manual tests — every entry still in `manual-tests.md` (real games, NAS, look and wording), run with the user.
- **R02** Resource audit — measure idle CPU (target ~0 %), RAM, startup time; fix regressions; document numbers in `decisions/` (see D034 for artwork memory). First numbers in D080 (startup and idle CPU are fine); remaining: RAM on the real screen, idle CPU with a gamepad and the NAS, big library.
- **R03** Release `1.0.0` — README without the beta notice, `scripts/release.sh 1.0`.
