# Pending manual tests

Checks that need the user (see `workflow.md` § Real-world checks: the agent tests itself by
default) and could not be done because the user was absent. The next agent first re-checks which
ones it can now do alone, then, with the user present, runs the rest (as a protocol script writing to `./outputs/`, see `workflow.md`), records the
outcome in the step's `Result:` line, then deletes the entry. Newest last.

## Step 11 — Launching games
Use a temporary config (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data XDG_CACHE_HOME=/tmp/lico-cache`), so the user's library is untouched. Needs a native Linux game and a Windows `.exe` (user had none on 2026-12-21).
1. **Real Linux game**: `cargo run -p app -- --mode desktop`, *Bibliothèque* → *Ajouter un jeu sans boutique*, pick a native game executable with *Parcourir…*, save. Then `cargo run -p app -- --windowed --mode console`: Ⓐ → *Jouer* starts it; quitting in-game brings lico back with the play time. Game output: `<cache>/lico/last-game.log`.
2. **Windows game with Proton** (backend checked by the agent on 2026-12-21 with `Ixion.exe` + GE-Proton: followed and closed; still to do through the editor UI): same with a `.exe` and *Lancer avec* = a detected Proton build (e.g. GE-Proton10-34); the first start creates `<data>/lico/prefixes/<id>`. A wrong runner path (*Autre Proton* = `/tmp/rien`) gives the error toast, not a crash.
3. **Quit a running game with the Guide button**: only meaningful once step 19 brings lico above the game (see roadmap step 19). Guide → *Quitter le jeu* → confirm closes it (forced after 10 s).
4. **Look of the editor**: the user reviews the form (mouse and keyboard) and the wording of the runner choices.

## Step 13 — Heroic
1. **Guide over a running game** (with step 19): 2026-12-21 the Guide button had no visible effect while IXION or Spelunky was shown. Run lico with `--log-level debug`, press Guide during a game: `Guide pressed` in the log means the menu opened hidden (step 19), no line means the press never reached lico.
2. **Amazon game**: none installed on 2026-12-21. Install one in Heroic, launch it from the console: starts without Heroic, end detected.

## Step 14 — Emulators
1. **RetroArch freeze at start**: 2026-12-21 RetroArch (Flatpak, NVIDIA 620, Wayland) froze once at start from lico and once when the agent started it directly; the next launch from lico worked. If it happens again: add `--verbose` to the profile's arguments, read `~/.cache/lico/last-game.log`; try RetroArch's Vulkan video driver. Not a lico bug unless it only happens through lico.
2. **Quit an emulator with the Guide button** (with step 19): Guide → *Quitter le jeu* closes RetroArch (agent checked the Flatpak quit path without UI).
3. **Look of the Emulators section**: the user reviews the template list and the editor (mouse and keyboard).

## Step 15 — Labels and filters
1. **Look and wording** (`cargo run -p app -- --windowed --mode console --demo`): Y on the library opens « Trier et filtrer »; with the real pad: sort, tick « Coop », LB/RB to the « Coop to finish » chip, A on a game then Y to tick labels. Then `cargo run -p app -- --mode desktop --demo`: click a game (sheet), section *Étiquettes* (rename, filter editor). The user approves the look and wording (demo labels are in English on purpose: they are user data).

## Step 16 — Artwork and metadata
1. **Online sources with real keys** (no keys on this machine on 2026-12-21): get a SteamGridDB API key (steamgriddb.com → Preferences → API) and/or an IGDB client id + secret (Twitch developer app). `cargo run -p app -- --mode desktop` → *Paramètres* → *Images et infos des jeux*, paste them, *Enregistrer*. Add a store-less game with a known title (e.g. "Celeste"), then `cargo run -p app -- --windowed --mode console --log-level debug`: within a few seconds its card gets a cover, its page a background, genres as labels and a description (IGDB). Log: `online lookup` lines, no `metadata source failed`. A wrong key gives `API key refused` / `IGDB login refused` in the log, nothing else breaks.
2. **Look and wording**: the user reviews the game page background (dimmed artwork) and description, the desktop sheet *Images* block (*Choisir…* with a real image, then *Automatique*) and the settings panel.
