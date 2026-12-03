#!/usr/bin/env python3
"""level.json for Everything Goes On (157 BPM): the lane, camera, post, lyrics and triggers.

Usage:
    python3 tools/everything_goes_on_look.py songs/<song-id>

The painted world (skies, sea, clouds, hearts, the custom balls and lane) is the level's
script (level-scripts/everything-goes-on). This document is what the game adds on top of it,
and the whole look on a game too old for the script: per-section colours (stage accent = the
lane, the horizon light and the court wash), a gentle camera that sways in the soft parts and
leans into the drums, a warm tint and a few word moments ("darling",
"everything", the choruses' comets).
"""
import json
import sys

OUT = sys.argv[1]
OFF = 0.4478
BAR = 60.0 / 157.0 * 4


def T(bar, slot=0.0):
    return round(OFF + (bar * 16 + slot) * BAR / 16, 4)


def hexc(h, a=1.0):
    h = h.lstrip("#")
    return [round(int(h[i:i + 2], 16) / 255, 4) for i in (0, 2, 4)] + [a]


# (start bar, top, bottom, accent, lane glow, beams, dust, bloom)
LOOK = [
    (0, "#070b24", "#1a1f4e", "#9fb4ff", 0.9, 0.2, 1.4, 0.9),     # intro: navy night, sparkles
    (10, "#1a1f5c", "#f3a6b8", "#ff9ec7", 1.0, 0.3, 1.0, 0.7),   # chorus 1: dawn
    (26, "#5aa8ff", "#e8f6ff", "#7cc8ff", 1.1, 0.5, 0.5, 0.35),    # verse 1: day, the sea
    (42, "#4a5ac8", "#ffc27a", "#ffb08a", 1.0, 0.4, 0.6, 0.55),    # verse 2: sunset
    (50, "#2a3048", "#6a6f88", "#a4aed0", 0.8, 0.1, 0.3, 0.7),    # overcast
    (57, "#1b1450", "#ff8fc8", "#ff7fc0", 1.3, 0.9, 1.2, 0.85),    # chorus 2: star guardian dusk
    (73, "#0a0a2e", "#c04fa8", "#c18cff", 1.4, 1.1, 1.6, 1.0),    # hook: starfall
    (81, "#0b0f26", "#2e3a5e", "#8fa0ff", 0.9, 0.2, 0.8, 0.9),    # bridge: night room, vines
    (90, "#101a48", "#6aa0d8", "#6fd0ff", 1.1, 0.5, 1.0, 0.85),   # bridge 2: moonlit sea
    (98, "#6fb6ff", "#fff3e0", "#9fd8ff", 1.0, 0.4, 0.5, 0.35),   # verse 3: daylight
    (114, "#3a2a8a", "#ffd38a", "#ff8fb8", 1.4, 1.0, 1.6, 0.75),   # chorus 3: everything
    (130, "#070b24", "#1a1f4e", "#9fb4ff", 0.9, 0.2, 1.4, 0.9),   # outro
]
FADE = 1.2  # seconds of crossfade between looks


def keyed(idx, conv=lambda v: v):
    keys = []
    for i, row in enumerate(LOOK):
        t = 0.0 if row[0] == 0 else T(row[0])
        v = conv(row[idx])
        if i > 0:
            keys.append({"t": round(t - FADE, 4), "v": conv(LOOK[i - 1][idx]), "ease": "in_out_quad"})
        keys.append({"t": t, "v": v, "ease": "linear"})
    return {"base": keys[0]["v"], "keys": keys, "mods": []}


def const(v, mods=()):
    return {"base": v, "keys": [], "mods": [{"id": m, "amount": a} for m, a in mods]}


DRUMS = [(26, 42), (57, 73), (73, 81), (90, 98), (114, 130)]

camera = {
    # A slow push in over the intro, then breathing with the music.
    "zoom": {"base": 1.0, "keys": [
        {"t": 0.0, "v": 1.07, "ease": "in_out_cubic"}, {"t": T(10), "v": 1.0, "ease": "linear"},
        {"t": T(72, 8), "v": 1.0, "ease": "in_cubic"}, {"t": T(73), "v": 1.04, "ease": "out_cubic"}, {"t": T(74), "v": 1.0, "ease": "linear"},
        {"t": T(113, 8), "v": 1.0, "ease": "in_cubic"}, {"t": T(114), "v": 1.05, "ease": "out_cubic"}, {"t": T(115), "v": 1.0, "ease": "linear"},
        {"t": T(130), "v": 1.0, "ease": "in_out_cubic"}, {"t": T(132), "v": 1.06, "ease": "linear"},
    ], "mods": [{"id": "kick", "amount": 0.008}]},
    # A gentle sway (lfo 0..1 → ±1.6°) and a slow drift of the view (noise → ±2°).
    "roll": const(-1.6, [("sway", 3.2)]),
    "yaw": const(-2.0, [("drift", 4.0)]),
}
lane = {
    "color": const([1.0, 1.0, 1.0, 1.0]),
    "glow": keyed(4),
    "opacity": const(1.0),
    "grid": const(0.55, [("kick", 0.35)]),
}
stage = {
    "top": keyed(1, hexc),
    "bottom": keyed(2, hexc),
    "accent": keyed(3, hexc),
    "beams": keyed(5),
    "dust": keyed(6),
    "dim": const(0.0),
}
post = {
    # Bloom stays low in the bright day skies (it washes them out to white), a little more at night.
    "bloom": {**keyed(7), "mods": [{"id": "kick", "amount": 0.06}, {"id": "word", "amount": 0.04}]},
    "chroma": const(0.0),
    "grain": const(0.035),
    "vignette": const(0.28),
    "glitch": const(0.0),
    "desat": {"base": 0.0, "keys": [
        {"t": T(50), "v": 0.0, "ease": "in_out_quad"}, {"t": T(50, 8), "v": 0.25, "ease": "linear"},
        {"t": T(56, 12), "v": 0.25, "ease": "out_quad"}, {"t": T(57), "v": 0.0, "ease": "linear"},
    ], "mods": []},
    "tint": const([1.0, 0.86, 0.84, 0.07]),
    "zoomblur": const(0.0),
}

modulators = [
    {"id": "kick", "source": "kick", "attack": 0.0, "decay": 0.22},
    {"id": "snare", "source": "snare", "attack": 0.0, "decay": 0.18},
    {"id": "word", "source": "word", "attack": 0.02, "decay": 0.35},
    {"id": "sway", "source": {"lfo": 16.0}, "attack": 0.0, "decay": 0.25},
    {"id": "drift", "source": {"noise": 0.07}, "attack": 0.0, "decay": 0.25},
]

triggers = []


def trig(when, then, frm=None, until=None, diffs=None):
    t = {"when": when, "then": then}
    if frm is not None:
        t["from"] = round(frm, 4)
    if until is not None:
        t["until"] = round(until, 4)
    if diffs:
        t["difficulties"] = diffs
    triggers.append(t)


trig({"time": 0.8}, {"fx": {"fx": "title", "dur": 4.4}})
# Drums: the camera leans into the kicks (harder in the hook and the last chorus).
for a, b in DRUMS:
    big = a in (73, 114)
    trig("kick", {"camera_kick": {"shake": 2.4 if big else 1.2, "zoom": 0.018 if big else 0.01}}, T(a), T(b))
    trig("snare", {"pulse": {"target": "lane", "prop": "glow", "delta": 0.5 if big else 0.3, "dur": 0.2}}, T(a), T(b))
# The comets: chorus two (out of the overcast), the hook, chorus three.
for bar in (57, 73, 114):
    trig({"time": T(bar)}, {"fx": {"fx": "shockwave", "dur": 0.5}})
trig({"time": T(114)}, {"fx": {"fx": "confetti", "dur": 0.0}})
# Word moments.
trig({"word": "darling"}, {"pulse": {"target": "post", "prop": "bloom", "delta": 0.25, "dur": 0.8}})
trig({"word": "everything"}, {"pulse": {"target": "lane", "prop": "glow", "delta": 1.0, "dur": 0.9}})
trig({"word": "sea"}, {"pulse": {"target": "lane", "prop": "glow", "delta": 0.6, "dur": 1.2}})
# The last "Everything goes on": everything at once.
trig({"time": T(128, 12)}, {"fx": {"fx": "confetti", "dur": 0.0}})

doc = {
    "version": 1,
    "layers": [],
    "camera": camera,
    "lane": lane,
    "stage": stage,
    "post": post,
    "modulators": modulators,
    "triggers": triggers,
    # The lyrics are the script's (a design per line); the game's own stay off.
    "lyrics": {"mode": "off", "y": -330.0, "size": 58.0, "color": [1.0, 0.97, 0.95, 0.94], "highlight": [1.0, 0.55, 0.76, 1.0], "pop": 0.65},
}
with open(f"{OUT}/level.json", "w") as f:
    json.dump(doc, f, indent=1)
print(f"level.json: {len(triggers)} triggers, {len(modulators)} modulators")
