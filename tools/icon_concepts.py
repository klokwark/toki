#!/usr/bin/env python3
"""Toki logo / app-icon concepts. Renders at 2048 px, saves 1024 px PNGs:
<out>/NN-name.png (rounded app icon, transparent corners), NN-name-social.png (full square,
circle-safe) and sheet.png (all five + circle crops + small sizes).
usage: icon_concepts.py <out_dir>   (needs numpy + pillow)
"""
import math
import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

OUT = sys.argv[1] if __name__ == "__main__" else None
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONT = f"{ROOT}/assets/fonts/Kanit-BlackItalic.ttf"
UIF = f"{ROOT}/assets/fonts/ChakraPetch-Bold.ttf"
S = 2048
C = S / 2
if OUT:
    os.makedirs(OUT, exist_ok=True)


def hexc(h, a=1.0):
    h = h.lstrip("#")
    return np.array([int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)] + [a], np.float32)


NIGHT, DEEP, PLUM = hexc("07060f"), hexc("0f0c22"), hexc("2a1060")
FUCHSIA, VIOLET, CYAN, AMBER = hexc("ff4fd8"), hexc("7c4dff"), hexc("3df2ff"), hexc("ffcf3d")
WHITE, LAV = hexc("ffffff"), hexc("d8cfff")
YY, XX = np.mgrid[0:S, 0:S].astype(np.float32)


class Canvas:
    def __init__(self):
        self.rgb = np.zeros((S, S, 3), np.float32)

    def over(self, rgba):
        a = rgba[..., 3:4]
        self.rgb = self.rgb * (1 - a) + rgba[..., :3] * a

    def add(self, rgba, k=1.0):
        self.rgb += rgba[..., :3] * rgba[..., 3:4] * k

    def image(self):
        return Image.fromarray((np.clip(self.rgb, 0, 1) * 255).astype(np.uint8), "RGB")


def L():
    return Image.new("L", (S, S), 0)


def arr(mask):
    return np.asarray(mask, np.float32)[..., None] / 255


def fill(mask, color):
    """Solid or per-pixel colour (HxWx4) through an L mask -> RGBA array."""
    m = arr(mask) if isinstance(mask, Image.Image) else mask
    col = np.broadcast_to(color, (S, S, 4)).copy()
    col[..., 3:4] *= m
    return col


def lin(c0, c1, angle, lo=None, hi=None):
    a = math.radians(angle)
    d = XX * math.cos(a) + YY * math.sin(a)
    lo = d.min() if lo is None else lo
    hi = d.max() if hi is None else hi
    t = np.clip((d - lo) / (hi - lo), 0, 1)[..., None]
    return c0 * (1 - t) + c1 * t


def radial(cx, cy, r, c0, c1, p=1.0):
    t = np.clip(np.hypot(XX - cx, YY - cy) / r, 0, 1)[..., None] ** p
    return c0 * (1 - t) + c1 * t


def blur(rgba, r):
    img = Image.fromarray((np.clip(rgba, 0, 1) * 255).astype(np.uint8), "RGBA")
    # premultiply so the blur doesn't bleed black
    pm = np.asarray(img, np.float32) / 255
    pm[..., :3] *= pm[..., 3:4]
    b = Image.fromarray((pm * 255).astype(np.uint8), "RGBA").filter(ImageFilter.GaussianBlur(r))
    out = np.asarray(b, np.float32) / 255
    a = np.maximum(out[..., 3:4], 1e-4)
    out[..., :3] /= a
    return np.clip(out, 0, 1)


def sphere(cv, cx, cy, r, c0, c1, glow=0.9):
    d = np.hypot(XX - cx, YY - cy)
    inside = np.clip((r - d) / 2.5, 0, 1)[..., None]
    nx, ny = (XX - cx) / r, (YY - cy) / r
    base = lin(c0, c1, 45, (cx - r) * 0.707 + (cy - r) * 0.707, (cx + r) * 0.707 + (cy + r) * 0.707)
    nz = np.sqrt(np.clip(1 - nx * nx - ny * ny, 0, 1))[..., None]
    light = 0.55 + 0.45 * np.clip(-0.45 * nx - 0.55 * ny + 0.7 * nz[..., 0], 0, 1)[..., None]
    rgb = base[..., :3] * light
    spec = np.exp(-(((nx + 0.38) ** 2 + (ny + 0.42) ** 2) / 0.035))[..., None]
    rgb = rgb + spec * 0.9
    rim = np.clip((d / r - 0.82) / 0.18, 0, 1)[..., None] * inside
    rgb = rgb + rim * 0.25 * c0[:3]
    if glow:
        g = np.exp(-np.clip(d - r, 0, None) / (r * 0.55))[..., None] * (d > r)[..., None]
        cv.add(np.concatenate([np.broadcast_to(c0[:3], (S, S, 3)), g * glow], -1))
    cv.over(np.concatenate([rgb, inside], -1))


def text_mask(txt, size, cx, cy, stroke=0, font=FONT, rot=0.0):
    m = L()
    f = ImageFont.truetype(font, size)
    ImageDraw.Draw(m).text((cx, cy), txt, font=f, anchor="mm", stroke_width=stroke, stroke_fill=255, fill=255)
    if rot:
        m = m.rotate(rot, resample=Image.BICUBIC, center=(cx, cy))
    return m


def poly_mask(pts):
    m = L()
    ImageDraw.Draw(m).polygon([tuple(p) for p in pts], fill=255)
    return m


def shift(mask, dx, dy):
    return mask.transform(mask.size, Image.AFFINE, (1, 0, -dx, 0, 1, -dy), resample=Image.BICUBIC)


def star(cv, x, y, r, color=WHITE, glow=True, thin=0.16):
    pts = []
    for k in range(8):
        a = k * math.pi / 4 - math.pi / 2
        rr = r if k % 2 == 0 else r * thin
        pts.append((x + rr * math.cos(a), y + rr * math.sin(a)))
    m = poly_mask(pts)
    if glow:
        cv.add(blur(fill(m, color), r * 0.35), 0.8)
    cv.over(fill(m, color))


def halftone(cv, color, value_fn, step=46, rmax=15):
    m = L()
    d = ImageDraw.Draw(m)
    for j in range(0, S + step, step):
        for i in range(0, S + step, step):
            x = i + (step / 2 if (j // step) % 2 else 0)
            v = value_fn(x, j)
            r = rmax * v
            if r > 1.2:
                d.ellipse([x - r, j - r, x + r, j + r], fill=255)
    cv.over(fill(m, color))


def paddle(cv, cx, cy, w, h, color=WHITE, glow=0.8, slant=0.18):
    s = h * slant * 4
    m = poly_mask([(cx - w / 2 + s, cy - h / 2), (cx + w / 2 + s, cy - h / 2), (cx + w / 2 - s, cy + h / 2), (cx - w / 2 - s, cy + h / 2)])
    if glow:
        cv.add(blur(fill(m, color), h * 1.4), glow)
    cv.over(fill(m, color))


def vignette(cv, k=0.55):
    d = np.hypot(XX - C, YY - C) / (S * 0.72)
    cv.rgb *= (1 - k * np.clip(d, 0, 1) ** 2.2)[..., None]


# ---------------------------------------------------------------- 1. IMPACT — the T is the paddle
def impact():
    cv = Canvas()
    cv.over(radial(C, 760, 1500, PLUM, NIGHT, 0.8))
    # light beam from the top right
    beam = poly_mask([(1500, -100), (2300, -100), (900, 2200), (300, 2200)])
    cv.add(fill(beam, hexc("8b5cff", 0.10)))
    tm = text_mask("T", 1720, C - 40, C + 140)
    cv.over(fill(shift(tm, 34, 40), hexc("1a0f3a")))
    cv.over(fill(tm, lin(WHITE, LAV, 90, 300, 1900)))
    # impact on the crossbar
    ix, iy = 1290, 455
    ring = L()
    dr = ImageDraw.Draw(ring)
    for k, (rx, ry, w) in enumerate([(520, 120, 26), (330, 76, 18)]):
        dr.ellipse([ix - rx, iy - ry, ix + rx, iy + ry], outline=255, width=w)
    cv.add(blur(fill(ring, FUCHSIA), 22), 1.4)
    cv.add(fill(ring, hexc("ffb3ef")), 0.9)
    for k in range(9):  # sparks
        a = math.radians(-170 + k * 20 + (7 if k % 2 else 0))
        r0, r1 = 230, 420 + 90 * (k % 3)
        x0, y0 = ix + r0 * math.cos(a), iy + r0 * math.sin(a) * 0.55
        x1, y1 = ix + r1 * math.cos(a), iy + r1 * math.sin(a) * 0.55
        nx, ny = -(y1 - y0), x1 - x0
        n = math.hypot(nx, ny)
        nx, ny = nx / n * 9, ny / n * 9
        m = poly_mask([(x0 + nx, y0 + ny), (x1, y1), (x0 - nx, y0 - ny)])
        cv.add(blur(fill(m, AMBER), 6), 1.0)
        cv.over(fill(m, hexc("fff2c8")))
    # streak the ball came down
    bx, by, br = ix + 60, iy - 250, 175
    st = poly_mask([(bx - br * 0.8, by - br * 0.5), (2300, -700), (2400, -500), (bx + br * 0.6, by + br * 0.75)])
    grad = lin(hexc("ff4fd8", 0.9), hexc("7c4dff", 0.0), -35, None, None)
    cv.add(blur(fill(st, grad), 30), 1.2)
    sphere(cv, bx, by, br, FUCHSIA, VIOLET, 1.1)
    vignette(cv, 0.5)
    return cv


# ---------------------------------------------------------------- 2. HOOP — the ball shot through the O
def hoop():
    cv = Canvas()
    cv.over(radial(C, C, 1450, hexc("241650"), NIGHT, 0.9))
    halftone(cv, hexc("8b5cff", 0.10), lambda x, y: max(0, 1 - math.hypot(x - C, y - C) / 1300))
    lay = L()
    d = ImageDraw.Draw(lay)
    rx, ry, w = 600, 700, 250
    d.ellipse([C - rx, C - ry, C + rx, C + ry], fill=255)
    d.ellipse([C - rx + w, C - ry + w, C + rx - w, C + ry - w], fill=0)
    ring = lay.rotate(-28, resample=Image.BICUBIC, center=(C, C - 60)).transform((S, S), Image.AFFINE, (1, 0.2, -C * 0.2, 0, 1, 0), resample=Image.BICUBIC)
    ring = shift(ring, 0, -70)
    cv.over(fill(shift(ring, 30, 38), hexc("1a0f3a")))
    cv.add(blur(fill(ring, FUCHSIA), 70), 0.55)
    cv.over(fill(ring, lin(FUCHSIA, VIOLET, 50)))
    # comet: from the lower left, through the hole, out to the top right
    trail = poly_mask([(-200, 1900), (-60, 2120), (C + 150, C - 10), (C + 40, C - 150)])
    cv.add(blur(fill(trail, lin(hexc("ffffff", 0.0), hexc("ffd6f6", 0.95), -40, -800, 1200)), 26), 1.0)
    sphere(cv, C + 95, C - 95, 165, WHITE, hexc("ffd0f5"), 0.9)
    # chroma fringe on the ball's leading edge
    paddle(cv, C - 20, 1700, 1050, 92)
    star(cv, 1640, 380, 120)
    star(cv, 430, 520, 60)
    vignette(cv, 0.45)
    return cv


# ---------------------------------------------------------------- 3. BEAT CLOCK — toki means "time"
def clock(center_t=True, head=300.0):
    cv = Canvas()
    cv.over(radial(C, C, 1400, hexc("16123a"), NIGHT, 1.0))
    ang = np.degrees(np.arctan2(XX - C, -(YY - C))) % 360  # 0 at 12 o'clock, clockwise
    dist = np.hypot(XX - C, YY - C)
    # sweep trail (conic) behind the ball
    sweep = np.clip(ang / head, 0, 1) ** 2.2 * (ang <= head)
    ann = ((dist > 560) & (dist < 760)).astype(np.float32)
    col = lin(VIOLET, FUCHSIA, 0)
    tcol = np.concatenate([np.broadcast_to(FUCHSIA[:3], (S, S, 3)) * 0.6 + VIOLET[:3] * 0.4 * (1 - sweep[..., None]), (sweep * ann * 0.55)[..., None]], -1)
    cv.add(blur(tcol, 12), 1.0)
    # 16 beat ticks
    for k in range(16):
        a = math.radians(k * 22.5)
        down = k % 4 == 0
        r0, r1 = (800, 960) if down else (830, 925)
        wdt = 34 if down else 20
        sx, sy = math.sin(a), -math.cos(a)
        px, py = math.cos(a) * wdt, math.sin(a) * wdt
        m = poly_mask([(C + sx * r0 + px, C + sy * r0 + py), (C + sx * r1 + px, C + sy * r1 + py), (C + sx * r1 - px, C + sy * r1 - py), (C + sx * r0 - px, C + sy * r0 - py)])
        lit = k * 22.5 <= head
        t = k / 15
        c = FUCHSIA * (1 - t) + CYAN * t if lit else hexc("3a3466")
        if lit:
            cv.add(blur(fill(m, c), 18), 0.9)
        cv.over(fill(m, c))
    # the ball at the head of the sweep
    a = math.radians(head)
    sphere(cv, C + math.sin(a) * 660, C - math.cos(a) * 660, 150, WHITE, hexc("cfe9ff"), 1.2)
    if center_t:
        tm = text_mask("T", 760, C - 10, C + 40)
        cv.over(fill(shift(tm, 18, 22), hexc("120d2c")))
        cv.over(fill(tm, lin(WHITE, LAV, 90, 700, 1350)))
    vignette(cv, 0.35)
    return cv


# ---------------------------------------------------------------- 4. LANE — the game itself
def lane():
    cv = Canvas()
    cv.over(fill(L(), NIGHT))
    halftone(cv, hexc("ffffff", 0.16), lambda x, y: max(0, min(1, (abs(x - C) / 1024) * (1 - y / 2048) * 1.6)), step=52, rmax=18)
    hz, by = 640, 2048
    court = poly_mask([(C - 150, hz), (C + 150, hz), (C + 1250, by), (C - 1250, by)])
    cv.over(fill(court, lin(hexc("0d0b14"), hexc("2a2440"), 90, hz, by)))
    rails = L()
    d = ImageDraw.Draw(rails)
    d.line([(C - 150, hz), (C - 1250, by)], fill=255, width=16)
    d.line([(C + 150, hz), (C + 1250, by)], fill=255, width=16)
    for k in range(1, 6):  # beat lines, closer together toward the horizon
        t = (k / 6) ** 1.8
        y = hz + (by - hz) * t
        hw = 150 + 1100 * t
        d.line([(C - hw, y), (C + hw, y)], fill=170, width=int(4 + 8 * t))
    cv.add(blur(fill(rails, WHITE), 14), 0.7)
    cv.over(fill(rails, hexc("ffffff", 0.85)))
    # horizon flare
    cv.add(blur(fill(poly_mask([(C - 700, hz - 6), (C + 700, hz - 6), (C + 700, hz + 6), (C - 700, hz + 6)]), FUCHSIA), 40), 1.4)
    # light pool + paddle
    pool = L()
    ImageDraw.Draw(pool).ellipse([C - 520, 1600, C + 520, 1830], fill=255)
    cv.add(blur(fill(pool, FUCHSIA), 70), 0.9)
    paddle(cv, C, 1715, 760, 70, glow=1.2, slant=0.0)
    # ball + trail from the horizon
    tr = poly_mask([(C - 8, hz), (C + 8, hz), (C + 210, 1040), (C - 210, 1040)])
    cv.add(blur(fill(tr, lin(hexc("ff4fd8", 0.0), hexc("ff4fd8", 0.9), 90, hz, 1100)), 30), 1.0)
    sphere(cv, C, 1080, 230, FUCHSIA, VIOLET, 1.3)
    star(cv, 1720, 330, 110)
    star(cv, 330, 900, 55)
    vignette(cv, 0.4)
    return cv


# ---------------------------------------------------------------- 5. CHROME STICKER — Y2K wordmark
def chrome_word(cv, txt="TOKI", size=640, cx=C, cy=C + 20, rot=8, plate_col=WHITE):
    """White sticker plate, deep extrusion, black outline and banded chrome face."""
    plate = text_mask(txt, size, cx, cy, stroke=int(size * 0.11), rot=rot)
    cv.over(blur(fill(shift(plate, 30, 40), hexc("000000", 0.75)), 26))
    cv.over(fill(plate, plate_col))
    face = text_mask(txt, size, cx, cy, rot=rot)
    for k in range(18, 0, -1):  # extrusion
        cv.over(fill(shift(face, k * 1.6, k * 2.2), hexc("1c0b33")))
    outline = text_mask(txt, size, cx, cy, stroke=int(size * 0.016), rot=rot)
    cv.over(fill(outline, hexc("0b0614")))
    t = np.clip((YY - (cy - size * 0.4)) / (size * 0.8), 0, 1)
    bands = 0.5 + 0.5 * np.cos(t * math.pi * 2.6 + 0.4)
    chrome = (0.55 + 0.45 * bands)[..., None] * np.array([1.0, 0.98, 1.0], np.float32)
    low = (t > 0.52)[..., None]
    chrome = chrome * (1 - 0.25 * low) + 0.25 * low * np.array([0.75, 0.62, 1.0], np.float32)
    cv.over(fill(face, np.concatenate([chrome, np.ones((S, S, 1), np.float32)], -1)))


def sticker():
    cv = Canvas()
    cv.over(lin(hexc("ff4fd8"), hexc("5a2bd6"), 120))
    halftone(cv, hexc("ffffff", 0.22), lambda x, y: max(0, 1 - y / 1500) * 0.9, step=40, rmax=14)
    chrome_word(cv)
    star(cv, 1700, 560, 130)
    star(cv, 360, 1440, 90)
    star(cv, 1560, 1520, 55)
    sphere(cv, 1640, 1640, 110, FUCHSIA, VIOLET, 0.6)
    return cv


CONCEPTS = [("01-impact", "IMPACT", impact), ("02-hoop", "HOOP", hoop), ("03-beat-clock", "BEAT CLOCK", clock),
            ("04-lane", "LANE", lane), ("05-chrome-sticker", "CHROME STICKER", sticker)]


def squircle(n, k=0.2237):
    m = Image.new("L", (n * 4, n * 4), 0)
    ImageDraw.Draw(m).rounded_rectangle([0, 0, n * 4 - 1, n * 4 - 1], radius=int(n * 4 * k), fill=255)
    return m.resize((n, n), Image.LANCZOS)


def circle(n):
    m = Image.new("L", (n * 4, n * 4), 0)
    ImageDraw.Draw(m).ellipse([0, 0, n * 4 - 1, n * 4 - 1], fill=255)
    return m.resize((n, n), Image.LANCZOS)


def main():
    icons = []
    for slug, name, fn in CONCEPTS:
        img = fn().image().resize((1024, 1024), Image.LANCZOS)
        img.save(f"{OUT}/{slug}-social.png")
        icon = img.convert("RGBA")
        icon.putalpha(squircle(1024))
        icon.save(f"{OUT}/{slug}.png")
        icons.append((name, img))
        print("saved", slug)

    # contact sheet
    W, H = 2000, 1000
    sheet = Image.new("RGB", (W, H), (10, 8, 20))
    d = ImageDraw.Draw(sheet)
    lab = ImageFont.truetype(UIF, 30)
    small = ImageFont.truetype(UIF, 20)
    for i, (name, img) in enumerate(icons):
        x0 = 40 + i * 392
        big = img.resize((360, 360), Image.LANCZOS).convert("RGBA")
        big.putalpha(squircle(360))
        sheet.paste(big, (x0, 60), big)
        circ = img.resize((200, 200), Image.LANCZOS).convert("RGBA")
        circ.putalpha(circle(200))
        sheet.paste(circ, (x0, 470), circ)
        for j, n in enumerate((96, 58, 32)):
            sm = img.resize((n, n), Image.LANCZOS).convert("RGBA")
            sm.putalpha(squircle(n))
            sheet.paste(sm, (x0 + 220 + (j > 0) * 0, 470 + [0, 110, 182][j]), sm)
        d.text((x0, 720), f"{i + 1}  {name}", font=lab, fill=(242, 240, 255))
    d.text((40, 950), "app icon (rounded)  ·  social avatar (circle)  ·  small sizes", font=small, fill=(143, 136, 194))
    sheet.save(f"{OUT}/sheet.png")
    print("sheet done")


if __name__ == "__main__":
    main()
