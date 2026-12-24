"""Runs in the sandbox of `scripts/screenshots.sh`: prepares the invented library, then takes each
shot in a virtual KWin of its size. `take.py <name>...|all`; `--inside <name>` is the part run by KWin."""

import os
import pathlib
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

from PIL import Image

import library
from fake_input import FakeInput
from shots import SHOTS, SIZES

LICO = "/tmp/repo/target/release/lico"
OUT = pathlib.Path("/tmp/out")
PAUSE = 0.6
AT_ONCE = 4
# Where the mouse waits, over nothing that reacts to it.
REST = {"console": (1599, 899), "desktop": (110, 520)}

# Every window fills the virtual screen, without a title bar.
KWIN_RULES = """[General]
count=1
rules=1
[1]
Description=fill
noborder=true
noborderrule=2
maximizehoriz=true
maximizehorizrule=2
maximizevert=true
maximizevertrule=2
"""


def bus_config():
    """The usual session bus, without AppArmor: its files are read-only in the sandbox."""
    text = pathlib.Path("/usr/share/dbus-1/session.conf").read_text()
    file = pathlib.Path("/tmp/session.conf")
    file.write_text(text.replace("</busconfig>", '<apparmor mode="disabled"/></busconfig>'))


def kwin(name, size, data):
    """Runs `--inside <name>` in a KWin, bus and lico of its own, so shots can be taken together."""
    runtime = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], name)
    runtime.mkdir(mode=0o700)
    env = os.environ | {"KWIN_WAYLAND_NO_PERMISSION_CHECKS": "1", "KWIN_SCREENSHOT_NO_PERMISSION_CHECKS": "1",
                        "XDG_CURRENT_DESKTOP": "KDE", "XDG_RUNTIME_DIR": str(runtime),
                        "XDG_DATA_HOME": str(data), "XDG_CACHE_HOME": f"/tmp/cache/{name}"}
    with open(OUT / f"{name}.log", "wb") as log:
        subprocess.run(["dbus-run-session", "--config-file=/tmp/session.conf", "--", "kwin_wayland", "--virtual",
                        "--no-lockscreen", "--no-global-shortcuts", "--width", str(size[0]), "--height",
                        str(size[1]), "--exit-with-session", f"{sys.executable} {__file__} --inside {name}"],
                       env=env, stdout=log, stderr=log, timeout=60)


def lico(mode):
    return subprocess.Popen([LICO, "--windowed", "--mode", mode])


def inside(name):
    if name == "first-start":  # creates the database and finds the ROMs
        app = lico("desktop")
        time.sleep(2)
        app.kill()
        return
    mode, steps = SHOTS[name]
    app = lico(mode)
    pointer = FakeInput()
    pointer.move(*REST[mode])
    time.sleep(3)
    for step, *values in steps:
        if step == "key":
            pointer.key(*values)
        elif step == "click":
            pointer.click(*values)
            pointer.move(*REST[mode])
        elif step == "scroll":
            pointer.move(SIZES[mode][0] // 2, SIZES[mode][1] // 2)
            pointer.scroll(*values)
            pointer.move(*REST[mode])
        elif step == "type":
            for char in values[0]:
                pointer.key(char)
        elif step == "wait":
            time.sleep(values[0])
        time.sleep(PAUSE)
    time.sleep(1)
    file = OUT / f"{name}.png"
    subprocess.run(["spectacle", "-b", "-n", "-f", "-o", str(file)], timeout=30, check=False)
    app.kill()
    Image.open(file).convert("RGB").save(OUT / f"{name}.webp", quality=88, method=6)
    file.unlink()


def shoot(name):
    data = pathlib.Path("/tmp/data", name)
    shutil.copytree(library.DATA.parent, data)
    file = OUT / f"{name}.webp"
    file.unlink(missing_ok=True)
    kwin(name, SIZES[SHOTS[name][0]], data)
    print(f"ok   {name}" if file.exists() else f"FAIL {name}: see outputs/screenshots/{name}.log", flush=True)
    return file.exists()


def main(names):
    unknown = [n for n in names if n not in SHOTS and n != "all"]
    if unknown:
        sys.exit(f"error: unknown shot {', '.join(unknown)} (known: {', '.join(SHOTS)})")
    names = list(SHOTS) if "all" in names else names
    library.prepare()
    (library.HOME / ".config/kwinrulesrc").write_text(KWIN_RULES)
    bus_config()
    kwin("first-start", SIZES["desktop"], library.DATA.parent)
    if not (library.DATA / "lico.db").exists():
        sys.exit("error: lico did not start, see outputs/screenshots/first-start.log")
    library.fill()
    with ThreadPoolExecutor(AT_ONCE) as pool:
        if not all(list(pool.map(shoot, names))):
            sys.exit(1)


if __name__ == "__main__":
    if sys.argv[1] == "--inside":
        inside(sys.argv[2])
    else:
        main(sys.argv[1:])
