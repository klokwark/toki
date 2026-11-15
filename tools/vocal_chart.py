#!/usr/bin/env python3
"""Chart a song from its sung words: every word lands a ball (snapped to the beat grid),
instrumental gaps fill with kick notes, held words become slides, hook lines sweep the
court and end on a smash, choruses open with a comet.

usage: vocal_chart.py <grid.json> <song_dir> [difficulty=normal]
needs <song_dir>/lyrics.words.json (tools/align_lyrics.py). Writes <difficulty>.json.
"""
import json
import math
import sys

G = json.load(open(sys.argv[1]))
SONG = sys.argv[2]
DIFF = sys.argv[3] if len(sys.argv) > 3 else "normal"
BPM, OFF = G["bpm"], G["offset"]
BEAT = 60.0 / BPM
S16 = BEAT / 4
GRID = G["grid"]
LIM = 0.86
HALF = {"easy": 0.30, "normal": 0.25, "hard": 0.215, "expert": 0.185}[DIFF]
MOVE = {"easy": 0.45, "normal": 0.62, "hard": 0.85, "expert": 1.0}[DIFF]
MIN_GAP = {"easy": 0.42, "normal": 0.22, "hard": 0.16, "expert": 0.12}[DIFF]
words = json.load(open(SONG + "/lyrics.words.json"))


def g(t, col):
    k = int(round((t - OFF) / S16))
    if 0 <= k < len(GRID):
        return GRID[k][col]
    return 0.0


def snap(t):
    k = round((t - OFF) / S16)
    ts = OFF + k * S16
    return ts if abs(ts - t) <= 0.07 else t


def clamp(v):
    return max(-LIM, min(LIM, v))


# Lines (for hooks) — word "l" = line index.
lines = {}
for w in words:
    lines.setdefault(w["l"], []).append(w)
hook_lines = {l for l, ws in lines.items() if "boy" in " ".join(x["w"].lower() for x in ws)}

# Choruses: bars whose loudness is in the song's top range (same rule as the light show).
BAR = BEAT * 4
nbars = len(GRID) // 16
bar_lvl = [sum(GRID[b * 16 + k][4] for k in range(16)) / 16 for b in range(nbars)]
srt = sorted(bar_lvl)
hi = max(0.66, srt[int((len(srt) - 1) * 0.75)] - 0.1)


def in_chorus(t):
    b = int((t - OFF) // BAR)
    return 0 <= b < nbars and bar_lvl[b] >= hi


# Hand-marked smash words (tools/slab_timing.py) win over the chorus guess.
marked = any("smash" in w for w in words)

notes = []
for l, ws in sorted(lines.items()):
    hook = l in hook_lines
    for k, w in enumerate(ws):
        t = snap(w["t"])
        smash = w.get("smash") if marked else ("boy" in w["w"].lower() and in_chorus(t))
        if notes and t - notes[-1]["t"] < MIN_GAP:
            if not smash or notes[-1]["kind"] == "smash":
                continue
            notes.pop()  # a smash never gets thinned out
        n = {"t": round(t, 4), "x": 0.0, "kind": "tap", "_l": l, "_k": k, "_n": len(ws), "_hook": hook, "_dur": w["e"] - w["t"]}
        if smash:
            n["kind"] = "smash"
        elif w["e"] - w["t"] > 0.75 and DIFF != "easy":
            n["kind"] = "slide"
            n["end_t"] = round(w["t"] + min(w["e"] - w["t"], 1.6) * 0.85, 4)
        notes.append(n)

# Instrumental gaps: notes on strong kicks.
vocal_ts = [n["t"] for n in notes]
end = OFF + len(GRID) * S16
t = OFF
fills = []
step = BEAT if DIFF in ("normal", "hard", "expert") else BEAT * 2
while t < end - 1.0:
    near = any(abs(v - t) < BEAT * 1.4 for v in vocal_ts)
    if not near and g(t, 1) >= 0.55 and g(t, 4) > 0.2:
        fills.append({"t": round(t, 4), "x": 0.0, "kind": "tap", "_l": -1, "_k": 0, "_n": 1, "_hook": False, "_dur": 0.0})
    t += step
notes = sorted(notes + fills, key=lambda n: n["t"])
dedup = []
for n in notes:
    if dedup and n["t"] - dedup[-1].get("end_t", dedup[-1]["t"]) < MIN_GAP:
        if n["kind"] != "smash" or dedup[-1]["kind"] == "smash":
            continue
        dedup.pop()
    dedup.append(n)
notes = dedup

# Positions: melody contour + a zigzag; hook lines sweep left -> right into the smash.
prev = 0.0
for i, n in enumerate(notes):
    p = (sum(g(n["t"] + d * S16, 6) for d in range(2)) / 2.0 - 0.5) * 1.3
    if n["_hook"]:
        f = n["_k"] / max(1, n["_n"] - 1)
        side = -1 if n["_l"] % 2 == 0 else 1
        x = side * (-0.62 + 1.24 * f)
    else:
        zig = 0.28 if i % 2 == 0 else -0.28
        x = 0.6 * p + zig
    if abs(x - prev) < 0.14:
        x += 0.2 if x < 0.4 else -0.2
    n["x"] = round(clamp(x), 3)
    if n["kind"] == "slide":
        n["end_x"] = round(clamp(-n["x"] * 0.8), 3)
    prev = n["x"]

# Comets on chorus downbeats: a strong-kick bar after a quieter stretch.
last_comet = -99.0
for i in range(1, len(notes)):
    b = notes[i]
    bar_pos = ((b["t"] - OFF) / BEAT) % 4
    on_bar = bar_pos < 0.15 or bar_pos > 3.85
    lift = g(b["t"] + BEAT, 4) - g(b["t"] - BEAT * 3, 4)
    if b["kind"] == "tap" and on_bar and lift > 0.25 and g(b["t"] + BEAT, 4) > 0.7 and b["t"] - last_comet > BEAT * 16:
        b["kind"] = "comet"
        last_comet = b["t"]

# Reach (keyboard-playable).
vmax = 2.7 * MOVE
slack = HALF * 0.7
for i in range(1, len(notes)):
    p = notes[i - 1]
    t0 = p.get("end_t", p["t"])
    x0 = p.get("end_x", p["x"])
    reach = vmax * max(0.01, notes[i]["t"] - t0) + slack
    dx = notes[i]["x"] - x0
    if abs(dx) > reach:
        notes[i]["x"] = round(x0 + math.copysign(reach * 0.97, dx), 3)

out = []
for n in notes:
    o = {"t": n["t"], "x": n["x"], "kind": n["kind"]}
    if "end_t" in n:
        o["end_t"] = n["end_t"]
        o["end_x"] = n.get("end_x", 0.0)
    out.append(o)
level = {"easy": 3, "normal": 6, "hard": 9, "expert": 11}[DIFF]
json.dump({"difficulty": DIFF, "level": level, "auto": False, "author": "Liliya", "notes": out}, open(f"{SONG}/{DIFF}.json", "w"), indent=1)
kinds = {}
for n in out:
    kinds[n["kind"]] = kinds.get(n["kind"], 0) + 1
print(f"{DIFF}: {len(out)} notes ({len(out) / (out[-1]['t'] - out[0]['t']):.2f}/s) {kinds}")
