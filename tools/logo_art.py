#!/usr/bin/env python3
"""Render the in-game logo art (assets/logo/*.png) from the Euphonia brand vectors.

    python3 tools/logo_art.py [brand folder]     (default: branding/euphonia, the brand kit)

Writes three images the game embeds (src/logo.rs reads them; the layouts there must match):
  wordmark.png  the letters of "euphonia" without the ball-o, white
  ball.png      the ball (the o), brand pink
  mark.png      the mark "Hit": pink ball above a tilted white paddle

Design units: wordmark = SVG units / 10 (baseline y = 0), mark = SVG units around the centre of
its viewBox. Every image is a multiple of 16 px on both sides (5 exact mip levels), rendered at
4x and box-filtered down, with colours bled into the transparent border so mipmaps don't darken
the edges.
"""
import math
import os
import re
import sys

import numpy as np
from PIL import Image, ImageDraw

PINK = (0xE0, 0x5C, 0xD5)
WHITE = (255, 255, 255)
SS = 4

# euphonia-wordmark-lower-*.svg: the letters (Inter Display ExtraBold, outlined) and the ball-o.
BALL_C = (5393.2, -528.0)
BALL_R = 552.0

# euphonia-mark-*.svg, viewBox 17.72 19.00 64.56 64.56.
MARK_CENTRE = (50.0, 51.28)
MARK_BALL = ((50.0, 38.0), 16.0)
MARK_PAD = (24.0, 66.0, 52.0, 11.0, 5.5, -8.0, (50.0, 71.5))  # x, y, w, h, rx, rotate°, about

# Sheets (must match BODY / BALL / MARK in src/logo.rs).
BODY = dict(file="wordmark.png", min=(-8.0, -166.0), size=(896.0, 224.0), scale=2.5)
BALL = dict(file="ball.png", min=(BALL_C[0] / 10 - 64.0, BALL_C[1] / 10 - 64.0), size=(128.0, 128.0), scale=2.5)
MARK = dict(file="mark.png", min=(-36.0, -36.0), size=(72.0, 72.0), scale=8.0)


def subpaths(d):
    """Polylines of an SVG path with absolute M/L/H/V/C/Z (what the brand SVGs use)."""
    toks = re.findall(r"[MLHVCZmlhvcz]|-?\d*\.?\d+(?:e-?\d+)?", d)
    out, cur, pos, i, cmd = [], [], (0.0, 0.0), 0, None
    def num():
        nonlocal i
        v = float(toks[i]); i += 1
        return v
    while i < len(toks):
        if re.match(r"[A-Za-z]", toks[i]):
            cmd = toks[i]; i += 1
            if cmd.islower():
                raise SystemExit("relative path commands aren't supported")
            if cmd == "Z":
                if cur:
                    out.append(cur)
                cur = []
                continue
        if cmd == "M":
            if cur:
                out.append(cur)
            pos = (num(), num()); cur = [pos]; cmd = "L"
        elif cmd == "L":
            pos = (num(), num()); cur.append(pos)
        elif cmd == "H":
            pos = (num(), pos[1]); cur.append(pos)
        elif cmd == "V":
            pos = (pos[0], num()); cur.append(pos)
        elif cmd == "C":
            p1, p2, p3 = (num(), num()), (num(), num()), (num(), num())
            p0 = pos
            for k in range(1, 25):
                t = k / 24
                a, b, c, e = (1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t * t, t ** 3
                cur.append((a * p0[0] + b * p1[0] + c * p2[0] + e * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + e * p3[1]))
            pos = p3
        else:
            raise SystemExit(f"path command {cmd} isn't supported")
    if cur:
        out.append(cur)
    return out


def canvas(sheet):
    w = round(sheet["size"][0] * sheet["scale"]) * SS
    h = round(sheet["size"][1] * sheet["scale"]) * SS
    assert (w // SS) % 16 == 0 and (h // SS) % 16 == 0, sheet["file"]
    return w, h


def to_px(sheet, x, y):
    """Design point -> supersampled pixel."""
    s = sheet["scale"] * SS
    return ((x - sheet["min"][0]) * s, (y - sheet["min"][1]) * s)


def layer(sheet, draw_fn):
    """Coverage mask (float 0..1) at the final size: drawn at SSx, box-filtered."""
    w, h = canvas(sheet)
    im = Image.new("L", (w, h), 0)
    draw_fn(im)
    a = np.asarray(im, dtype=np.float32) / 255.0
    return a.reshape(h // SS, SS, w // SS, SS).mean(axis=(1, 3))


def compose(sheet, layers):
    """Stack (mask, colour) layers over transparency; straight alpha; bleed the border."""
    h, w = layers[0][0].shape
    rgb = np.zeros((h, w, 3), np.float32)
    al = np.zeros((h, w), np.float32)
    for m, col in layers:
        c = np.array(col, np.float32) / 255.0
        rgb = rgb * (1 - m[..., None]) + c * m[..., None]  # premultiplied "over"
        al = al * (1 - m) + m
    out = np.zeros((h, w, 4), np.uint8)
    safe = np.maximum(al, 1e-6)[..., None]
    out[..., :3] = np.clip(np.round(rgb / safe * 255), 0, 255).astype(np.uint8)
    out[..., 3] = np.clip(np.round(al * 255), 0, 255).astype(np.uint8)
    bleed(out, 16)
    return Image.fromarray(out, "RGBA")


def bleed(px, passes):
    filled = px[..., 3] > 0
    for _ in range(passes):
        acc = np.zeros(px.shape[:2] + (3,), np.float32)
        n = np.zeros(px.shape[:2], np.float32)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dx == 0 and dy == 0:
                    continue
                f = np.roll(np.roll(filled, dy, 0), dx, 1)
                c = np.roll(np.roll(px[..., :3].astype(np.float32), dy, 0), dx, 1)
                acc += c * f[..., None]
                n += f
        grow = (~filled) & (n > 0)
        if not grow.any():
            break
        px[grow, :3] = (acc[grow] / n[grow][:, None]).astype(np.uint8)
        filled = filled | grow


def word_path(brand):
    svg = open(os.path.join(brand, "wordmark", "lowercase", "euphonia-wordmark-lower-white.svg")).read()
    return re.search(r'<path[^>]* d="([^"]+)"', svg).group(1)


def main():
    brand = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "branding", "euphonia")
    out = os.path.join(os.path.dirname(__file__), "..", "assets", "logo")
    d = word_path(brand)

    # Letters: even-odd fill (counters of e, p, a are holes).
    def letters(im):
        acc = np.zeros((im.size[1], im.size[0]), bool)
        for sp in subpaths(d):
            m = Image.new("1", im.size, 0)
            ImageDraw.Draw(m).polygon([to_px(BODY, x / 10, y / 10) for x, y in sp], fill=1)
            acc ^= np.asarray(m, bool)
        im.paste(Image.fromarray((acc * 255).astype(np.uint8)))
    Image.Image.save(compose(BODY, [(layer(BODY, letters), WHITE)]), os.path.join(out, BODY["file"]))

    def disc(sheet, c, r):
        def f(im):
            x, y = to_px(sheet, *c)
            s = sheet["scale"] * SS
            ImageDraw.Draw(im).ellipse([x - r * s, y - r * s, x + r * s, y + r * s], fill=255)
        return f
    Image.Image.save(compose(BALL, [(layer(BALL, disc(BALL, (BALL_C[0] / 10, BALL_C[1] / 10), BALL_R / 10)), PINK)]), os.path.join(out, BALL["file"]))

    cx, cy = MARK_CENTRE
    (bx, by), br = MARK_BALL
    def pad(im):
        x, y, w, h, rx, rot, (ox, oy) = MARK_PAD
        pts = []
        for (qx, qy, a0) in [(x + w - rx, y + rx, -90), (x + w - rx, y + h - rx, 0), (x + rx, y + h - rx, 90), (x + rx, y + rx, 180)]:
            for k in range(0, 13):
                a = math.radians(a0 + k * 90 / 12)
                pts.append((qx + rx * math.cos(a), qy + rx * math.sin(a)))
        t = math.radians(rot)
        pts = [(ox + (px - ox) * math.cos(t) - (py - oy) * math.sin(t), oy + (px - ox) * math.sin(t) + (py - oy) * math.cos(t)) for px, py in pts]
        ImageDraw.Draw(im).polygon([to_px(MARK, px - cx, py - cy) for px, py in pts], fill=255)
    Image.Image.save(compose(MARK, [(layer(MARK, disc(MARK, (bx - cx, by - cy), br)), PINK), (layer(MARK, pad), WHITE)]), os.path.join(out, MARK["file"]))
    for s in (BODY, BALL, MARK):
        im = Image.open(os.path.join(out, s["file"]))
        print(f"{s['file']}: {im.size[0]}x{im.size[1]}")


if __name__ == "__main__":
    main()
