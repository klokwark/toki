#!/usr/bin/env python3
"""Final brand assets.

usage: brand_assets.py social <out_dir>   chrome sticker over (a) the beat-clock hole, (b) a black hole
       brand_assets.py appicon             Beat Clock -> assets/icon/ (dock PNG + 16/32/64 raw RGBA)
"""
import math
import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import icon_concepts as ic  # noqa: E402

S, C = ic.S, ic.C
XX, YY = ic.XX, ic.YY
ROOT = ic.ROOT


def rounded(img, n=1024):
    out = img.resize((n, n), Image.LANCZOS).convert("RGBA")
    out.putalpha(ic.squircle(n))
    return out


def save_pair(cv, out, slug):
    img = cv.image()
    rounded(img).save(f"{out}/{slug}.png")
    img.resize((1024, 1024), Image.LANCZOS).save(f"{out}/{slug}-square.png")
    print("saved", slug)


def sticker_clock():
    cv = ic.clock(center_t=False, head=322.0)
    ic.chrome_word(cv, size=560, cy=C + 40, rot=8)
    return cv


def black_hole(cv, cx, cy, rh, tilt=-9.0):
    a = math.radians(tilt)
    dx, dy = XX - cx, YY - cy
    u = dx * math.cos(a) + dy * math.sin(a)
    v = -dx * math.sin(a) + dy * math.cos(a)
    r = np.hypot(u, v)
    hot, mid, cool = np.array([1.0, 0.88, 0.97]), ic.FUCHSIA[:3], ic.VIOLET[:3]

    def colour(t):
        t = np.clip(t, 0, 1)[..., None]
        return np.where(t < 0.35, hot * (1 - t / 0.35) + mid * (t / 0.35), mid * (1 - (t - 0.35) / 0.65) + cool * ((t - 0.35) / 0.65))

    def smooth(e0, e1, x):
        t = np.clip((x - e0) / (e1 - e0), 0, 1)
        return t * t * (3 - 2 * t)

    doppler = 1.0 + 0.6 * np.clip(-u / np.maximum(r, 1), -1, 1)
    # accretion disk seen almost edge-on
    rho = np.hypot(u, v / 0.17)
    band = smooth(1.12 * rh, 1.35 * rh, rho) * (1 - smooth(2.4 * rh, 3.1 * rh, rho))
    disk_i = band * (1.3 * rh / np.maximum(rho, 1)) ** 1.4 * doppler
    disk_c = colour((rho / rh - 1.12) / 1.9)
    # lensed far side: arcs over the top (wide) and under the bottom (thin)
    top = np.clip(-v / np.maximum(r, 1) * 1.4 + 0.25, 0, 1)
    bot = np.clip(v / np.maximum(r, 1) * 1.4 - 0.2, 0, 1)
    arc = np.exp(-((r - 1.42 * rh) / (0.2 * rh)) ** 2) * top + 0.55 * np.exp(-((r - 1.12 * rh) / (0.07 * rh)) ** 2) * bot
    arc_i = arc * doppler * 0.95
    arc_c = colour((r / rh - 1.05) / 1.1)
    behind = (v < 0)
    # back half of the disk + lensed arcs, then the shadow, then the photon ring, then the front half
    em_back = np.concatenate([disk_c * 1.0, (disk_i * behind)[..., None]], -1)
    em_arc = np.concatenate([arc_c, arc_i[..., None]], -1)
    for em in (em_back, em_arc):
        cv.add(ic.blur(np.clip(em, 0, 1), 40), 0.9)
        cv.add(np.clip(em, 0, 1), 1.0)
    shadow = np.clip((rh - r) / 3.0, 0, 1)[..., None]
    cv.rgb = cv.rgb * (1 - shadow)
    ring = np.exp(-((r - 1.03 * rh) / (0.018 * rh)) ** 2)
    em_ring = np.concatenate([np.broadcast_to(hot, (S, S, 3)), (ring * doppler * 0.9)[..., None]], -1)
    cv.add(ic.blur(np.clip(em_ring, 0, 1), 18), 1.2)
    cv.add(np.clip(em_ring, 0, 1), 1.0)
    em_front = np.concatenate([disk_c, (disk_i * (~behind))[..., None]], -1)
    cv.add(ic.blur(np.clip(em_front, 0, 1), 40), 0.9)
    cv.add(np.clip(em_front, 0, 1), 1.0)


def sticker_hole():
    cv = ic.Canvas()
    cv.over(ic.radial(C, C, 1500, ic.hexc("1a1040"), ic.NIGHT, 0.8))
    rng = np.random.default_rng(7)
    stars = Image.new("L", (S, S), 0)
    d = ImageDraw.Draw(stars)
    for _ in range(260):
        x, y, s = rng.uniform(0, S), rng.uniform(0, S), rng.uniform(1.5, 4.5)
        d.ellipse([x - s, y - s, x + s, y + s], fill=int(rng.uniform(90, 255)))
    cv.add(ic.fill(stars, ic.WHITE), 0.8)
    black_hole(cv, C, C - 30, 400)
    ic.chrome_word(cv, size=560, cy=C + 60, rot=8)
    ic.star(cv, 1720, 360, 110)
    ic.star(cv, 300, 1700, 70)
    ic.vignette(cv, 0.4)
    return cv


def appicon():
    out = f"{ROOT}/assets/icon"
    os.makedirs(out, exist_ok=True)
    img = ic.clock().image()
    icon = rounded(img, 1024)
    icon.save(f"{out}/toki-1024.png")
    # macOS dock: 824 px squircle centred on a 1024 canvas with a soft shadow (Big Sur grid)
    dock = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    sh = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    sh.paste((0, 0, 0, 110), (100, 112), ic.squircle(824))
    dock = Image.alpha_composite(dock, sh.filter(ImageFilter.GaussianBlur(14)))
    dock.alpha_composite(rounded(img, 824), (100, 100))
    dock.save(f"{out}/toki-dock.png", optimize=True)
    for n in (16, 32, 64):
        small = rounded(img, n)
        open(f"{out}/icon{n}.rgba", "wb").write(small.tobytes())
    print("app icon written to", out)


if __name__ == "__main__":
    if sys.argv[1] == "social":
        o = sys.argv[2]
        os.makedirs(o, exist_ok=True)
        save_pair(sticker_clock(), o, "toki-social-beatclock")
        save_pair(sticker_hole(), o, "toki-social-blackhole")
    else:
        appicon()
