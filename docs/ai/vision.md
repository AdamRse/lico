# Vision

lico turns a Linux PC (KDE Plasma first, other desktops supported) into a game console on demand: start a gamepad-only gaming session, then go back to the normal desktop when done.

## Modes
- **Console mode**: fullscreen, fully driven by an Xbox gamepad; keyboard always works too (incl. an emergency exit in case of mistake). Smart, interactive library sorted and filtered with labels (source, type, genre…). Lists only games playable with a gamepad (detected online, the user's choice wins). Launches games.
- **Desktop mode**: the normal desktop. A small lico desktop window manages labels, emulators, saves, NAS and settings. It does not launch games.

## Features
- Add any store-less game from one file: ready to play, archive, GOG or other installer, without Heroic or Steam; reinstall it with its saves; keep a copy of these files on the NAS.
- Launch games from Steam, Heroic (Epic/GOG/Amazon), emulators with their ROMs, and store-less native/Wine games.
- Open as few external processes as possible: Heroic games run without Heroic; Steam games run without showing the store.
- Save management: locate (automatic + manual), version, restore.
- Emulator, ROM and store-less game management.
- NAS backup/sync for saves, store-less games, emulators and ROMs.
- Artwork and metadata fetched automatically, overridable by the user.

## Non-negotiables
- Very low resource usage.
- Long-term compatibility with future KDE Plasma/Linux: rely on standards (freedesktop, systemd/logind), isolate KDE/SDDM-specific code behind abstractions, always keep a fallback mode.
- UI in French first, translatable (English later).
