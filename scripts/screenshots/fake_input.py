"""Fake keyboard and mouse for the virtual KWin: a minimal Wayland client speaking KWin's
`org_kde_kwin_fake_input` protocol, so nothing has to be installed. Main type: `FakeInput`."""

import os
import socket
import struct
import time

INTERFACE = "org_kde_kwin_fake_input"
# Requests of the protocol, by position in its XML.
AUTHENTICATE, BUTTON, AXIS, MOTION_ABSOLUTE, KEYBOARD_KEY = 0, 2, 3, 9, 10
LEFT_BUTTON = 0x110

# Linux key codes (US keyboard, the default of a KWin without settings).
KEYS = {"Escape": 1, "Backspace": 14, "Tab": 15, "Return": 28, "Up": 103, "PageUp": 104,
        "Left": 105, "Right": 106, "Down": 108, "PageDown": 109, " ": 57, "-": 12, ".": 52,
        "/": 53}
for first, row in ((2, "1234567890"), (16, "qwertyuiop"), (30, "asdfghjkl"), (44, "zxcvbnm")):
    KEYS.update({char: first + i for i, char in enumerate(row)})
SHIFT = 42
SHIFTED = {"_": "-"}


def _string(text):
    data = text.encode() + b"\0"
    return struct.pack("=I", len(data)) + data.ljust((len(data) + 3) // 4 * 4, b"\0")


class FakeInput:
    def __init__(self):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"]))
        self._send(1, 1, struct.pack("=I", 2))  # wl_display.get_registry -> object 2
        self._send(1, 0, struct.pack("=I", 3))  # wl_display.sync -> object 3
        name = self._find()
        self._send(2, 0, struct.pack("=I", name) + _string(INTERFACE) + struct.pack("=II", 4, 4))
        self._send(4, AUTHENTICATE, _string("lico") + _string("screenshots"))

    def _send(self, target, opcode, payload=b""):
        self.socket.sendall(struct.pack("=II", target, (8 + len(payload)) << 16 | opcode) + payload)

    def _read(self, size):
        data = b""
        while len(data) < size:
            part = self.socket.recv(size - len(data))
            if not part:
                raise RuntimeError("KWin closed the connection")
            data += part
        return data

    def _find(self):
        """Number of the fake input global, announced before the answer to `sync`."""
        found = None
        while True:
            target, word = struct.unpack("=II", self._read(8))
            body = self._read((word >> 16) - 8)
            if target == 3:
                if found is None:
                    raise RuntimeError(f"KWin does not offer {INTERFACE}")
                return found
            if target == 2 and word & 0xFFFF == 0:
                name, length = struct.unpack("=II", body[:8])
                if body[8:8 + length - 1].decode() == INTERFACE:
                    found = name

    def _key(self, code, pressed):
        self._send(4, KEYBOARD_KEY, struct.pack("=II", code, pressed))

    def key(self, name):
        shift = name in SHIFTED or (len(name) == 1 and name.isupper())
        code = KEYS[SHIFTED.get(name, name.lower() if shift else name)]
        if shift:
            self._key(SHIFT, 1)
        self._key(code, 1)
        time.sleep(0.03)
        self._key(code, 0)
        if shift:
            self._key(SHIFT, 0)
        time.sleep(0.03)

    def move(self, x, y):
        self._send(4, MOTION_ABSOLUTE, struct.pack("=ii", x * 256, y * 256))
        time.sleep(0.1)

    def click(self, x, y):
        self.move(x, y)
        for pressed in (1, 0):
            self._send(4, BUTTON, struct.pack("=II", LEFT_BUTTON, pressed))
            time.sleep(0.05)

    def scroll(self, steps):
        """Turns the wheel down."""
        for _ in range(steps):
            self._send(4, AXIS, struct.pack("=Ii", 0, 15 * 256))
            time.sleep(0.03)
