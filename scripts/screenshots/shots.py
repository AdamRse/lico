"""The screenshots of the README: name of the file in `docs/images/` -> how to reach the screen.
Run alone, it lists the names. To add one, add an entry; steps:
  ("key", name)        a key, as in `[input.keyboard]` of the config (console mode)
  ("click", x, y)      a click, in pixels of the picture (desktop window)
  ("scroll", steps)    the wheel, down, in the middle of the window
  ("type", text)       text for the focused field (letters without accents, digits, - _ . /)
  ("wait", seconds)    more time than the usual pause (images, animation)
"""

CONSOLE, DESKTOP = "console", "desktop"
SIZES = {CONSOLE: (1600, 900), DESKTOP: (1200, 760)}


def section(index):
    """Clicks a section of the desktop window: 0 library, 1 labels, 2 emulators, 3 saves, 4 NAS…"""
    return ("click", 100, 91 + 36 * index)


SHOTS = {
    "console-bibliotheque": (CONSOLE, []),
    "console-jeu": (CONSOLE, [("key", "Return")]),
    "console-lancement": (CONSOLE, [("key", "Right"), ("key", "Return"), ("key", "Return"), ("wait", 2)]),
    "console-filtres": (CONSOLE, [("key", "f")]),
    "console-menu": (CONSOLE, [("key", "Tab")]),
    "console-sauvegardes": (CONSOLE, [("key", "Return"), ("key", "o")]),
    "bureau-bibliotheque": (DESKTOP, []),
    "bureau-ajouter-jeu": (DESKTOP, [("click", 1096, 48), ("click", 700, 170),
                                     ("type", "/home/alex/Downloads/Silver_Rails.zip"), ("wait", 1)]),
    "bureau-emulateurs": (DESKTOP, [section(2)]),
    "bureau-nas": (DESKTOP, [section(4), ("scroll", 60), ("wait", 1)]),
}

if __name__ == "__main__":
    print("\n".join(SHOTS))
