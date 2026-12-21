# Pending manual tests

Checks on real hardware that an agent could not do (user absent). The next agent with the user
present runs them (as a protocol script writing to `./outputs/`, see `workflow.md`), records the
outcome in the step's `Result:` line, then deletes the entry. Newest last.

## Step 09 — Console UI
1. **Real Xbox pad, windowed**: `cargo run -p app -- --windowed --mode console --demo`. Expect: d-pad/stick move the focus (repeat when held), Ⓐ opens the game page, Ⓑ goes back, LB/RB change the source filter, Ⓨ jumps to the filters, Start and the **Xbox (Guide) button** open/close the left menu, View+Menu held 3 s quits.
2. **Real pad in nested gamescope**: `gamescope -W 1920 -H 1080 -- target/debug/lico --mode console --demo`, same checks as 1. Note: a running Steam client also reacts to the Guide button (comes to the front); close Steam first or check that lico still gets the button.
3. **Fullscreen**: `cargo run -p app -- --mode console --demo` (no `--windowed`) on the TV/monitor: fills the screen, texts readable from the couch, focus halo visible. Leave with Ctrl+Alt+Esc (if KDE catches it, use View+Menu 3 s or `lico --action exit-console` from another terminal).
4. **Power entries** (Guide menu): Veille puts the PC to sleep and it wakes normally; Redémarrer/Éteindre work without a password prompt (cancel first to check the dialog defaults to « Annuler »).
5. **Look and feel**: the user reviews the layout (grid, recent row scrolling away, game page, menu) and asks for changes if needed.
