# Workflow (mandatory)

The task is the user's instruction in the discussion, or a `backlog.md` entry. Scale the protocol to it: a small, clear fix needs no form and only a one-line plan; checks, commits and docs always apply.

Work on `master` directly (release branches are created only by `scripts/release.sh`). You have no access to past conversations: everything you need is in the repo, everything the next agent needs must be in the repo.

## 1. Analyse
- Locate the files with `code-map.md` and `scripts/map.sh <crate>`; read headers first, full files only if needed. Other docs: map in `AGENTS.md`.
- Decisions of the area: list the titles (`grep "^## " docs/ai/decisions/<area>.md`), then read only those your change touches. `roadmap.md` is history: open it only if that is not enough.

## 2. Questions (form)
- Ask all open questions at once, as a form (use the `AskUserQuestion` tool if available), **in French**.
- Each question: 2–4 options, the recommended one first and marked « (Recommandé) », and for each option a short explanation of its **consequences** (simple words, the user is not a developer).
- Only ask what changes the result. Settled decisions (`stack.md`, `design.md`) are not re-asked. Nothing to ask → say so and continue.

## 3. Action plan
- Write a short plan for the task (numbered sub-steps, each = one testable, committable unit) and show it to the user in French.
- Decide checkpoints. Prefer doing the whole task in one run. Only if it is too big for one session, plan a stop point after a coherent sub-step.

## 4. Implement
For each sub-step: code → tests → `scripts/check.sh` → commit (see `conventions.md`). Never commit failing checks.

### Real-world checks: do them yourself first
- **Default: you test, not the user.** Beyond automated tests, check the real behaviour yourself on this machine: run the app (`--windowed`, temporary `XDG_*` dirs so the user's data is untouched), drive it (CLI, IPC, `ydotool`/virtual input devices, scripts), read logs, take and look at screenshots, launch real games/emulators/Flatpaks installed here.
- **Ask the user only when necessary**, i.e. when you really cannot do or judge it yourself: pressing a physical gamepad button, session switching that logs the user out, hardware/software not on this machine, or a matter of taste (look, wording) the user must approve. Say in one line why you need them.
- When you do need the user: group every such check into one session at the end of the task (or of a sub-step if a result blocks the rest). Write a rigorous protocol as a temporary script (numbered steps, expected result per step, what the user does). The script writes everything you need (logs, command output, measurements) to `./outputs/` (git-ignored): read it there, don't ask the user to paste output.
- Delete the script after use unless later work needs it; delete `outputs/**` as soon as you no longer need it, and always before you stop.
- User not available (said so): list the remaining user-only checks (numbered, command + expected result) in `manual-tests.md` under the feature concerned. When the user is back, first re-check whether you can now do some yourself, then run the rest with them.

## 5. If you stop before the end (checkpoint)
Under the entry in `backlog.md`, add a `Handoff` sub-list. Task given in the discussion, without an entry: create one first (rules in `backlog.md`), so the next agent finds it.
```
Handoff (YYYY-MM-DD):
- Done: <sub-steps, key files>
- Remaining: <precise ordered list>
- Notes: <gotchas, decisions, commands to verify>
```
Commit and push it. The next agent must be able to finish with only this block.

## 6. Finish
1. Delete `outputs/**` and any temporary test script.
2. If a backlog entry covers the task: delete it (a partly done entry keeps its `Handoff` sub-list instead). Bugs or ideas found on the way and not handled: offer them to the user for the backlog.
3. `decisions/`: add the technical choices you made to the area's file (concise, with the why).
4. Users would notice the change: add a point to `CHANGELOG.md` (`changelog.md`); big feature or changed screen: also the README (`readme.md`). Update any other doc you made outdated.
5. Final commit, then `git push`.
6. Reply to the user in French: what was done, what was not, and **how to see it**: exact commands (e.g. `cargo run -p app -- --windowed`) and where to look in the UI.
