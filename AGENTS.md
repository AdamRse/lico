# lico — Agent entry point

lico: Linux app that switches the PC between a gamepad-driven **console mode** and the normal **desktop mode**, and launches/manages games (Steam, Heroic, emulators, store-less games), saves and NAS backups. Rust + Slint. The owner is not a developer: you are the expert, explain choices simply.

## When told "Do step XX" (« Fais l'étape XX »)
1. Open `docs/ai/roadmap.md`, read **only** the step XX section (incl. its `Handoff` notes if any). Check its `Depends` steps are `DONE`; if not, stop and tell the user.
2. Read `docs/ai/workflow.md` and `docs/ai/conventions.md` (always).
3. Read only the other docs listed in the step's `Read` line, and only the code the step touches.
4. Follow `workflow.md` from start to finish.

## When told "Do B07" / work on the backlog (« Fais B07 »)
Read the entry in `docs/ai/backlog.md` (and its rules), then `workflow.md` + `conventions.md`, and follow `workflow.md` with the entry as the task. « Ajoute au backlog : … » = add an entry following the rules in `backlog.md`.

Any other request: same rules, pick the relevant docs from the map below.

## Doc map (`docs/ai/`)
| File | Content | Read when |
|---|---|---|
| `roadmap.md` | Ordered steps, status, handoffs | Every task (your step only) |
| `backlog.md` | Bugs and ideas after the roadmap (beta → 1.0 → later) | Backlog task, or the user reports a bug/idea |
| `workflow.md` | Mandatory task protocol | Every task |
| `conventions.md` | Code, tests, git, i18n rules | Every task |
| `vision.md` | Goals and features | Step requires it / scope doubt |
| `stack.md` | Technical decisions and architecture | Step requires it |
| `design.md` | Graphic charter "Nocturne" | Any UI work |
| `release.md` | Versioning, packaging, CI release | Release/packaging work |
| `decisions.md` | Log of decisions made by agents | Before changing an existing design choice; append yours |
| `manual-tests.md` | Checks only the user can do, still pending | When the user is present: run pending ones first |

## Hard rules
- Talk to the user **in French**. Code, comments, commits, AI docs: **English**.
- Never read `docs/history/` (archived, outdated). `docs/design/*.html` is a human preview: don't read it, use `design.md`.
- Decisions in `stack.md`/`design.md` are settled: don't change them without asking the user; log any approved change in `decisions.md`.
- Never commit if `scripts/check.sh` (fmt + clippy + tests) fails.
- Test real behaviour yourself (run the app, drive it, read logs, screenshots); ask the user to test only what you cannot do or judge yourself.
- Keep AI docs concise. When you change something a doc describes, update that doc in the same commit.
