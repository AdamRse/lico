# Decisions log

Why things are the way they are. One file per area: `project` (repo, crates, CI, workflow), `release`, `storage` (config, DB), `library` (sources, labels, filters), `launching` (launchers, processes, emulators), `artwork`, `saves-nas`, `session` (console ↔ desktop), `ui` (Slint, both UIs, input).

- **Read** only what you touch: titles of the area first (`grep "^## " docs/ai/decisions/<area>.md`), then the decisions concerned: `awk '/^## /{p=/^## D036 /} p' docs/ai/decisions/*.md`.
- **Add** at the end of the area's file: `## D### — Title (YYYY-MM-DD, area or backlog ID)` then 1–4 short lines: choice, why, rejected alternatives. Next number: `grep -rhoE "^## D[0-9]+" docs/ai/decisions | sort | tail -1`.
- A replaced decision gets a line « _Replaced by D###_ » under its title; paths in old entries may be outdated.
