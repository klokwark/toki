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
HALF = {"easy": 0.30, "normal": 0.25, "hard": 0.215, "expert": 0.185}
DIFFS = ["easy", "normal", "hard", "expert"]
# Share of full paddle speed a chart may ask for (keyboard players, no dash needed).
MOVE = {"easy": 0.42, "normal": 0.6, "hard": 0.82, "expert": 1.0}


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
# (filled in below, section by section)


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
    approach = {"easy": 1.55, "normal": 1.32, "hard": 1.12, "expert": 0.96}[d]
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
