#!/usr/bin/env python3
"""Render the grade letters (SS S A B C D F) as clean sprites: assets/grades/<grade>.png.

The game draws grades as these images (mipmapped) instead of rasterising the font at the
size on screen, so they stay sharp from the song rows (~20 px) to the results (~250 px).
Same look as before: Kanit Black Italic, white at the top into the grade colour at the
bottom, a dark outline and a drop shadow, plus a soft highlight on the upper half.
Rendered at 4x and downsampled for clean edges.

usage: grade_sprites.py [out_dir=assets/grades] [height=256]
"""
import os
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

OUT = sys.argv[1] if len(sys.argv) > 1 else "assets/grades"
H = int(sys.argv[2]) if len(sys.argv) > 2 else 256
FONT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "fonts", "Kanit-BlackItalic.ttf")
# ui::theme colours (grade_color in scenes/mod.rs)
COLORS = {"SS": 0xFFCF3D, "S": 0xFFCF3D, "A": 0xA6FF3D, "B": 0x3DF2FF, "C": 0x8B5CFF, "D": 0xFF3DD0, "F": 0xFF3D5A}
SS = 4


def rgb(h):
    return ((h >> 16) & 255, (h >> 8) & 255, h & 255)


def scale(c, k):
    return tuple(int(v * k) for v in c)


def render(text, color):
    size = H * SS
    font = ImageFont.truetype(FONT, int(size * 0.92))
    pad = int(size * 0.18)
    tmp = Image.new("L", (10, 10))
    l, t, r, b = ImageDraw.Draw(tmp).textbbox((0, 0), text, font=font)
    w, h = r - l + pad * 2, b - t + pad * 2
    ox, oy = pad - l, pad - t
    stroke = max(2, int(size * 0.055))
    gc = rgb(color)
    # Masks: glyph, outline (glyph + stroke), shadow (outline moved down-right).
    glyph = Image.new("L", (w, h))
    ImageDraw.Draw(glyph).text((ox, oy), text, font=font, fill=255)
    outline = Image.new("L", (w, h))
    ImageDraw.Draw(outline).text((ox, oy), text, font=font, fill=255, stroke_width=stroke, stroke_fill=255)
    shadow = Image.new("L", (w, h))
    sh = int(size * 0.045)
    ImageDraw.Draw(shadow).text((ox + sh * 0.6, oy + sh), text, font=font, fill=255, stroke_width=stroke, stroke_fill=255)
    shadow = shadow.filter(ImageFilter.GaussianBlur(size * 0.012))
    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    # Shadow, then the outline in the grade's dark tone.
    out.paste(Image.new("RGBA", (w, h), scale(gc, 0.18) + (255,)), (0, 0), shadow.point(lambda v: int(v * 0.85)))
    out.paste(Image.new("RGBA", (w, h), scale(gc, 0.32) + (255,)), (0, 0), outline)
    # Face: vertical gradient white -> grade colour over the glyph's own height.
    top, bot = oy + t, oy + b
    face = Image.new("RGBA", (w, h))
    fd = ImageDraw.Draw(face)
    for y in range(h):
        k = min(1.0, max(0.0, (y - top) / max(1, bot - top)))
        k = k ** 0.85
        c = tuple(int(255 * (1 - k) + gc[i] * k) for i in range(3))
        fd.line([(0, y), (w, y)], fill=c + (255,))
    out.paste(face, (0, 0), glyph)
    # Soft highlight on the upper part of the face.
    hl = Image.new("L", (w, h))
    hd = ImageDraw.Draw(hl)
    mid = top + (bot - top) * 0.42
    for y in range(int(top), int(mid)):
        hd.line([(0, y), (w, y)], fill=int(70 * (1 - (y - top) / max(1, mid - top))))
    hl = Image.composite(hl, Image.new("L", (w, h)), glyph)
    out.paste(Image.new("RGBA", (w, h), (255, 255, 255, 255)), (0, 0), hl)
    bbox = out.getbbox()
    out = out.crop(bbox)
    tw = max(1, round(out.width / SS))
    th = max(1, round(out.height / SS))
    return out.resize((tw, th), Image.LANCZOS)


os.makedirs(OUT, exist_ok=True)
for g, c in COLORS.items():
    im = render(g, c)
    im.save(os.path.join(OUT, f"{g}.png"), optimize=True)
    print(f"{g}: {im.size}")
