"""The invented library shown in the screenshots: games, covers, play time, labels, emulators,
save versions and a NAS folder. `prepare` writes the files lico reads before its first start,
`fill` completes the database that start created. Invented names only."""

import pathlib
import sqlite3
import time
import zipfile
from concurrent.futures import ProcessPoolExecutor

import covers

HOME = pathlib.Path("/home/alex")
CONFIG, DATA = HOME / ".config/lico", HOME / ".local/share/lico"
ART = HOME / "art"
TEMPLATES = pathlib.Path("/tmp/repo/crates/storage/templates/emulators")

NIGHT = ("#0b1030", "#3a2a6a", "#070a18", "#1b1c44", "#ffd27a")
DUSK = ("#5a2540", "#f0a060", "#2a0f1c", "#b04a3c", "#ffe2a0")
MIST = ("#24406a", "#dfe3a8", "#0d2a2a", "#3f8a72", "#fff0b0")
SEA = ("#2a4a6a", "#e8a884", "#0d1c2c", "#1d5470", "#ffeebc")
SKY = ("#1a62c8", "#7cc0f0", "#5a3416", "#4aa83c", "#ffc93c")
NEON = ("#14063a", "#7a1e8a", "#0c0626", "#38b6e0", "#ff72c0")
TEAL = ("#0a2a3a", "#2a9a8a", "#04161c", "#17606a", "#98f5e0")
GREY = ("#2a3440", "#a8b4b4", "#10181e", "#566872", "#f2efe2")

# source, title, labels, scene, colours, (hours since the last game, hours played, sessions)
GAMES = [
    ("steam", "Hollow Lantern", "Aventure Coop", "lighthouse", NIGHT, (2, 20.6, 14)),
    ("steam", "Lumen Drift", "Course Coop", "neon", NEON, (30, 9.2, 11)),
    ("steam", "Star Courier", "Aventure", "planet", ("#120a24", "#5a3040", "#0a0616", "#d0605a", "#ffc48a"), (49, 31.4, 22)),
    ("gog", "Ember Valley", "Gestion Coop", "forest", MIST, (75, 12.3, 9)),
    ("steam", "Copper Sky", "RPG", "hills", DUSK, (190, 44.8, 31)),
    ("steam", "Ashen Tide", "RPG", "hills", GREY, None),
    ("steam", "Glass Harbor", "Aventure", "boat", SEA, None),
    ("steam", "Iron Orchard", "Gestion", "forest", ("#3a1a2a", "#e08a5a", "#1c0c14", "#8a3a34", "#ffe0a0"), None),
    ("steam", "Velvet Circuit", "Course", "city", ("#1a0a3a", "#8a2a7a", "#0a0518", "#3a1c66", "#ffb0e0"), None),
    ("steam", "Pixel Raiders", "Plateforme Terminé", "pixels", SKY, (400, 15.5, 12)),
    ("epic", "Night Ferry", "Aventure", "boat", NIGHT, None),
    ("epic", "Paper Kingdoms", "Stratégie", "hills", ("#8ac8e8", "#f4ecd0", "#4a7a5a", "#a8cc98", "#fff6d0"), None),
    ("epic", "Quiet Comet", "Réflexion", "planet", ("#06182c", "#1c5a7a", "#04101c", "#3a8aa8", "#c8f4ff"), None),
    ("gog", "Moss Engine", "Réflexion", "forest", TEAL, None),
    ("native", "Moonlit Woods", "Aventure", "forest", NIGHT, (20, 3.4, 4)),
]
# console, file name, title, scene, colours, times
ROMS = [
    ("snes", "sfc", "Super Bolt Bros", "pixels", SKY, (150, 6.1, 8)),
    ("snes", "sfc", "Crystal Cave", "hills", TEAL, None),
    ("snes", "sfc", "Puzzle Tower", "city", ("#20306a", "#e89a7a", "#101838", "#4a4a8a", "#ffe49a"), None),
    ("n64", "z64", "Neon Kart 64", "neon", ("#04183a", "#1c6a9a", "#041024", "#ff8a4a", "#ffd84a"), None),
    ("n64", "z64", "Sky Knights", "hills", ("#3a7ad0", "#f4d8c0", "#24406a", "#8aa4d0", "#fff4d0"), None),
]
# Programs of these profiles, so that they count as installed.
PROGRAMS = ["retroarch", "dolphin-emu", "pcsx2-qt"]
PROFILES = ["retroarch-snes", "retroarch-n64", "dolphin-gamecube", "pcsx2"]
DESCRIPTION = ("Une île sans lumière, une vieille lanterne et une mer qui se souvient de tout. Explorez les "
               "ruines, rallumez les phares et découvrez, seul ou à deux, ce qui se cache dans la brume.")

# Nothing real is asked: no store, no download. The NAS is a folder.
CONFIG_TOML = """config_version = 1
[general]
switch_mode = "fallback"
performance_mode = false
[ambience]
sound_volume = 0
intro = false
[sources.steam]
enabled = false
[sources.heroic]
enabled = false
[metadata]
gamepad_lookup = false
store_info = false
[proton]
auto = false
[nas]
enabled = true
backend = "folder"
host = "/home/alex/nas"
"""


def _write(path, data=b""):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def _archive(path, folder):
    """A Linux game in a zip, as downloaded."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w") as archive:
        start = zipfile.ZipInfo(f"{folder}/start.sh")
        start.external_attr = 0o755 << 16
        archive.writestr(start, "#!/bin/sh\nexec ./game\n")
        archive.writestr(f"{folder}/data.bin", b"0" * 1000)


def prepare():
    _write(CONFIG / "config.toml", CONFIG_TOML.encode())
    for profile in PROFILES:
        _write(CONFIG / f"emulators/{profile}.toml", (TEMPLATES / f"{profile}.toml").read_bytes())
    for console, extension, title, *_ in ROMS:
        _write(HOME / f"Roms/{console}/{title}.{extension}", title.encode() * 100)
        _write(HOME / f"nas/lico/roms/{console}/{title}.{extension}", title.encode() * 100)
    for title in ("Granite Hearts", "Rust and Rose"):
        _archive(HOME / f"nas/lico/games/{title}.zip", title)
    _archive(HOME / "Downloads/Silver_Rails.zip", "Silver Rails")
    # "game" is what "Play" starts: it never opens a window, so the loading screen stays.
    for program in [*PROGRAMS, "game"]:
        _write(HOME / "bin" / program, b"#!/bin/sh\nsleep 60\n")
        (HOME / "bin" / program).chmod(0o755)


def _draw(drawing):
    *what, file = drawing
    covers.draw(*what).save(file)


def fill():
    db = sqlite3.connect(DATA / "lico.db")
    db.execute("PRAGMA foreign_keys = ON")
    now = int(time.time() * 1000)
    hour = 3_600_000
    for source, title, labels, *_ in GAMES:
        game = f"{source}:{title.lower().replace(' ', '-')}"
        db.execute("INSERT OR IGNORE INTO sources (id) VALUES (?)", (source,))
        db.execute("INSERT INTO games (id, source_id, external_id, title, sort_title, installed) VALUES (?,?,?,?,?,1)",
                   (game, source, game.split(":")[1], title, title.lower()))
        for name in labels.split():
            db.execute("INSERT OR IGNORE INTO labels (key, name) VALUES (?,?)", (name.lower(), name))
            db.execute("INSERT INTO game_labels SELECT ?, id, 'manual' FROM labels WHERE key = ?", (game, name.lower()))
    drawings = []
    for title, scene, colours, played in [(g[1], *g[3:]) for g in GAMES] + [r[2:] for r in ROMS]:
        (game,) = db.execute("SELECT id FROM games WHERE title = ?", (title,)).fetchone()
        for kind, size in (("cover", (600, 900)), ("hero", (1600, 900))):
            file = ART / f"{title}-{kind}.png"
            drawings.append((scene, colours, size, title, file))
            db.execute("INSERT INTO artworks VALUES (?,?,1,?)", (game, kind, str(file)))
        db.execute("INSERT INTO game_attributes VALUES (?, 'gamepad_support', 'full')", (game,))
        if played:
            db.execute("INSERT INTO nas_sync (game_id, state, synced_at) VALUES (?, 'synced', ?)", (game, now))
            ago, hours, sessions = played
            length = int(hours * hour / sessions)
            for i in range(sessions):
                start = now - ago * hour - length - i * 30 * hour
                db.execute("INSERT INTO play_sessions (game_id, started_at, ended_at) VALUES (?,?,?)",
                           (game, start, start + length))
    db.execute("INSERT INTO game_attributes VALUES ('native:moonlit-woods', 'command', ?)", (str(HOME / "bin/game"),))
    lantern = "steam:hollow-lantern"
    db.execute("INSERT INTO game_attributes VALUES (?, 'description', ?)", (lantern, DESCRIPTION))
    db.execute("INSERT INTO save_locations VALUES (?, 0, ?, 'manual')", (lantern, str(HOME / "saves")))
    for i, reason in enumerate(["after-game", "before-game", "after-game", "before-game", "manual", "after-game"]):
        db.execute("INSERT INTO save_versions (game_id, created_at, reason, file, size, fingerprint, locations) "
                   "VALUES (?,?,?,?,?,?,?)", (lantern, now - (2 + i * 13) * hour, reason, f"{i}.tar.gz",
                                              2_400_000 - i * 90_000, str(i), str(HOME / "saves")))
    db.execute("INSERT INTO smart_filters VALUES (0, 'Soirée entre amis', 'label:coop', '', NULL)")
    db.commit()
    ART.mkdir()
    with ProcessPoolExecutor(4) as pool:
        list(pool.map(_draw, drawings))
    db.close()
