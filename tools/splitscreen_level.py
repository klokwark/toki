#!/usr/bin/env python3
"""Hand-choreographed charts for South Arcade - SplitScreen (126.25 BPM), all nine ball kinds.

Usage:
    toki --dump south-arcade-splitscreen --json > grid.json
    python3 tools/splitscreen_level.py grid.json songs/south-arcade-splitscreen

The grid gives, per 16th: [t, kick, all, hats, intensity, melody onset, pitch, melody level];
lyrics.words.json (whisper word times) gives the vocal rhythm.

Idea: two players, one screen. Phrases are answered by their mirror image across the seam
(P1 on the left, P2 on the right), verse 2 ("now I'm on the other side") is verse 1 mirrored,
prisms split on "split screen", spikes guard "untouchable" and "stuck in between", an eclipse
turns the lights off for "I know it's late", comets hit every drop.

Every note carries the lowest difficulty it appears on (0 easy .. 3 expert), so each chart
is designed rather than thinned by a heuristic. Writes easy/normal/hard/expert.json and
show.json, and checks every chart (reach at paddle speed, gaps, spikes off the path).
"""
import json
import os
import math
import sys

G = json.load(open(sys.argv[1]))
OUT = sys.argv[2]
BPM = G["bpm"]
OFF = G["offset"]
BEAT = 60.0 / BPM
S16 = BEAT / 4
BAR = BEAT * 4
GRID = G["grid"]
NBARS = len(GRID) // 16
LIM = 0.86
WORDS = json.load(open(f"{OUT}/lyrics.words.json"))

PADDLE_SPEED = 2.7
DASH_SPEED = 4.6
HALF = {"easy": 0.30, "normal": 0.25, "hard": 0.215, "expert": 0.185, "ultra": 0.17}
DIFFS = ["easy", "normal", "hard", "expert", "ultra"]
# Share of full paddle speed a chart may ask for (keyboard players; ULTRA needs the dash).
MOVE = {"easy": 0.42, "normal": 0.6, "hard": 0.82, "expert": 1.0, "ultra": 1.3}


def T(bar, slot=0.0):
    return OFF + (bar * 16 + slot) * S16


def bar_of(t):
    return (t - OFF) / BAR


def slot_of(t):
    return round((t - OFF) / S16)


def snap(t, step=1):
    """Nearest grid time (step in 16ths)."""
    k = round((t - OFF) / (S16 * step)) * step
    return OFF + k * S16


def g(t, col):
    k = slot_of(t)
    if k < 0 or k >= len(GRID):
        return 0.0
    return GRID[k][col]


def clamp(v, lo=-LIM, hi=LIM):
    return max(lo, min(hi, v))


NOTES = []


def add(t, x, kind="tap", lvl=0, end=None, tag=""):
    """Place a note at song time t. lvl = easiest difficulty it appears on."""
    n = {"t": round(t, 4), "x": round(clamp(x), 3), "kind": kind, "lvl": lvl, "tag": tag}
    if end is not None:
        n["end_t"] = round(end[0], 4)
        n["end_x"] = round(clamp(end[1]), 3)
    NOTES.append(n)
    return n


def words_between(t0, t1):
    return [w for w in WORDS if t0 <= w["t"] < t1]


def clean(w):
    return "".join(c for c in w.lower() if c.isalnum())


def find_word(text, after=0.0, nth=0):
    """Time of the nth occurrence of a word (cleaned) after `after`."""
    hits = [w for w in WORDS if clean(w["w"]) == text and w["t"] >= after]
    return hits[nth] if len(hits) > nth else None


def lines():
    out = {}
    for w in WORDS:
        out.setdefault(w["l"], []).append(w)
    return [out[k] for k in sorted(out)]


LINES = lines()


# =================================================================== choreography

def wt(w):
    """Word start snapped to the 16th grid."""
    return snap(w["t"])


def dur16(w):
    return (w["e"] - w["t"]) / S16


def shape_x(kind, k, a, b):
    """Position along a phrase (k 0..1)."""
    if kind == "sweep":
        return a + (b - a) * k
    if kind == "zig":
        return a if int(round(k * 100)) % 2 == 0 else b
    if kind == "arc":
        return a + (b - a) * k + 0.35 * math.sin(math.pi * k) * (1 if b >= a else -1)
    if kind == "wave":
        return a + (b - a) * 0.5 + (b - a) * 0.5 * math.sin(k * math.pi * 2.5)
    return a


SPECIAL = {
    # cleaned word -> kind (placed on the word)
    "head": "smash", "yet": "smash", "leave": "smash", "night": "smash",
    "score": "smash", "bored": "smash", "hit": "smash", "up": "smash", "stop": "smash",
    "page": "curve", "fell": "curve", "dropping": "curve", "unstable": "curve", "side": "curve",
    "online": "slide", "residue": "slide", "display": "slide", "invite": "slide", "more": "slide",
    "lose": "slide", "stay": "slide", "day": "slide", "awake": "slide", "need": "slide", "able": "slide",
}


def vocal_line(li, kind, a, b, lvl=1, special=True, step=1):
    """Notes on the words of lyric line li along a shape from x=a to x=b."""
    ws = LINES[li]
    n = len(ws)
    placed = []
    for i, w in enumerate(ws):
        if step > 1 and i % step:
            continue
        t = wt(w)
        k = i / max(1, n - 1)
        x = shape_x(kind, k if kind != "zig" else i, a, b)
        if kind == "zig":
            x = a if i % 2 == 0 else b
        c = clean(w["w"])
        nk = SPECIAL.get(c, "tap") if special else "tap"
        nl = lvl
        sl = slot_of(t) % 16
        if sl % 4 == 0:
            nl = min(nl, 0)
        elif sl % 2 == 1:
            nl = max(nl, 2)
        end = None
        if nk == "slide":
            d = dur16(w)
            nxt = ws[i + 1]["t"] if i + 1 < n else w["e"] + S16 * 2
            et = min(w["e"], nxt - S16 * 2)
            if et - t < S16 * 3:
                nk = "tap"
            else:
                end = (snap(et), x + (0.45 if x < 0 else -0.45))
        placed.append(add(t, x, nk, nl, end, tag=f"L{li}"))
    return placed


def kick_fill(b0, b1, lvl_beat=(0, 1, 0, 1), thresh=1.2):
    """Taps on kicks where no vocal note is near (x filled in later by flow())."""
    for b in range(int(b0), int(math.ceil(b1))):
        for beat in range(4):
            t = T(b, beat * 4)
            if t < T(b0) - 1e-6 or t >= T(b1) - 1e-6:
                continue
            if g(t, 1) < thresh:
                continue
            if any(abs(n["t"] - t) < S16 * 1.6 for n in NOTES):
                continue
            if any(n.get("end_t", n["t"]) > t > n["t"] for n in NOTES):
                continue
            add(t, 0.0, "tap", lvl_beat[beat], tag="kick")


def chain_roll(t0, t1, x0, x1, lvl=2, every=1):
    k = 0
    t = t0
    while t < t1 - 1e-6:
        if not any(abs(n["t"] - t) < S16 * 0.6 for n in NOTES):
            add(t, x0 + (x1 - x0) * ((t - t0) / max(0.01, t1 - t0)), "chain", lvl, tag="roll")
        t += S16 * every
        k += 1


def flow():
    """Give drum notes positions that keep the paddle moving: away from the last note."""
    NOTES.sort(key=lambda n: n["t"])
    prev = None
    side = 1
    for n in NOTES:
        if n["tag"] == "kick" and prev is not None:
            px = prev.get("end_x", prev["x"])
            side = -1 if px > 0.15 else (1 if px < -0.15 else -side)
            n["x"] = round(clamp(px + side * 0.42), 3)
        if n["kind"] != "spike":
            prev = n


def spikes_around(t, x_safe, lvl=1, width=0.62):
    for s in (-1, 1):
        xs = x_safe + s * width
        if abs(xs) <= LIM:
            add(t, xs, "spike", lvl, tag="spike")


# ---- INTRO (bars 0-3.3): "oh-ah-oh" — two players warming up, mirror pairs.
for b, (xa, xb) in enumerate([(-0.5, 0.5), (-0.3, 0.3), (-0.6, 0.6)]):
    add(T(b, 0), xa, "tap", 0)
    add(T(b, 8), xb, "tap", 0)
    add(T(b, 4), xa * 0.4, "tap", 2)
    add(T(b, 12), xb * 0.4, "tap", 2)
add(T(3, 0), -0.45, "slide", 0, end=(T(3, 6), 0.45))

# ---- VERSE 1 (3.3-11.7): P1 sings on the left, P2 answers mirrored on the right.
vocal_line(1, "arc", -0.75, 0.1)
vocal_line(2, "arc", 0.75, -0.1)
vocal_line(3, "zig", -0.45, 0.45)          # "kee-keeps me up all night": restless
vocal_line(4, "sweep", 0.7, -0.6)          # "lighting up... display" slides
kick_fill(4, 11.7, lvl_beat=(0, 2, 1, 2))

# ---- PRE-CHORUS (11.7-19.9): tension, phrases widen; "online" slides across the seam.
vocal_line(5, "wave", -0.6, 0.2)
spikes_around(T(12, 8), -0.2, lvl=2)       # "losing all my grip"
vocal_line(6, "sweep", 0.6, -0.5)
vocal_line(7, "zig", -0.55, 0.55)
v8 = vocal_line(8, "sweep", -0.2, 0.6)     # "one more time": three smashes
for n in v8[-3:]:
    n["kind"] = "smash"
    n["lvl"] = min(n["lvl"], 1)
v9 = vocal_line(9, "sweep", 0.4, -0.3)     # "just send the invite"
kick_fill(12, 19.9, lvl_beat=(0, 1, 1, 1))

# ---- REFRAIN 1 (19.9-27): lights out — an eclipse, quiet chat, untouchable spikes.
add(T(20, 0), 0.0, "eclipse", 0)
vocal_line(10, "sweep", -0.5, 0.3, lvl=1)
vocal_line(11, "sweep", 0.5, -0.4, lvl=1)
vocal_line(12, "zig", -0.3, 0.3, lvl=1)
vocal_line(13, "sweep", 0.45, -0.1, lvl=1)
v14 = vocal_line(14, "sweep", -0.4, 0.0, lvl=1)
add(T(26, 0), 0.0, "slide", 0, end=(T(26, 14), 0.0))   # "untouchable": stay in the middle...
for s16 in (2, 6, 10):
    spikes_around(T(26, s16), 0.0, lvl=1, width=0.7)   # ...while it is sharp on both sides
# Build: "it sounded better in my head" rises into the drop.
vocal_line(15, "sweep", -0.6, 0.5, lvl=1)
chain_roll(T(27, 12), T(28, 0), 0.5, 0.0, lvl=2)

# ---- CHORUS (28-35.7, 52-59.7): comet on the drop, wide sweeps, smash on the line ends,
# the invites split like prisms, "next to me" closes in on the middle.
def chorus(base, li0, mirror):
    m = -1 if mirror else 1
    add(T(base, 0), 0.0, "comet", 0)
    vocal_line(li0 + 1, "sweep", m * -0.7, m * 0.7)
    v = vocal_line(li0 + 2, "arc", m * 0.7, m * -0.7)
    for n in v:
        if clean_tag(n) in ("every", "time"):
            pass
    inv = LINES[li0 + 3]
    for i, w in enumerate(inv[1:]):        # "send the invite" -> prism group
        add(wt(w), m * (-0.5 + 0.5 * i), "prism", 1, tag="prism")
    vocal_line(li0 + 4, "sweep", m * 0.6, m * 0.0)
    vocal_line(li0 + 5, "sweep", m * -0.75, m * 0.0)   # "right here next to me"
    vocal_line(li0 + 6, "zig", m * -0.55, m * 0.55)
    inv = LINES[li0 + 7]
    for i, w in enumerate(inv[1:]):
        add(wt(w), m * (0.5 - 0.5 * i), "prism", 1, tag="prism")
    kick_fill(base, base + 7.7, lvl_beat=(0, 1, 0, 1), thresh=0.6)


def clean_tag(n):
    return n["tag"]


chorus(28, 14, False)
chorus(52, 31, True)
vocal_line(32, "sweep", 0.6, -0.5, lvl=1)  # chorus 2 opens a bar early ("it sounded better")

# ---- VERSE 2 (35.7-43.6, full beat): "on the other side" — verse 1 mirrored, plus drums.
vocal_line(23, "arc", 0.75, -0.1)
v24 = vocal_line(24, "zig", 0.5, -0.5)     # "too quick to hit, don't miss a trick"
for n in v24:
    pass
spikes_around(T(38, 6), 0.0, lvl=2, width=0.7)       # "trick"
vocal_line(25, "zig", -0.75, 0.75)         # "working on my aim": edge to edge
vocal_line(26, "sweep", 0.8, -0.8)         # "wide awake"
kick_fill(36, 43.6, lvl_beat=(0, 1, 0, 1), thresh=1.0)
for b in range(36, 43):                    # snare backbeat smashes (expert)
    for s16 in (4, 12):
        t = T(b, s16)
        if not any(abs(n["t"] - t) < S16 * 1.6 for n in NOTES):
            add(t, 0.0, "tap", 2, tag="kick")

# ---- REFRAIN 2 (43.6-51): eclipse again, chat, untouchable.
add(T(44, 0), 0.0, "eclipse", 0)
vocal_line(27, "sweep", 0.5, -0.3, lvl=1)
vocal_line(28, "sweep", -0.5, 0.4, lvl=1)
vocal_line(29, "zig", 0.3, -0.3, lvl=1)
vocal_line(30, "sweep", -0.45, 0.1, lvl=1)
vocal_line(31, "sweep", 0.4, 0.0, lvl=1)
add(T(50, 0), 0.0, "slide", 0, end=(T(50, 14), 0.0))
for s16 in (2, 6, 10):
    spikes_around(T(50, s16), 0.0, lvl=1, width=0.6)
chain_roll(T(51, 12), T(52, 0), -0.5, 0.0, lvl=2)

# ---- REFRAIN 3 (59.7-67, loud): the chat over the full beat.
vocal_line(40, "sweep", -0.6, 0.5)
vocal_line(41, "arc", 0.6, -0.5)
vocal_line(42, "zig", -0.5, 0.5)
vocal_line(43, "sweep", 0.5, -0.2)
vocal_line(44, "sweep", -0.4, 0.0)
add(T(66, 0), 0.0, "slide", 0, end=(T(66, 14), 0.0))
for s16 in (2, 6, 10):
    spikes_around(T(66, s16), 0.0, lvl=1, width=0.6)
kick_fill(60, 66, lvl_beat=(0, 1, 0, 1), thresh=0.9)

# ---- BRIDGE (67-74.9): "but, but, but, yeah" — slow glides across the seam.
for b0, (xa, xb) in zip((69, 71, 73), ((-0.6, 0.6), (0.6, -0.6), (-0.5, 0.5))):
    add(T(b0, 0), xa, "slide", 0, end=(T(b0 + 1, 8), xb))
add(T(74, 12), 0.0, "tap", 0)

# ---- RISE (74.9-84): temperature drops, "turn it up", unstable curves, stuck in between.
# Bar 83 is the pre-drop bar (the bass swells in, the drums drop out); the drop hits on 84.
vocal_line(46, "wave", 0.5, -0.5)
vocal_line(47, "zig", -0.45, 0.45)
v48 = vocal_line(48, "sweep", -0.1, 0.1)   # "stuck in between": pinned to the middle
for n in v48:
    n["x"] = round(0.08 * (1 if n["t"] % 0.5 > 0.25 else -1), 3)
for n in v48[1:6:2]:
    spikes_around(n["t"], 0.0, lvl=1, width=0.55)
v49 = LINES[49]                            # "but I'm playing split screen tonight"
add(wt(v49[0]), -0.4, "tap", 1)
add(wt(v49[2]), 0.0, "tap", 1)
add(wt(v49[3]), -0.5, "prism", 1, tag="prism")
add(wt(v49[4]), 0.5, "prism", 1, tag="prism")
add(wt(v49[5]), 0.0, "slide", 0, end=(T(83, 0) - S16 * 2, 0.0))
kick_fill(75, 82, lvl_beat=(0, 2, 1, 2), thresh=1.2)
# The swell bar: one tap on its downbeat, then nothing but the comet coming in.
add(T(83, 0), 0.0, "tap", 1, tag="kick")

# ---- THIRD DROP (84-91.5): everything at once. Comet, prism splits on every
# "playing split screen tonight", snare smashes, hat chains.
add(T(84, 0), 0.0, "comet", 0)
for li in (50, 51):
    ws = LINES[li]
    for i, w in enumerate(ws[:3]):
        add(wt(w), (-0.55, 0.0, 0.55)[i], "prism", 1, tag="prism")
for b in range(84, 91):
    for beat in range(4):
        t = T(b, beat * 4)
        if any(abs(n["t"] - t) < S16 * 1.6 for n in NOTES):
            continue
        add(t, 0.0, "smash" if beat in (1, 3) and b % 2 == 1 else "tap", 0 if beat in (0, 2) else 1, tag="kick")
    for s16 in (2, 6, 10, 14):
        t = T(b, s16)
        if g(t, 2) > 0.7 and not any(abs(n["t"] - t) < S16 * 1.6 for n in NOTES):
            add(t, 0.0, "tap", 2, tag="kick")
for b in (86, 90):
    chain_roll(T(b, 9), T(b + 1, 0), -0.6, 0.6, lvl=3)

# ---- OUTRO (91.5-99): the bridge lines again in half time; the last split, then one.
vocal_line(52, "wave", -0.5, 0.5, lvl=1)
vocal_line(53, "zig", 0.45, -0.45, lvl=1)
v54 = vocal_line(54, "sweep", 0.1, -0.1, lvl=1)
for n in v54:
    n["x"] = round(0.08 * (1 if n["t"] % 0.5 > 0.25 else -1), 3)
for n in v54[1:6:2]:
    spikes_around(n["t"], 0.0, lvl=1, width=0.55)
v55 = LINES[55]
add(wt(v55[0]), 0.4, "tap", 1)
add(wt(v55[3]), -0.55, "prism", 1, tag="prism")
add(wt(v55[4]), 0.0, "prism", 1, tag="prism")
add(wt(v55[4]) + S16 * 2, 0.55, "prism", 1, tag="prism")
add(wt(v55[5]), 0.0, "smash", 0)
kick_fill(92, 98, lvl_beat=(0, 2, 1, 2), thresh=1.0)

flow()

# ---- Expert: 16th chain streams on the hats in the loud parts, threading between notes.
NOTES.sort(key=lambda n: n["t"])
for b0, b1 in ((28, 35.7), (35.7, 43.6), (52, 59.7), (84, 91)):
    for b in range(int(b0), int(math.ceil(b1))):
        for s16 in range(1, 16, 2):
            t = T(b, s16)
            if t < T(b0) or t >= T(b1) or g(t, 3) < 0.55:
                continue
            if any(abs(n["t"] - t) < S16 * 0.9 for n in NOTES) or any(n.get("end_t", n["t"]) > t > n["t"] for n in NOTES):
                continue
            before = [n for n in NOTES if n["t"] < t and n["kind"] != "spike"]
            after = [n for n in NOTES if n["t"] > t and n["kind"] != "spike"]
            if not before or not after:
                continue
            a, c = before[-1], after[0]
            k = (t - a.get("end_t", a["t"])) / max(0.01, c["t"] - a.get("end_t", a["t"]))
            x = a.get("end_x", a["x"]) + (c["x"] - a.get("end_x", a["x"])) * max(0.0, min(1.0, k))
            NOTES.append({"t": round(t, 4), "x": round(clamp(x), 3), "kind": "chain", "lvl": 3, "tag": "hat"})
    NOTES.sort(key=lambda n: n["t"])


# ---- ULTRA: hat streams through the whole song, snares smashed, spikes off the path.
NOTES.sort(key=lambda n: n["t"])
LOUD = ((28, 35.7), (35.7, 43.6), (52, 59.7), (59.7, 67), (84, 91.5))
for b0, b1 in ((4, 11.7), (11.7, 19.9), (60, 67), (75, 84), (91.5, 98.5)):
    for b in range(int(b0), int(math.ceil(b1))):
        for s16 in range(1, 16, 2):
            t = T(b, s16)
            if t < T(b0) or t >= T(b1) or g(t, 3) < 0.45:
                continue
            if any(abs(n["t"] - t) < S16 * 0.9 for n in NOTES) or any(n.get("end_t", n["t"]) > t > n["t"] for n in NOTES):
                continue
            before = [n for n in NOTES if n["t"] < t and n["kind"] != "spike"]
            after = [n for n in NOTES if n["t"] > t and n["kind"] != "spike"]
            if not before or not after:
                continue
            a, c = before[-1], after[0]
            k = (t - a.get("end_t", a["t"])) / max(0.01, c["t"] - a.get("end_t", a["t"]))
            x = a.get("end_x", a["x"]) + (c["x"] - a.get("end_x", a["x"])) * max(0.0, min(1.0, k))
            NOTES.append({"t": round(t, 4), "x": round(clamp(x), 3), "kind": "chain", "lvl": 4, "tag": "hat"})
    NOTES.sort(key=lambda n: n["t"])
for b0, b1 in LOUD:
    for b in range(int(b0), int(math.ceil(b1))):
        for s16 in (4, 12):
            t = T(b, s16)
            for n in NOTES:
                if abs(n["t"] - t) < S16 * 0.5 and n["kind"] == "tap":
                    n["ultra_kind"] = "smash"
        t = T(b, 10)
        if T(b0) <= t < T(b1) and not any(abs(n["t"] - t) < S16 * 1.5 for n in NOTES):
            before = [n for n in NOTES if n["t"] < t and n["kind"] != "spike"]
            after = [n for n in NOTES if n["t"] > t and n["kind"] != "spike"]
            if before and after:
                a, c = before[-1], after[0]
                k = (t - a["t"]) / max(0.01, c["t"] - a["t"])
                path = a["x"] + (c["x"] - a["x"]) * k
                NOTES.append({"t": round(t, 4), "x": -0.72 if path > 0 else 0.72, "kind": "spike", "lvl": 4, "tag": "spike"})
NOTES.sort(key=lambda n: n["t"])


def assign_levels():
    """Keep each difficulty's spacing: a note too close to the previous one on its own
    difficulty moves up a level (easy ~ every beat, normal ~ 8ths, hard 8ths+, expert 16ths)."""
    NOTES.sort(key=lambda n: n["t"])
    gaps = [BEAT * 0.95, BEAT * 0.48, S16 * 1.9, S16 * 0.95, S16 * 0.95]
    for d in range(5):
        last = None
        for n in NOTES:
            if n["lvl"] > d:
                continue
            if last is not None and n["t"] - last.get("end_t", last["t"]) < gaps[d] - 1e-3 and n["kind"] not in ("spike",):
                if n["kind"] in ("comet", "eclipse"):
                    last["lvl"] = max(last["lvl"], d + 1)
                    last = n
                    continue
                n["lvl"] = d + 1
                continue
            if n["kind"] != "spike":
                last = n


assign_levels()


# ---- Quick flips: the lane turns over once (QUICK s) on every difficulty. Below ULTRA no
# ball may land meanwhile, so notes in a flip's window become ULTRA-only; a flip over a
# comet or an eclipse is dropped instead. The kept times go to show.json ("flips").
QUICK = 0.55


def quick_flip_times():
    out = [T(27.5), T(51.5), T(83.4)]
    for i, w in enumerate(WORDS):
        if clean(w["w"]) == "up" and i > 0 and clean(WORDS[i - 1]["w"]) == "it":
            out.append(w["t"] - 0.1)
    by_line = {}
    for w in WORDS:
        by_line.setdefault(w["l"], []).append(w)
    for ws in by_line.values():
        if ws[0].get("b") and "split screen" in " ".join(clean(x["w"]) for x in ws):
            out.append(ws[0]["t"])
    return sorted(out)


FLIPS = []
for q in quick_flip_times():
    a, b = q - 0.12, q + QUICK + 0.12
    busy = [n for n in NOTES if n["lvl"] < 4 and n["t"] <= b and n.get("end_t", n["t"]) >= a]
    if any(n["kind"] in ("comet", "eclipse") for n in busy):
        continue
    for n in busy:
        n["lvl"] = 4
    FLIPS.append(round(q, 4))
print(f"quick flips: {len(FLIPS)} kept, notes made ULTRA-only: {sum(1 for q in FLIPS for n in NOTES if n['lvl'] == 4 and q - 0.12 <= n['t'] <= q + QUICK + 0.12)}")


# =================================================================== per difficulty

KIND_FLOOR = {
    # kind: lowest difficulty that keeps it (else it becomes a tap / is dropped)
    "chain": 1,
    "spike": 1,
    "prism": 1,
    "curve": 1,
}


def for_diff(d):
    di = DIFFS.index(d)
    out = []
    for n in NOTES:
        if n["lvl"] > di:
            continue
        n = dict(n)
        if d == "ultra" and n.get("ultra_kind"):
            n["kind"] = n["ultra_kind"]
        floor = KIND_FLOOR.get(n["kind"], 0)
        if di < floor:
            if n["kind"] in ("spike", "chain"):
                continue
            n["kind"] = "tap"
        out.append(n)
    out.sort(key=lambda n: n["t"])
    # Same moment twice: keep the special one.
    tidy = []
    for n in out:
        if tidy and abs(n["t"] - tidy[-1]["t"]) < S16 * 0.6:
            if tidy[-1]["kind"] == "tap" and n["kind"] != "tap":
                tidy[-1] = n
            continue
        tidy.append(n)
    return tidy


def catchable(n):
    return n["kind"] != "spike"


def enforce_reach(notes, d):
    """Move notes the paddle can't reach in time toward the previous catch (keyboard speed)."""
    vmax = PADDLE_SPEED * MOVE[d]
    slack = HALF[d] * 0.8
    fixed = 0
    prev = None
    for n in notes:
        if not catchable(n):
            continue
        if prev is not None:
            t0 = prev.get("end_t", prev["t"])
            x0 = prev.get("end_x", prev["x"])
            dt = max(0.01, n["t"] - t0)
            reach = vmax * dt + slack
            dx = n["x"] - x0
            if abs(dx) > reach:
                n["x"] = round(x0 + math.copysign(reach * 0.97, dx), 3)
                if "end_x" in n:
                    n["end_x"] = round(clamp(n["end_x"] + (n["x"] - (x0 + dx))), 3)
                fixed += 1
        prev = n
    return fixed


def check(notes, d):
    """Problems a player would hit: too-close notes, spikes on the path, slides with traffic."""
    probs = []
    cat = [n for n in notes if catchable(n)]
    for a, b in zip(cat, cat[1:]):
        gap = b["t"] - a.get("end_t", a["t"])
        if gap < S16 * 0.9 - 1e-3:
            probs.append(f"{b['t']:.2f} gap {gap:.3f}")
    for s in [n for n in notes if n["kind"] == "spike"]:
        before = [n for n in cat if n["t"] <= s["t"]]
        after = [n for n in cat if n["t"] > s["t"]]
        if not before or not after:
            continue
        a, c = before[-1], after[0]
        k = (s["t"] - a["t"]) / max(0.01, c["t"] - a["t"])
        path = a["x"] + (c["x"] - a["x"]) * k
        if abs(path - s["x"]) < HALF[d] + 0.1:
            probs.append(f"{s['t']:.2f} spike on path (path {path:.2f}, spike {s['x']:.2f})")
    return probs


def rate(notes, d):
    dens = []
    t = notes[0]["t"]
    while t < notes[-1]["t"]:
        dens.append(sum(1 for n in notes if t <= n["t"] < t + 4) / 4)
        t += 1
    dens.sort()
    d85 = dens[int((len(dens) - 1) * 0.85)]
    sp = sorted(max(0, abs(b["x"] - a["x"]) - HALF[d] * 0.6) / max(0.05, b["t"] - a["t"]) for a, b in zip(notes, notes[1:]))
    s85 = sp[int((len(sp) - 1) * 0.85)]
    smash = sum(1 for n in notes if n["kind"] in ("smash", "comet", "prism")) / len(notes)
    approach = {"easy": 1.55, "normal": 1.32, "hard": 1.12, "expert": 0.96, "ultra": 0.86}[d]
    r = d85 * 1.55 + s85 * 0.9 + smash * 6 + (0.30 - HALF[d]) * 12 + (1.6 - approach) * 2
    return max(1, min(15, round(r)))


def write(d, notes):
    level = rate(notes, d)
    path = f"{OUT}/{d}.json"
    with open(path, "w") as f:
        f.write("{\n")
        f.write(f'  "difficulty": "{d}",\n  "level": {level},\n  "auto": false,\n  "author": "Toki",\n')
        f.write('  "notes": [\n')
        for i, n in enumerate(notes):
            comma = "," if i + 1 < len(notes) else ""
            extra = f', "end_t": {n["end_t"]:.4f}, "end_x": {n["end_x"]:.3f}' if "end_t" in n else ""
            f.write(f'    {{"t": {n["t"]:.4f}, "x": {n["x"]:.3f}, "kind": "{n["kind"]}"{extra}}}{comma}\n')
        f.write("  ]\n}\n")
    kinds = {}
    for n in notes:
        kinds[n["kind"]] = kinds.get(n["kind"], 0) + 1
    span = notes[-1]["t"] - notes[0]["t"]
    print(f"{d:<7} level {level:>2}  {len(notes):>4} notes  {len(notes) / span:.2f} nps  {kinds}")


# =================================================================== write
for d in DIFFS:
    notes = for_diff(d)
    fixed = enforce_reach(notes, d)
    probs = check(notes, d)
    write(d, notes)
    if fixed or probs:
        print(f"        reach fixes {fixed}; problems {len(probs)}: {probs[:6]}")

# show.json: sections for the stage (eclipses end on the next comet / build).
parts = [
    ("intro", 0, 3.3), ("calm", 3.3, 11.7), ("build", 11.7, 19.9), ("break", 19.9, 27), ("build", 27, 28),
    ("drop", 28, 35.7), ("groove", 35.7, 43.6), ("break", 43.6, 51), ("build", 51, 52), ("drop", 52, 59.7),
    ("groove", 59.7, 67), ("break", 67, 74.9), ("build", 74.9, 84), ("drop", 84, 91.5), ("outro", 91.5, NBARS + 1),
]
show = {"parts": [{"t": round(0.0 if a == 0 else T(a), 4), "end": round(T(b), 4), "section": sct} for sct, a, b in parts], "cues": []}
# Drum hits for the theme's pulses. Best: tools/data/splitscreen_hits.json, picked from the
# Demucs drum stem (kick = low-band onsets, snare = mid-band onsets without a kick). Without it:
# the 16th grid of the full mix (kicks are local peaks of the low band, snares strong all-band
# onsets with little low end).
kicks, snares = [], []
HITS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "splitscreen_hits.json")
for i, r in enumerate(GRID):
    v = r[1]
    if v >= 0.8 and (i == 0 or GRID[i - 1][1] <= v) and (i + 1 >= len(GRID) or GRID[i + 1][1] <= v):
        if not kicks or r[0] - kicks[-1][0] > S16 * 1.5:
            kicks.append([round(r[0], 4), round(min(1.0, v / 2.0), 3)])
    if r[2] >= 1.2 and v < 0.6 and i % 2 == 0:
        snares.append([round(r[0], 4), round(min(1.0, r[2] / 2.0), 3)])
if os.path.exists(HITS):
    stem = json.load(open(HITS))
    kicks, snares = stem["kicks"], stem["snares"]
    print(f"hits from the drum stem: {len(kicks)} kicks, {len(snares)} snares")
show["flips"] = FLIPS
show["kicks"] = kicks
show["snares"] = snares
# Parts and cues readable, the hit lists one row per bar-ish line.
def _rows(xs, per=8):
    return ",\n    ".join(", ".join(json.dumps(x) for x in xs[i:i + per]) for i in range(0, len(xs), per))
with open(f"{OUT}/show.json", "w") as f:
    f.write("{\n")
    f.write('  "parts": ' + json.dumps(show["parts"], indent=2).replace("\n", "\n  ") + ",\n")
    f.write('  "cues": ' + json.dumps(show["cues"]) + ",\n")
    f.write('  "flips": ' + json.dumps(show["flips"]) + ",\n")
    f.write('  "kicks": [\n    ' + _rows(show["kicks"]) + "\n  ],\n")
    f.write('  "snares": [\n    ' + _rows(show["snares"]) + "\n  ]\n")
    f.write("}\n")
print(f"show.json: {len(show['parts'])} parts")
