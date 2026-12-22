# Decisions log

Why things are the way they are. One file per area: `project` (repo, crates, CI, workflow), `release`, `storage` (config, DB), `library` (sources, labels, filters), `launching` (launchers, processes, emulators), `artwork`, `saves-nas`, `session` (console ↔ desktop), `ui` (Slint, both UIs, input).

- **Read** only the file of the area you touch. One decision: `grep -rA6 "^## D036" docs/ai/decisions`.
- **Add** at the end of the area's file: `## D### — Title (YYYY-MM-DD, area or backlog ID)` then 1–4 short lines: choice, why, rejected alternatives. Next number: `grep -rhoE "^## D[0-9]+" docs/ai/decisions | sort | tail -1`.
- A replaced decision gets a line « _Replaced by D###_ » under its title; paths in old entries may be outdated.
