#!/usr/bin/env python3
"""App icons from the Euphonia brand kit (the dark icon tile).

    python3 tools/app_icons.py [brand folder]     (default: branding/euphonia, the brand kit)

Writes into assets/icon/:
  euphonia-macos.png   1024 px macOS icon: the tile at 824 px with Apple's padding and a soft
                       shadow (scripts/bundle_macos.sh makes the .icns from it; src/icon.rs sets
                       it as the dock icon while the game runs)
  euphonia.ico         Windows exe icon (build.rs), 16-256 px from the brand's sized tiles
  icon16/32/64.rgba    window icon, raw RGBA (src/icon.rs)
Android launcher icons (scripts/android/res/mipmap-*/ic_launcher.png): the brand's round dark icon,
resized to each density.
"""
import os
import sys

from PIL import Image, ImageFilter


def tile(brand, size):
    p = os.path.join(brand, "icon", "tile", f"euphonia-icon-tile-dark-{size}.png")
    if os.path.exists(p):
        return Image.open(p).convert("RGBA")
    big = Image.open(os.path.join(brand, "icon", "tile", "euphonia-icon-tile-dark-1024.png")).convert("RGBA")
    return big.resize((size, size), Image.LANCZOS)


def main():
    brand = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "branding", "euphonia")
    out = os.path.join(os.path.dirname(__file__), "..", "assets", "icon")
    big = tile(brand, 1024)

    # macOS: 824 px shape centred on a 1024 canvas, shadow below (Apple's icon template).
    body = big.resize((824, 824), Image.LANCZOS)
    shadow = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    a = body.split()[3].point(lambda v: v * 0.45)
    shadow.paste(Image.new("RGBA", body.size, (0, 0, 0, 255)), (100, 112), a)
    shadow = shadow.filter(ImageFilter.GaussianBlur(14))
    mac = shadow.copy()
    mac.alpha_composite(body, (100, 100))
    mac.save(os.path.join(out, "euphonia-macos.png"), optimize=True)

    sizes = [16, 24, 32, 48, 64, 128, 256]
    imgs = [tile(brand, s) for s in sizes]
    imgs[-1].save(os.path.join(out, "euphonia.ico"), sizes=[(s, s) for s in sizes], append_images=imgs[:-1])

    for s in (16, 32, 64):
        open(os.path.join(out, f"icon{s}.rgba"), "wb").write(tile(brand, s).tobytes())

    rnd = Image.open(os.path.join(brand, "icon", "round", "euphonia-icon-round-dark-1024.png")).convert("RGBA")
    res = os.path.join(os.path.dirname(__file__), "..", "scripts", "android", "res")
    for d, s in (("mdpi", 48), ("hdpi", 72), ("xhdpi", 96), ("xxhdpi", 144), ("xxxhdpi", 192)):
        rnd.resize((s, s), Image.LANCZOS).save(os.path.join(res, f"mipmap-{d}", "ic_launcher.png"), optimize=True)
    print("wrote", ", ".join(sorted(os.listdir(out))))


if __name__ == "__main__":
    main()
