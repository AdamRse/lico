"""Draws the covers of the invented games (no real game, no artwork of anyone else).
Main function: `draw(scene, colours, size, seed)`; `SCENES` lists the scenes."""

import math
import random

from PIL import Image, ImageDraw, ImageFilter

SCALE = 2  # drawn larger, then reduced: smooth edges


def _rgb(colour):
    return tuple(int(colour[i:i + 2], 16) for i in (1, 3, 5))


def _mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def _glow(image, x, y, radius, colour, strength=0.8):
    mask = Image.new("L", image.size)
    ImageDraw.Draw(mask).ellipse((x - radius, y - radius, x + radius, y + radius), fill=round(255 * strength))
    mask = mask.resize((image.width // 8, image.height // 8)).filter(ImageFilter.GaussianBlur(radius / 18))
    image.paste(colour, (0, 0), mask.resize(image.size, Image.BICUBIC))


def _disc(pen, x, y, radius, colour):
    pen.ellipse((x - radius, y - radius, x + radius, y + radius), fill=colour)


def _ridges(pen, w, h, rng, dark, light, top=0.55, count=4, rough=0.05):
    """Layers of hills, the nearest the darkest."""
    for layer in range(count):
        base = h * (top + (1 - top) * layer / count)
        waves = [(rng.uniform(1, 3) * (i + 1), rng.uniform(0, 6.3), rough * h / (i + 1)) for i in range(4)]
        line = [(x, base + sum(a * math.sin(x / w * f * 2 + p) for f, p, a in waves)) for x in range(0, w + 8, 8)]
        pen.polygon(line + [(w, h), (0, h)], fill=_mix(light, dark, (layer + 1) / count))


def hills(image, pen, w, h, u, rng, dark, light, sun):
    _glow(image, w * 0.5, h * 0.4, u * 0.42, sun, 0.5)
    _disc(pen, w * 0.5, h * 0.4, u * 0.16, sun)
    _ridges(pen, w, h, rng, dark, light)


def forest(image, pen, w, h, u, rng, dark, light, sun):
    _glow(image, w * 0.5, h * 0.4, u * 0.42, sun, 0.5)
    _disc(pen, w * 0.5, h * 0.4, u * 0.1, sun)
    for layer in range(3):
        colour = _mix(light, dark, (layer + 1) / 3)
        base = h * (0.72 + 0.13 * layer)
        pen.rectangle((0, base, w, h), fill=colour)
        x = -u * 0.05
        while x < w + u * 0.1:
            tall, wide = u * rng.uniform(0.2, 0.36), u * rng.uniform(0.05, 0.08)
            for part in range(3):
                top = base - tall + part * tall * 0.24
                pen.polygon([(x, top), (x - wide * (1 + part * 0.4), top + tall * 0.55),
                             (x + wide * (1 + part * 0.4), top + tall * 0.55)], fill=colour)
            x += u * rng.uniform(0.07, 0.13)


def lighthouse(image, pen, w, h, u, rng, dark, light, sun):
    x, y = w * 0.5, h * 0.4
    for side in (-1, 1):
        beam = Image.new("L", image.size)
        ImageDraw.Draw(beam).polygon([(x, y), (x + side * w, y - h * 0.13), (x + side * w, y + h * 0.13)], fill=80)
        image.paste(sun, (0, 0), beam)
    _glow(image, x, y, u * 0.3, sun, 0.7)
    _ridges(pen, w, h, rng, dark, light, top=0.86, count=2, rough=0.01)
    top, bottom, a, b = y + u * 0.05, h * 0.88, u * 0.07, u * 0.12
    for stripe in range(5):
        s, e = stripe / 5, (stripe + 1) / 5
        ws, we = a + (b - a) * s, a + (b - a) * e
        ys, ye = top + (bottom - top) * s, top + (bottom - top) * e
        pen.polygon([(x - ws, ys), (x + ws, ys), (x + we, ye), (x - we, ye)],
                    fill=(226, 222, 240) if stripe % 2 == 0 else (196, 84, 96))
    pen.rectangle((x - a * 0.8, y - u * 0.05, x + a * 0.8, top), fill=sun)
    pen.polygon([(x, y - u * 0.16), (x - a * 1.2, y - u * 0.05), (x + a * 1.2, y - u * 0.05)], fill=dark)


def planet(image, pen, w, h, u, rng, dark, light, sun):
    x, y, r = w * 0.5, h * 0.42, u * 0.27
    _glow(image, x, y, r * 1.6, light, 0.6)
    box = (x - r * 1.75, y - r * 0.42, x + r * 1.75, y + r * 0.42)
    for shrink in (0, 0.12, 0.2):
        d = r * shrink
        pen.arc((box[0] + d, box[1] + d / 3, box[2] - d, box[3] - d / 3), 180, 360, fill=sun, width=round(u * 0.012))
    for step in range(40):
        t = step / 40
        _disc(pen, x - r * 0.25 * t, y - r * 0.25 * t, r * (1 - t), _mix(light, sun, t * 0.8))
    for shrink in (0, 0.12, 0.2):
        d = r * shrink
        pen.arc((box[0] + d, box[1] + d / 3, box[2] - d, box[3] - d / 3), 0, 180, fill=sun, width=round(u * 0.012))
    _disc(pen, w * 0.2, h * 0.7, u * 0.05, sun)


def neon(image, pen, w, h, u, rng, dark, light, sun):
    x, y, r = w * 0.5, h * 0.44, u * 0.25
    horizon = h * 0.56
    _glow(image, x, y, r * 1.5, sun, 0.6)
    _disc(pen, x, y, r, sun)
    for i in range(6):
        gap = y + r * (0.1 + 0.16 * i)
        pen.rectangle((x - r, gap, x + r, gap + u * 0.006 * (i + 1)), fill=dark)
    pen.rectangle((0, horizon, w, h), fill=dark)
    for i in range(-14, 15):
        pen.line((x + i * u * 0.05, horizon, x + i * u * 0.32, h), fill=light, width=round(u * 0.005))
    for i in range(10):
        line = horizon + (h - horizon) * (i / 9) ** 2
        pen.line((0, line, w, line), fill=light, width=round(u * 0.005))


def boat(image, pen, w, h, u, rng, dark, light, sun):
    x, sea = w * 0.5, h * 0.64
    _glow(image, w * 0.6, h * 0.3, u * 0.36, sun, 0.5)
    _disc(pen, w * 0.6, h * 0.3, u * 0.12, sun)
    pen.rectangle((0, sea, w, h), fill=light)
    for i in range(16):
        half = u * rng.uniform(0.04, 0.16)
        y = sea + (h - sea) * (i + 1) / 18
        pen.line((w * 0.6 - half, y, w * 0.6 + half, y), fill=_mix(light, sun, 0.5), width=round(u * 0.006))
    pen.polygon([(x - u * 0.24, sea - u * 0.04), (x + u * 0.2, sea - u * 0.04), (x + u * 0.12, sea + u * 0.05),
                 (x - u * 0.18, sea + u * 0.05)], fill=dark)
    pen.polygon([(x - u * 0.02, sea - u * 0.4), (x - u * 0.02, sea - u * 0.07), (x - u * 0.2, sea - u * 0.07)], fill=dark)
    pen.polygon([(x + u * 0.01, sea - u * 0.36), (x + u * 0.01, sea - u * 0.07), (x + u * 0.15, sea - u * 0.07)], fill=dark)


def city(image, pen, w, h, u, rng, dark, light, sun):
    _glow(image, w * 0.5, h * 0.5, u * 0.45, sun, 0.4)
    for layer in range(3):
        colour = _mix(light, dark, (layer + 1) / 3)
        x = -u * 0.05
        while x < w:
            wide = u * rng.uniform(0.09, 0.17)
            top = h * (0.4 + 0.14 * layer) + u * rng.uniform(-0.12, 0.12)
            pen.rectangle((x, top, x + wide, h), fill=colour)
            for wy in range(round(top + u * 0.03), h, round(u * 0.05)):
                for wx in range(round(x + u * 0.02), round(x + wide - u * 0.02), round(u * 0.035)):
                    if rng.random() < 0.3:
                        pen.rectangle((wx, wy, wx + u * 0.014, wy + u * 0.022), fill=_mix(colour, sun, 0.75))
            x += wide + u * 0.01


def pixels(image, pen, w, h, u, rng, dark, light, sun):
    p = u / 24
    ground = h - round(h * 0.22 / p) * p
    pen.rectangle((0, ground, w, h), fill=dark)
    pen.rectangle((0, ground, w, ground + p), fill=light)
    for _ in range(round(w / u * 5)):
        x, y = round(rng.uniform(0, w) / p) * p, round(rng.uniform(h * 0.08, h * 0.4) / p) * p
        pen.rectangle((x, y, x + 4 * p, y + p), fill=(235, 244, 255))
        pen.rectangle((x + p, y - p, x + 3 * p, y), fill=(235, 244, 255))
    robot = ["...A....", "...G....", ".GGGGGG.", ".GKGGKG.", ".GGGGGG.", "G.VVVV.G", "..VVVV..", "..G..G.."]
    colours = {"A": sun, "G": _rgb("#cfd8ee"), "K": _rgb("#2b2140"), "V": _rgb("#8a5cf0")}
    for row, line in enumerate(robot):
        for column, char in enumerate(line):
            if char != ".":
                x, y = w / 2 + (column - 4) * p, ground - (len(robot) - row) * p
                pen.rectangle((x, y, x + p, y + p), fill=colours[char])
    for i in range(3):
        x, y = w / 2 + (i * 3 + 1) * p, ground - 13 * p
        pen.rectangle((x, y, x + 1.6 * p, y + 1.6 * p), fill=sun)


SCENES = {f.__name__: f for f in (hills, forest, lighthouse, planet, neon, boat, city, pixels)}
STARRY = {"lighthouse", "planet", "neon", "city"}


def draw(scene, colours, size, seed):
    """`colours`: sky top, sky bottom, near ground, far ground, light."""
    top, bottom, dark, light, sun = map(_rgb, colours)
    w, h = size[0] * SCALE, size[1] * SCALE
    rng = random.Random(seed)
    image = Image.new("RGB", (w, h))
    pen = ImageDraw.Draw(image)
    for y in range(h):
        pen.line((0, y, w, y), fill=_mix(top, bottom, y / h))
    if scene in STARRY:
        for _ in range(90):
            _disc(pen, rng.uniform(0, w), rng.uniform(0, h * 0.6), rng.uniform(0.5, 1.5) * SCALE, (220, 225, 250))
    SCENES[scene](image, pen, w, h, min(w, h), rng, dark, light, sun)
    return image.resize(size, Image.LANCZOS)
