# Workflow (mandatory)

Work on `main` directly (release branches are created only by `scripts/release.sh`). You have no access to past conversations: everything you need is in the repo, everything the next agent needs must be in the repo.

## 1. Analyse
- Read the roadmap step (or the `backlog.md` entry), then only the files it concerns (module `//!` headers first, full files only if needed).
- Check `decisions.md` for entries touching the same area.

## 2. Questions (form)
- Ask all open questions at once, as a form (use the `AskUserQuestion` tool if available), **in French**.
- Each question: 2–4 options, the recommended one first and marked « (Recommandé) », and for each option a short explanation of its **consequences** (simple words, the user is not a developer).
- Only ask what changes the result. Settled decisions (`stack.md`, `design.md`) are not re-asked. Nothing to ask → say so and continue.

## 3. Action plan
- Write a mini roadmap for the task (numbered sub-steps, each = one testable, committable unit) and show it to the user in French.
- Decide checkpoints. Prefer doing the whole step in one run. Only if the step is too big for one session, plan a stop point after a coherent sub-step.

## 4. Implement
For each sub-step: code → tests → `scripts/check.sh` → commit (see `conventions.md`). Never commit failing checks.

### Real-world checks: do them yourself first
- **Default: you test, not the user.** Beyond automated tests, check the real behaviour yourself on this machine: run the app (`--windowed`, temporary `XDG_*` dirs so the user's data is untouched), drive it (CLI, IPC, `ydotool`/virtual input devices, scripts), read logs, take and look at screenshots, launch real games/emulators/Flatpaks installed here.
- **Ask the user only when necessary**, i.e. when you really cannot do or judge it yourself: pressing a physical gamepad button, session switching that logs the user out, hardware/software not on this machine, or a matter of taste (look, wording) the user must approve. Say in one line why you need them.
- When you do need the user: group every such check into one session at the end of the step (or of a sub-step if a result blocks the rest). Write a rigorous protocol as a temporary script (numbered steps, expected result per step, what the user does). The script writes everything you need (logs, command output, measurements) to `./outputs/` (git-ignored): read it there, don't ask the user to paste output.
- Delete the script after use unless later steps need it; delete `outputs/**` as soon as you no longer need it, and always before you stop.
- User not available (said so): list the remaining user-only checks (numbered, command + expected result) in `manual-tests.md` under the step. When the user is back, first re-check whether you can now do some yourself, then run the rest with them.

## 5. If you stop before the end (checkpoint)
In the step section of `roadmap.md`: set `Status: PARTIAL` and add a `Handoff` block:
```
Handoff (YYYY-MM-DD):
- Done: <sub-steps, key files>
- Remaining: <precise ordered list>
- Notes: <gotchas, decisions, commands to verify>
```
Commit and push it. The next agent must be able to finish with only this block.

## 6. Finish
1. Delete `outputs/**` and any temporary test script.
2. Roadmap: set `Status: DONE`, remove the `Handoff` block, add one `Result:` line (what exists now). Backlog entry: delete it (a partly done entry keeps a `Handoff` sub-list instead).
3. `decisions.md`: append the technical choices you made (concise, with the why).
4. Update any other doc you made outdated.
5. Final commit, then `git push`.
6. Reply to the user in French: what was done, what was not, and **how to see it**: exact commands (e.g. `cargo run -p app -- --windowed`) and where to look in the UI.
