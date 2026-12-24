# Pending manual tests

To do before 1.0 (`backlog.md` R01).

Checks that need the user (see `workflow.md` § Real-world checks: the agent tests itself by
default) and could not be done because the user was absent. The next agent first re-checks which
ones it can now do alone, then, with the user present, runs the rest (as a protocol script writing to `./outputs/`, see `workflow.md`), fixes or
adds to `backlog.md` what fails, then deletes the entry. Newest last.

## Launching games
Use a temporary config (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data XDG_CACHE_HOME=/tmp/lico-cache`), so the user's library is untouched. Needs a native Linux game and a Windows `.exe` (user had none on 2026-12-21).
1. **Real Linux game**: `cargo run -p app -- --mode desktop`, *Bibliothèque* → *Ajouter un jeu*, pick a native game executable with *Parcourir…*, *Ajouter*. Then `cargo run -p app -- --windowed --mode console`: Ⓐ → *Jouer* starts it; quitting in-game brings lico back with the play time. Game output: `<cache>/lico/last-game.log`.
2. **Windows game with Proton** (backend checked by the agent on 2026-12-21 with `Ixion.exe` + GE-Proton: followed and closed): same with the `.exe` of a game ready to play; the first start creates `<data>/lico/prefixes/<id>`. A wrong runner path (sheet of the game → launch settings → *Paramètres avancés*, *Autre Proton* = `/tmp/rien`) gives the error toast, not a crash.
3. **Look of the editor** (launch settings of a store-less game): the user reviews the form (mouse and keyboard) and the wording of the runner choices.

4. **Loading screen** (D060): start a Steam game from the console. Expected: « Steam prépare le jeu… », then « Le jeu démarre… », then the game; none of Steam's windows shows (D063; the agent checked it with Spelunky, off screen). If Steam asks something (cloud conflict, licence), its window comes over the loading screen; answer with the mouse. The user approves the look.

5. **Installing a downloaded game** (D071, D075, D076, D078, D079; the agent added OpenTTD in its three forms and reinstalled REANIMAL through the real window, off screen): the user reviews the look and wording of *Bibliothèque* → *Ajouter un jeu* (advanced settings, reinstalling, warning for a game of Steam) and of the *Copie sur le NAS* panel, the real *Parcourir…* dialogs, then plays the installed game from the console with the real pad and checks that the add-ons are there.

## Heroic
1. **Amazon game**: none installed on 2026-12-21. Install one in Heroic, launch it from the console: starts without Heroic, end detected.
2. **Proton builds** (D064; the agent checked, headless and on a copy of the game's prefix: download, start of REANIMAL with 11-19, virtual pad opened by Wine and Ⓐ shown by the game, going back). Needs this version installed (`scripts/update-local.sh`) and about 5 minutes with lico running for the first download. To do with the real pad:
   - *Bibliothèque* → REANIMAL: « Version de Proton » says « Automatique (GE-Proton11-19) » or newer. Start it from the console: the loading screen says « Nouvelle version de Proton : copie de sécurité du jeu… » once, then the game answers to the pad and the last save is there.
   - **Frame times**: same scene for 60 s with each build, second run each time (the first one builds shaders). Record with MangoHud (`MANGOHUD=1 MANGOHUD_CONFIG=output_folder=<dir>,log_duration=60`, Shift_L+F2 starts the log; the agent got no log file with `autostart_log` in short headless runs, so check one is written first). Compare average, 1 % low and longest frames of 10-34 (chosen in the sheet) and the new build. Do 10-34 first: afterwards use *Revenir à la version précédente* only, choosing an older build in the list does not put the prefix back.
   - The user approves the wording and look of the block in the sheet and of *Paramètres* → *Proton (jeux Windows)*.

## Emulators
1. **RetroArch freeze at start**: 2026-12-21 RetroArch (Flatpak, NVIDIA 620, Wayland) froze once at start from lico and once when the agent started it directly; the next launch from lico worked. If it happens again: add `--verbose` to the profile's arguments, read `~/.cache/lico/last-game.log`; try RetroArch's Vulkan video driver. Not a lico bug unless it only happens through lico.
2. **Quit an emulator with the Guide button**: with a RetroArch game in console mode: Guide → *Quitter le jeu* closes RetroArch (agent checked the Flatpak quit path without UI).
3. **Look of the Emulators section**: the user reviews the template list and the editor (mouse and keyboard).

## Labels and filters
1. **Look and wording** (`cargo run -p app -- --windowed --mode console --demo`): Y on the library opens « Trier et filtrer »; with the real pad: sort, tick « Coop », LB/RB to the « Coop to finish » chip, A on a game then Y to tick labels. Then `cargo run -p app -- --mode desktop --demo`: click a game (sheet), section *Étiquettes* (rename, filter editor). The user approves the look and wording (demo labels are in English on purpose: they are user data).

## Artwork and metadata
1. **Online sources with real keys** (no keys on this machine on 2026-12-21): get a SteamGridDB API key (steamgriddb.com → Preferences → API) and/or an IGDB client id + secret (Twitch developer app). `cargo run -p app -- --mode desktop` → *Paramètres* → *Images et infos des jeux*, paste them, *Enregistrer*. Add a store-less game with a known title (e.g. "Celeste"), then `cargo run -p app -- --windowed --mode console --log-level debug`: within a few seconds its card gets a cover, its page a background, genres as labels and a description (IGDB). Log: `online lookup` lines, no `metadata source failed`. A wrong key gives `API key refused` / `IGDB login refused` in the log, nothing else breaks.
2. **Look and wording**: the user reviews the game page background (dimmed artwork) and description, the desktop sheet *Images* block (*Choisir…* with a real image, then *Automatique*) and the settings panel.

## Mode switching UX
1. **Look and wording**: console *Paramètres* (switch method line, Steam hint) and the desktop confirmation and *Mode console* settings panel.

2. **Performance mode in the dedicated session** (D066; the agent checked it windowed on the desktop): choose the *balanced* power mode in Plasma, switch to console mode with the dedicated session, leave it. Expected: `performance mode on` then `performance mode released` in `~/.local/state/lico/session.log`, and Plasma back on *balanced*.

3. **Dedicated session after D068** (new version installed, the user's Plasma + SDDM): switch to console mode, leave it. Expected: as before. `ls /etc/sddm.conf.d` shows no `zz-lico.conf` afterwards.
4. **Another distribution** (nobody to do it for now): a real GNOME (GDM) or COSMIC PC with gamescope: switch, play, come back, without a password. Log of the switch: `journalctl -b -u lico-switch`.

## Sounds and intro
D067; the agent checked that they play, on a recording, but cannot hear them.
1. **By ear, on the TV**: `cargo run -p app -- --windowed --mode console --demo`: intro, moves, opening *Demo timer*, *Jouer*. The user judges the levels between sounds, the time between random sounds, the look of the intro and of the disc.
2. **Dedicated session** (new version installed): the intro is seen from its start, with its sound.

## Screens and sound in console mode
Checked by the agent on 2026-12-22 on top of the desktop (TV alone, crash, two screens, test button), but only from the PC's side: a black TV cannot be seen from there (D052). Still to do, with the new version installed (`sudo`):
0. **Picture on the TV** after D052 (no install needed): `cargo run -p app -- --mode desktop` → *Écrans et son* → 10-second test, then *Passer en mode console*. Expected: lico on the TV after about 5 s, the other screens off, then the desktop back.
1. **Dedicated session** on the main screen (a TV that is not the main screen falls back on NVIDIA, D056): *Écrans et son* off or on the main screen, *Session dédiée*, *Passer en mode console*. Expected: picture and sound, then the desktop back with its screens and sound.
2. **Power off from the console** (on top of the desktop): at the next start the three screens are on, not the TV.
3. **By ear**: a game's sound really comes out of the TV. Look and wording of the section.

4. **Game on the TV** (D058, D059, D061, new version installed): start REANIMAL from the console with the real pad. Expected: no Plasma panel, the pad works in the game, Guide still opens lico's menu. The mouse cursor disappears after 3 s without a move (D061).

## Icon at login and gamepad combo
Checked by the agent on 2026-12-22 with a virtual pad, on top of the desktop. Still to do with the new version installed (the login entry points to the program that saved the settings):
1. **Login**: *Paramètres* → *Démarrage*, tick both, *Enregistrer*, log out and in: the icon is next to the clock, no window opened.
2. **Real pad, lico closed**: hold View + Menu 2 s → console mode, with the dedicated session too; leaving it brings the desktop and the icon back, and console mode does not start again.
3. **Locked screen** (Meta+L): the combo does nothing.

## Save locations and versions
Use a temporary config first (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data XDG_CACHE_HOME=/tmp/lico-cache`, enable `[sources.steam]`/`[sources.heroic]` in its `config.toml`).
1. **Locations of real games**: `cargo run -p app -- --mode desktop`, wait ~30 s (manifest download, log `save rules matched`), *Sauvegardes*: for 3–4 played games (a Steam/Proton one, a native one, a Heroic one, an emulator ROM if a profile has save paths) the listed folders really hold their saves. If one is wrong: *Ajouter un dossier* with the right one, remove the wrong one, then *Revenir en automatique*.
2. **Restore on a real game**: in console (`cargo run -p app -- --windowed --mode console`), play a game a few minutes and save in-game, quit; page of the game → X → restore *Avant la partie* → start the game: the in-game save is the older one. Restore the newest *Après la partie* to get it back.
3. **Look and wording**: the console *Versions des sauvegardes* panel and confirmation, the desktop *Sauvegardes* list and game view.

## NAS
Use a temporary config (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data XDG_CACHE_HOME=/tmp/lico-cache`) and test folders on the NAS (e.g. `lico-test/saves`, `lico-test/library`), removed afterwards.
1. **Synology "Din"** (only when it is on), with a user `lico` that is not an administrator and only opens the shared folder `lico`: password typed in the form, folder `/lico`, SFTP → *Enregistrer et tester la connexion* → « La connexion fonctionne. » and the folders `games`, `installers`, `roms`, `emulators` appear. Same with rsync and `/volume1/lico` (the agent checked it on a local server refusing everything but rsync, not on DSM). With Din off: the NAS cannot be reached within ~15 s, nothing freezes.
2. **Backup of a downloaded game on the real NAS** (D076): install a game with *Garder une copie sur le NAS* ticked. Expected: both panels progress on their own, `installers/<game>/` on the NAS holds every file; choosing the game again then *Copier seulement sur le NAS* says it was already there.
3. **Look and wording**: desktop *NAS* section (form, save counts, conflict line with its two buttons, item list, copy preview and progress), console game page line « Sauvegardes sur le NAS », *Dossier BIOS* field in the emulator editor.

