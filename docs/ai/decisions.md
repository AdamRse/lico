# Decisions log

Append-only. One entry per decision, newest last. Format:
`## D### — Title (YYYY-MM-DD, step XX)` then 1–4 lines: choice, why, consequences/rejected alternatives.

## D001 — AI docs layout (2026-12-20, setup)
`AGENTS.md` is the single entry point (`CLAUDE.md` imports it); all agent docs in `docs/ai/`. Original brief archived in `docs/history/` and must not be read: its content was rewritten into `vision.md`, `stack.md`, `workflow.md`, `conventions.md`, `release.md`.

## D002 — Graphic charter "Nocturne" (2026-12-20, setup)
Chosen by the user among 10 proposals (night blue + cyan). The charter covers colors and shapes only; layouts are designed per feature. Spec: `design.md`.

## D003 — Extra crates `input` and `ui-kit` (2026-12-20, setup)
Added to the crate list of the brief: `input` isolates gilrs/evdev from the UI; `ui-kit` holds the shared Slint theme and components used by both UIs.
