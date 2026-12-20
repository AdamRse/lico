# Workflow (mandatory)

Work on `main` directly (release branches are created only by `scripts/release.sh`). You have no access to past conversations: everything you need is in the repo, everything the next agent needs must be in the repo.

## 1. Analyse
- Read the roadmap step, then only the files it concerns (module `//!` headers first, full files only if needed).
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
1. Roadmap: set `Status: DONE`, remove the `Handoff` block, add one `Result:` line (what exists now).
2. `decisions.md`: append the technical choices you made (concise, with the why).
3. Update any other doc you made outdated.
4. Final commit, then `git push`.
5. Reply to the user in French: what was done, what was not, and **how to see it**: exact commands (e.g. `cargo run -p lico -- --windowed`) and where to look in the UI.
