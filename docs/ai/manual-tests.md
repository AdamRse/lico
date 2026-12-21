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

## Step 10 — Desktop window
1. **Look and mouse**: `cargo run -p app -- --mode desktop --demo`; click each sidebar entry, resize the window (min 720×480), scroll the library. The user reviews the look.
2. **Emergency exit from settings**: in *Paramètres*, pick LB + RB, 2 s, *Enregistrer* (real config this time). Then `cargo run -p app -- --windowed --mode console --demo` and hold LB+RB 2 s with the real pad: lico leaves console mode. Put back View + Menu, 3 s afterwards.
3. **Menu entry**: after installing a package (`scripts/package.sh`, then the .deb or `install.sh`), "lico" appears in the KDE application menu (Games) and opens the desktop window; right-click → "Lancer le mode console" opens console mode.

## Step 11 — Launching games
Use a temporary config for 1–3 (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data`), so the user's library is untouched unless they want the game kept.
1. **Real Linux game**: `cargo run -p app -- --mode desktop`, *Bibliothèque* → *Ajouter un jeu sans boutique*, pick a native game executable with *Parcourir…* (KDE dialog opens), save. Then `cargo run -p app -- --windowed --mode console`: the game is in the grid, Ⓐ → *Jouer* starts it; quitting the game in-game brings lico back and the game page shows the play time. Game output: `~/.cache/lico/last-game.log` (or under the temp `XDG_CACHE_HOME`).
2. **Windows game with Proton**: same, with a `.exe` and *Lancer avec* = a detected Proton build (e.g. GE-Proton10-34); the first start creates the prefix under `<data>/lico/prefixes/`. Then with a system Wine if installed. Check that a wrong runner path gives the error toast, not a crash.
3. **Quit a running game with the real pad in gamescope**: `gamescope -W 1920 -H 1080 -- target/debug/lico --mode console` with a game that has focus: the Xbox (Guide) button opens lico's menu over the game, *Quitter le jeu* → confirm closes it (forced after 10 s if the game ignores it).
4. **Look of the editor**: the user reviews the form (mouse and keyboard) and the wording of the runner choices.

