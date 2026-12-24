# lico — Agent entry point

lico: Linux app that switches the PC between a gamepad-driven **console mode** and the normal **desktop mode**, and launches/manages games (Steam, Heroic, emulators, store-less games), saves and NAS backups. Rust + Slint. The owner is not a developer: you are the expert, explain choices simply.

## Where work comes from
- **An instruction in the discussion** (the usual case): the user's message is the task. It needs no backlog entry; if an existing entry covers it, use its details.
- **The backlog** (« Fais B07 »): the entry in `docs/ai/backlog.md` is the task.
- « Ajoute au backlog : … »: only add an entry, following the rules in `backlog.md`; don't start the work.

For any task that changes the repo:
1. Read `docs/ai/workflow.md` and `docs/ai/conventions.md` (always).
2. Find the files to change with `docs/ai/code-map.md`, pick in the map below the other docs the task needs, then read only the code it touches.
3. Follow `workflow.md` from start to finish.

Root docs for humans, in French: `README.md` (users, beginners: purpose, install, features) and `DEVELOPMENT.md` (developers: build, CLI options, release), `CHANGELOG.md` (what is new for users, text of the GitHub releases). Keep them up to date.

A simple question: start from `code-map.md`, read what is needed to answer correctly, change nothing.

## Doc map (`docs/ai/`)
| File | Content | Read when |
|---|---|---|
| `workflow.md` | Mandatory task protocol | Every task |
| `conventions.md` | Code, tests, git, i18n rules | Every task |
| `code-map.md` | Feature → files, how the UIs work, recipes ("add a setting", "add a source"…) | Any task that touches or explores the code |
| `decisions/` | Why choices were made, one file per area (`README.md` = areas and rules) | Before changing an existing design choice: titles of the area's file, then only the decisions concerned; append yours |
| `stack.md` | Technical decisions and architecture | The task touches architecture, a dependency, or how crates/backends fit together |
| `design.md` | Graphic charter "Nocturne" | Any UI work |
| `vision.md` | Goals and features | New feature, or doubt about the scope |
| `release.md` | Versioning, packaging, CI release | Release/packaging work |
| `changelog.md` | What to add to `CHANGELOG.md`, and how | The change can be noticed by users; before a release |
| `readme.md` | How to update `README.md` and its screenshots | A big feature, a screen shown in the README changed; before a release |
| `backlog.md` | Bugs and ideas (beta → 1.0 → later), handoffs | The task is an entry, resumes a handoff, or the user reports a bug/idea |
| `manual-tests.md` | Checks only the user can do, still pending | You touch an area listed there, or the user wants to run them |
| `roadmap.md` | History: what steps 01–25 built, up to the beta | Not by default: only if the code, `decisions/` and git history don't explain why something is as it is; then only the step concerned |

## Hard rules
- Talk to the user **in French** (`README.md` and `DEVELOPMENT.md` too). Code, comments, commits, AI docs: **English**.
- Never read `docs/history/` (archived, outdated). `docs/design/*.html` is a human preview: don't read it, use `design.md`.
- Decisions in `stack.md`/`design.md` are settled: don't change them without asking the user; log any approved change in `decisions/`.
- Never commit if `scripts/check.sh` (fmt + clippy + tests) fails.
- Test real behaviour yourself (run the app, drive it, read logs, screenshots); ask the user to test only what you cannot do or judge yourself.
- Keep AI docs concise. When you change something a doc describes, update that doc in the same commit.
