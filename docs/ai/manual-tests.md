# Pending manual tests

Steps 18 and 19 must pass before the 0.9 beta (roadmap step 25); the others are done before 1.0 (`backlog.md` R01).

Checks that need the user (see `workflow.md` § Real-world checks: the agent tests itself by
default) and could not be done because the user was absent. The next agent first re-checks which
ones it can now do alone, then, with the user present, runs the rest (as a protocol script writing to `./outputs/`, see `workflow.md`), records the
outcome in the step's `Result:` line, then deletes the entry. Newest last.

## Step 11 — Launching games
Use a temporary config (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data XDG_CACHE_HOME=/tmp/lico-cache`), so the user's library is untouched. Needs a native Linux game and a Windows `.exe` (user had none on 2026-12-21).
1. **Real Linux game**: `cargo run -p app -- --mode desktop`, *Bibliothèque* → *Ajouter un jeu sans boutique*, pick a native game executable with *Parcourir…*, save. Then `cargo run -p app -- --windowed --mode console`: Ⓐ → *Jouer* starts it; quitting in-game brings lico back with the play time. Game output: `<cache>/lico/last-game.log`.
2. **Windows game with Proton** (backend checked by the agent on 2026-12-21 with `Ixion.exe` + GE-Proton: followed and closed; still to do through the editor UI): same with a `.exe` and *Lancer avec* = a detected Proton build (e.g. GE-Proton10-34); the first start creates `<data>/lico/prefixes/<id>`. A wrong runner path (*Autre Proton* = `/tmp/rien`) gives the error toast, not a crash.
3. **Quit a running game with the Guide button**: see step 19 item 1 (same check).
4. **Look of the editor**: the user reviews the form (mouse and keyboard) and the wording of the runner choices.

## Step 13 — Heroic
1. **Guide over a running game**: see step 19 item 1 (2026-12-21 the Guide button had no visible effect over IXION/Spelunky: most likely Steam's "Guide button focuses Steam", see D037).
2. **Amazon game**: none installed on 2026-12-21. Install one in Heroic, launch it from the console: starts without Heroic, end detected.

## Step 14 — Emulators
1. **RetroArch freeze at start**: 2026-12-21 RetroArch (Flatpak, NVIDIA 620, Wayland) froze once at start from lico and once when the agent started it directly; the next launch from lico worked. If it happens again: add `--verbose` to the profile's arguments, read `~/.cache/lico/last-game.log`; try RetroArch's Vulkan video driver. Not a lico bug unless it only happens through lico.
2. **Quit an emulator with the Guide button**: as step 19 item 1 with a RetroArch game: Guide → *Quitter le jeu* closes RetroArch (agent checked the Flatpak quit path without UI).
3. **Look of the Emulators section**: the user reviews the template list and the editor (mouse and keyboard).

## Step 15 — Labels and filters
1. **Look and wording** (`cargo run -p app -- --windowed --mode console --demo`): Y on the library opens « Trier et filtrer »; with the real pad: sort, tick « Coop », LB/RB to the « Coop to finish » chip, A on a game then Y to tick labels. Then `cargo run -p app -- --mode desktop --demo`: click a game (sheet), section *Étiquettes* (rename, filter editor). The user approves the look and wording (demo labels are in English on purpose: they are user data).

## Step 16 — Artwork and metadata
1. **Online sources with real keys** (no keys on this machine on 2026-12-21): get a SteamGridDB API key (steamgriddb.com → Preferences → API) and/or an IGDB client id + secret (Twitch developer app). `cargo run -p app -- --mode desktop` → *Paramètres* → *Images et infos des jeux*, paste them, *Enregistrer*. Add a store-less game with a known title (e.g. "Celeste"), then `cargo run -p app -- --windowed --mode console --log-level debug`: within a few seconds its card gets a cover, its page a background, genres as labels and a description (IGDB). Log: `online lookup` lines, no `metadata source failed`. A wrong key gives `API key refused` / `IGDB login refused` in the log, nothing else breaks.
2. **Look and wording**: the user reviews the game page background (dimmed artwork) and description, the desktop sheet *Images* block (*Choisir…* with a real image, then *Automatique*) and the settings panel.

**Steps 18–19: the user runs `scripts/beta-tests.sh`, results in `outputs/beta-tests/`. The details below are the reference (the logout and the crash checks changed: D045 and the script win).**

## Step 18 — SDDM dedicated session (logs the user out: user present, nothing else open)
Prepare: `cargo build --release -p app`, then install system-wide from the repo: `T=$(mktemp -d) && cp target/release/lico packaging/install.sh packaging/lico.desktop README.md LICENSE.md $T && cp -r packaging/session $T/session && sudo sh $T/install.sh` (installs to `/usr/local`). `lico --mode desktop --log-level debug` must log `mode switching ready backend="sddm"` (else read the `SDDM dedicated session unavailable why=…` line).
1. **Switch**: run `lico --mode console`. Expected: Plasma closes, within ~15 s the lico console appears fullscreen (gamescope), no login screen. If Plasma comes back instead, SDDM did not re-read its config on relogin → plan B in D036. Check `cat /etc/sddm.conf.d/zz-lico.conf` afterwards: the file must be gone (one-shot).
2. **Return**: in console, Guide/Start menu → *Retour au bureau* (or emergency exit). Expected: back on Plasma automatically within ~15 s; `/etc/sddm.conf.d/zz-lico.conf` removed by the autostart a few seconds after Plasma starts. Log: `~/.local/state/lico/session.log`.
3. **Crash recovery**: switch again, then from a TTY (Ctrl+Alt+F3, login) `pkill -9 -f "lico --mode console"`. Expected: back on Plasma (Ctrl+Alt+F1/F2 to see it). Then switch with gamescope missing (`sudo mv /usr/games/gamescope /usr/games/gamescope.off`, run `lico --mode console`): expected immediate return to Plasma, then restore the file.
4. **Reboot after a round trip**: SDDM still behaves as before lico (autologin into Plasma as configured), `zz-lico.conf` absent.
Uninstall afterwards if wanted: `sudo sh $T/install.sh --uninstall`.

## Step 19 — Mode switching UX
1. **Guide over a real game, real Xbox pad, fallback mode** (Steam running): `cargo run -p app -- --mode console --log-level debug` with `switch_mode = "fallback"` (console *Paramètres*). Start a Steam or Heroic game, press Guide: lico's menu appears over the game within ~1 s (if Steam's window comes first and stays, turn off Steam → Paramètres → Manette → « Le bouton Guide met Steam au premier plan » and retry). B closes the menu: the game is back with the focus (keyboard/mouse go to the game). Guide → *Quitter le jeu* → *Quitter*: the game closes, lico shows its page. Log: `console window placement op=Raise/Hide/Show`, no `cannot move the window`.
2. **Same in the dedicated session** (after step 18's install; logs the user out): switch with the desktop button (item 3), start a game, Guide → menu over the game, B → game back, Guide → *Quitter le jeu*. Steam's Guide option must be off (Steam also runs inside gamescope).
3. **Desktop button**: `lico --mode desktop` → sidebar *Passer en mode console* → the confirmation says applications will close (dedicated session) → *Basculer*: Plasma closes and the console starts. With *Par-dessus le bureau* chosen in *Paramètres*, the message says apps stay open and the console opens fullscreen over the desktop.
4. **Look and wording**: console *Paramètres* (switch method line, Steam hint) and the desktop confirmation and *Mode console* settings panel.

## Steps 20–21 — Save locations and versions
Use a temporary config first (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data XDG_CACHE_HOME=/tmp/lico-cache`, enable `[sources.steam]`/`[sources.heroic]` in its `config.toml`).
1. **Locations of real games**: `cargo run -p app -- --mode desktop`, wait ~30 s (manifest download, log `save rules matched`), *Sauvegardes*: for 3–4 played games (a Steam/Proton one, a native one, a Heroic one, an emulator ROM if a profile has save paths) the listed folders really hold their saves. If one is wrong: *Ajouter un dossier* with the right one, remove the wrong one, then *Revenir en automatique*.
2. **Restore on a real game**: in console (`cargo run -p app -- --windowed --mode console`), play a game a few minutes and save in-game, quit; page of the game → X → restore *Avant la partie* → start the game: the in-game save is the older one. Restore the newest *Après la partie* to get it back.
3. **Look and wording**: the console *Versions des sauvegardes* panel and confirmation, the desktop *Sauvegardes* list and game view.

## Steps 22–23 — NAS
Use a temporary config (`export XDG_CONFIG_HOME=/tmp/lico-cfg XDG_DATA_HOME=/tmp/lico-data XDG_CACHE_HOME=/tmp/lico-cache`) and test folders on the NAS (e.g. `lico-test/saves`, `lico-test/library`), removed afterwards.
1. **Synology "Din"** (only when it is on): `ssh din true` must work without a password (else `ssh-copy-id`); rsync may need enabling in DSM (Panneau de configuration → Services de fichiers → rsync). Then `LICO_NAS_HOST=din cargo test -p sync --test real_nas -- --ignored`: all OK. Then in the desktop *NAS* section, address `din`, *Enregistrer et tester la connexion* → « La connexion fonctionne. ». With Din off: the test says the NAS cannot be reached within ~15 s, nothing freezes.
2. **Look and wording**: desktop *NAS* section (form, save counts, conflict line with its two buttons, item list, copy preview and progress), console game page line « Sauvegardes sur le NAS », *Dossier BIOS* field in the emulator editor.

