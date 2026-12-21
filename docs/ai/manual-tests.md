# Pending manual tests

Checks on real hardware that an agent could not do (user absent). The next agent with the user
present runs them (as a protocol script writing to `./outputs/`, see `workflow.md`), records the
outcome in the step's `Result:` line, then deletes the entry. Newest last.

## Step 11 — Launching games
Use a temporary config (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data XDG_CACHE_HOME=/tmp/lico-cache`), so the user's library is untouched. Needs a native Linux game and a Windows `.exe` (user had none on 2026-12-21).
1. **Real Linux game**: `cargo run -p app -- --mode desktop`, *Bibliothèque* → *Ajouter un jeu sans boutique*, pick a native game executable with *Parcourir…*, save. Then `cargo run -p app -- --windowed --mode console`: Ⓐ → *Jouer* starts it; quitting in-game brings lico back with the play time. Game output: `<cache>/lico/last-game.log`.
2. **Windows game with Proton**: same with a `.exe` and *Lancer avec* = a detected Proton build (e.g. GE-Proton10-34); the first start creates `<data>/lico/prefixes/<id>`. A wrong runner path (*Autre Proton* = `/tmp/rien`) gives the error toast, not a crash.
3. **Quit a running game with the Guide button**: only meaningful once step 19 brings lico above the game (see roadmap step 19). Guide → *Quitter le jeu* → confirm closes it (forced after 10 s).
4. **Look of the editor**: the user reviews the form (mouse and keyboard) and the wording of the runner choices.

## Step 12 — Steam
1. **Steam game from the console (after the fix)**: `cargo run -p app -- --windowed --mode console`, launch Spelunky (or any Steam game): lico shows it running the whole time (not "ended" after a few seconds), Guide → *Quitter le jeu* (Alt+Tab to the lico window if the game covers it, see step 19) closes it, and it does not start a second time.
