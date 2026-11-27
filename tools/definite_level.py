#!/usr/bin/env python3
"""Hand-choreographed charts for Nasko - Definite (150 BPM, CC BY 3.0), all nine ball kinds.

Usage:
    toki --dump nasko-definite --json > grid.json
    python3 tools/definite_level.py grid.json songs/nasko-definite

The grid gives, per 16th: [t, kick, all, hats, intensity, melody onset, pitch, melody level].
No words in this one: the melody leads. Its pitch decides where a ball lands (high notes to
the right, low ones to the left), and each phrase is answered by its mirror image.

The level follows the theme (src/scenes/definite.rs): the intro arpeggio climbs across the
lane, the builds spiral in toward the middle like the vortex around the blade, the frozen bar
before each drop is one held slide between spikes and a flip, the drops land on a comet and
throw the riff wide (smashes on the snare, prisms on the phrase ends), the breakdown turns the
lights out with slow slides, the last drop adds spikes and chains, the outro ends on a smash.

Every note carries the lowest difficulty it appears on (0 easy .. 4 ultra), so each chart is
designed rather than thinned by a heuristic. Writes easy/normal/hard/expert/ultra.json and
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

PADDLE_SPEED = 2.7
HALF = {"easy": 0.30, "normal": 0.25, "hard": 0.215, "expert": 0.185, "ultra": 0.17}
DIFFS = ["easy", "normal", "hard", "expert", "ultra"]
MOVE = {"easy": 0.42, "normal": 0.6, "hard": 0.82, "expert": 1.0, "ultra": 1.3}


def T(bar, slot=0.0):
    return OFF + (bar * 16 + slot) * S16


def slot_of(t):
    return round((t - OFF) / S16)


def g(b, s, col):
    k = b * 16 + s
    if k < 0 or k >= len(GRID):
        return 0.0
    return GRID[k][col]


def clamp(v, lo=-LIM, hi=LIM):
    return max(lo, min(hi, v))


NOTES = []


def add(t, x, kind="tap", lvl=0, end=None, tag=""):
    n = {"t": round(t, 4), "x": round(clamp(x), 3), "kind": kind, "lvl": lvl, "tag": tag}
    if end is not None:
        n["end_t"] = round(end[0], 4)
        n["end_x"] = round(clamp(end[1]), 3)
    NOTES.append(n)
    return n


def clear(t0, t1, keep=()):
    """Drop notes in [t0, t1) (a special note takes their place)."""
    NOTES[:] = [n for n in NOTES if not (t0 - 1e-4 <= n["t"] < t1 - 1e-4) or n["kind"] in keep]


def busy(t, slack=1.6):
    return any(abs(n["t"] - t) < S16 * slack for n in NOTES) or any(n.get("end_t", n["t"]) > t > n["t"] for n in NOTES)


def lvl_of(s, strength, base=0):
    """Difficulty a melody note on 16th `s` starts at: half bars easy, beats normal, 8ths hard,
    16ths expert (a weak 8th waits for expert too)."""
    if s % 8 == 0:
        return base
    if s % 4 == 0:
        return max(base, 1 if strength >= 1.3 else 2)
    if s % 2 == 0:
        return 2 if strength >= 1.6 else (3 if strength >= 1.1 else 4)
    return 3 if strength >= 1.8 else 4


def riff(b0, b1, lo=4.0, hi=8.5, amp=0.68, mirror_every=2, base=0, tag="mel", curve_slot=None):
    """The melody's onsets as balls: pitch → x, the phrase mirrored every `mirror_every` bars."""
    for b in range(b0, b1):
        m = -1 if ((b - b0) // mirror_every) % 2 else 1
        for s in range(16):
            on = g(b, s, 5)
            if on < 0.6:
                continue
            p = g(b, s, 6) * 9
            x = m * amp * (2 * (p - lo) / (hi - lo) - 1)
            kind = "curve" if curve_slot is not None and s == curve_slot else "tap"
            add(T(b, s), x, kind, lvl_of(s, on, base), tag=tag)


def spikes_around(t, x_safe, lvl=1, width=0.62):
    for sgn in (-1, 1):
        xs = x_safe + sgn * width
        if abs(xs) <= LIM:
            add(t, xs, "spike", lvl, tag="spike")


def prisms(b, slots, x0, x1, lvl=1):
    """A prism group: the white ball splits into colours, caught in order."""
    clear(T(b, slots[0] - 1), T(b, slots[-1] + 2))
    for i, s in enumerate(slots):
        k = i / max(1, len(slots) - 1)
        add(T(b, s), x0 + (x1 - x0) * k, "prism", lvl, tag="prism")


def spiral(b0, b1, a0=0.75, a1=0.08, turns=5.0, lvl_pattern=(0, 3, 3, 3, 1, 3, 2, 3), kind_fine="chain"):
    """The vortex: 16ths circling in toward the middle (beats for normal, halves for easy)."""
    n = int((b1 - b0) * 16)
    for i in range(n):
        k = i / max(1, n - 1)
        x = (a0 + (a1 - a0) * k) * math.sin(2 * math.pi * turns * k)
        lv = lvl_pattern[i % 8]
        add(T(b0, i), x, "tap" if lv <= 2 else kind_fine, lv, tag="vortex")


# =================================================================== choreography

# ---- INTRO (0-6): one hit, then the arpeggio climbs across the lane, left to right.
add(T(0, 0), 0.0, "tap", 0)
for b in range(1, 6):
    for s in range(0, 16, 2):
        if g(b, s, 5) < 0.6 and g(b, s, 2) < 0.7:
            continue
        k = ((b - 1) * 16 + s) / (5 * 16)
        x = -0.7 + 1.4 * k + (0.12 if (s // 2) % 2 else -0.12)
        add(T(b, s), x, "tap", 0 if s % 8 == 0 else (1 if s % 4 == 0 else 3), tag="arp")

# ---- RISE (6-8): the swell; a slide back across, then a smash opens the theme.
add(T(6, 0), 0.55, "tap", 0)
add(T(6, 2), 0.35, "tap", 2)
add(T(6, 4), 0.15, "tap", 1)
add(T(6, 8), 0.0, "slide", 0, end=(T(7, 4), -0.6))
add(T(7, 10), -0.3, "tap", 1)
add(T(7, 12), 0.1, "tap", 2)
add(T(7, 14), 0.4, "curve", 1)

# ---- THEME (8-24): the melody, phrase and mirror; pickups on the last 16th curve.
riff(8, 16, curve_slot=14)
riff(16, 24, amp=0.6, curve_slot=14)
add(T(8, 0), 0.0, "smash", 0)
clear(T(8, 1), T(8, 2))
add(T(16, 0), 0.0, "smash", 0)
# Spikes on the off-beats of the sparse half (normal and up), off the path.
for b in (17, 19, 21, 23):
    spikes_around(T(b, 10), 0.0, lvl=2, width=0.72)

# ---- BUILD (24-28): eighths, a zigzag closing in on the middle.
clear(T(24), T(28))
for b in range(24, 28):
    for s in range(0, 16, 2):
        i = (b - 24) * 8 + s // 2
        amp = 0.72 - 0.5 * i / 32
        x = amp if i % 2 == 0 else -amp
        add(T(b, s), x, "tap", 0 if s % 8 == 0 else (1 if s % 4 == 0 else (2 if b >= 26 else 3)), tag="build")

# ---- ROLL (28-31): the vortex, 16th chains circling in.
clear(T(28), T(31))
spiral(28, 31, a0=0.7, a1=0.06, turns=6)

# ---- HOLD (31): time stops. Hold the middle while spikes close in, then the lane flips.
clear(T(31), T(32))
add(T(31, 0), 0.0, "slide", 0, end=(T(31, 5), 0.0))
for s in (1, 3):
    spikes_around(T(31, s), 0.0, lvl=1, width=0.55)


def drop(b0, b1, second):
    """A drop: the comet on the impact, the riff thrown wide, smashes on the snare, a prism
    group closing every eight bars."""
    clear(T(b0), T(b1))
    riff(b0, b1, lo=4.0, hi=9.0, amp=0.72, mirror_every=2)
    for b in range(b0, b1):
        rel = b - b0
        # The snare (third beat): smash on hard and up; every other bar from normal.
        for n in NOTES:
            if abs(n["t"] - T(b, 8)) < S16 * 0.5 and n["kind"] == "tap":
                n["kind"] = "smash"
                n["lvl"] = 1 if rel % 2 == 0 else 2
        # The downbeat of every fourth bar: a smash everyone gets.
        if rel % 4 == 2:
            for n in NOTES:
                if abs(n["t"] - T(b, 0)) < S16 * 0.5 and n["kind"] == "tap":
                    n["lvl"] = 0
                    n["kind"] = "smash"
    clear(T(b0), T(b0, 2))
    add(T(b0, 0), 0.0, "comet", 0, tag="comet")
    for b in range(b0 + 7, b1, 8):
        m = 1 if (b // 8) % 2 else -1
        prisms(b, (8, 10, 12), -0.55 * m, 0.55 * m, lvl=1)
    # Spikes in the gaps: the second half of drop one, all of drop two.
    for b in range(b0 + (0 if second else 16), b1, 1 if second else 2):
        t = T(b, 10)
        if busy(t, 1.2):
            continue
        before = [n for n in NOTES if n["t"] < t and n["kind"] != "spike"]
        after = [n for n in NOTES if n["t"] > t and n["kind"] != "spike"]
        if before and after:
            a, c = before[-1], after[0]
            k = (t - a["t"]) / max(0.01, c["t"] - a["t"])
            path = a["x"] + (c["x"] - a["x"]) * k
            add(t, -0.74 if path > 0 else 0.74, "spike", 2, tag="spike")


drop(32, 64, False)

# ---- BREAKDOWN (64-71): lights out (an eclipse), slow slides, bullet time.
clear(T(63, 8), T(71, 4))
add(T(64, 0), 0.0, "eclipse", 0)
add(T(64, 8), -0.45, "slide", 0, end=(T(66, 0), 0.35))
add(T(66, 8), 0.35, "slide", 0, end=(T(68, 0), -0.25))
add(T(68, 0), -0.25, "smash", 1)
add(T(68, 8), -0.25, "slide", 0, end=(T(70, 0), 0.45))
add(T(70, 8), 0.45, "slide", 0, end=(T(71, 0), 0.0))

# ---- WAKE (71-79): the low groove comes back; the shards rise. Left-leaning, mirrored.
add(T(71, 4), 0.0, "tap", 0)
riff(72, 78, lo=0.0, hi=7.0, amp=0.62, base=0)
riff(78, 79, lo=3.0, hi=8.0, amp=0.5)

# ---- DIP (79): one quiet bar.
clear(T(79), T(80))
add(T(79, 4), -0.3, "tap", 0)
add(T(79, 8), 0.3, "curve", 1)

# ---- THEME 2 (80-88).
riff(80, 88, lo=4.0, hi=8.5, amp=0.7, curve_slot=14)
add(T(80, 0), 0.0, "smash", 0)
clear(T(80, 1), T(80, 2))

# ---- BUILD 2 (88-92), ROLL 2 (92-95), HOLD 2 (95): tighter, faster.
clear(T(88), T(92))
for b in range(88, 92):
    for s in range(0, 16, 2):
        i = (b - 88) * 8 + s // 2
        amp = 0.8 - 0.55 * i / 32
        x = amp if i % 2 == 0 else -amp
        lv = 0 if s % 8 == 0 else (1 if s % 4 == 0 else (2 if b >= 90 else 3))
        add(T(b, s), x, "tap", lv, tag="build")
        if b >= 90 and s % 4 == 2:
            add(T(b, s + 1), x * 0.4, "chain", 3, tag="build")
clear(T(92), T(95))
spiral(92, 95, a0=0.8, a1=0.05, turns=7, lvl_pattern=(0, 3, 3, 3, 1, 3, 2, 3))
clear(T(95), T(96))
add(T(95, 0), 0.0, "slide", 0, end=(T(95, 5), 0.0))
for s in (1, 2, 3):
    spikes_around(T(95, s), 0.0, lvl=1, width=0.5)

# ---- DROP 2 (96-128): everything; a second comet halfway.
drop(96, 128, True)
clear(T(112), T(112, 2))
add(T(112, 0), 0.0, "comet", 1, tag="comet")

# ---- OUTRO: the last hit, the blade goes under.
clear(T(127, 9), T(140))
add(T(127, 12), 0.4, "tap", 1)
add(T(128, 0), 0.0, "smash", 0)
add(T(128, 8), 0.0, "slide", 0, end=(T(129, 8), 0.0))

NOTES.sort(key=lambda n: n["t"])


# ---- Expert: 16th chains on the hats in the drops' second halves, threading between notes.
def hat_chains(ranges, lvl):
    for b0, b1 in ranges:
        for b in range(b0, b1):
            for s in range(1, 16, 2):
                t = T(b, s)
                if g(b, s, 3) < 0.55 or busy(t, 0.9):
                    continue
                before = [n for n in NOTES if n["t"] < t and n["kind"] != "spike"]
                after = [n for n in NOTES if n["t"] > t and n["kind"] != "spike"]
                if not before or not after:
                    continue
                a, c = before[-1], after[0]
                k = (t - a.get("end_t", a["t"])) / max(0.01, c["t"] - a.get("end_t", a["t"]))
                x = a.get("end_x", a["x"]) + (c["x"] - a.get("end_x", a["x"])) * max(0.0, min(1.0, k))
                NOTES.append({"t": round(t, 4), "x": round(clamp(x), 3), "kind": "chain", "lvl": lvl, "tag": "hat"})
        NOTES.sort(key=lambda n: n["t"])


hat_chains(((56, 63), (112, 127)), 3)
# ---- ULTRA: hats through every drop and theme, snares all smashed.
hat_chains(((8, 24), (32, 56), (72, 78), (80, 88), (96, 112)), 4)
for n in NOTES:
    if n["kind"] == "tap" and slot_of(n["t"]) % 16 == 8 and (32 <= (n["t"] - OFF) / BAR < 64 or 96 <= (n["t"] - OFF) / BAR < 128):
        n["ultra_kind"] = "smash"
NOTES.sort(key=lambda n: n["t"])


def assign_levels():
    """Keep each difficulty's spacing: a note too close to the previous one on its own
    difficulty moves up a level."""
    NOTES.sort(key=lambda n: n["t"])
    gaps = [BEAT * 0.95, BEAT * 0.48, S16 * 1.9, S16 * 0.95, S16 * 0.95]
    for d in range(5):
        last = None
        for n in NOTES:
            if n["lvl"] > d:
                continue
            if last is not None and n["t"] - last.get("end_t", last["t"]) < gaps[d] - 1e-3 and n["kind"] != "spike":
                if n["kind"] in ("comet", "eclipse"):
                    last["lvl"] = max(last["lvl"], d + 1)
                    last = n
                    continue
                n["lvl"] = d + 1
                continue
            if n["kind"] != "spike":
                last = n


assign_levels()

# ---- Quick flips (all difficulties below ULTRA): the frozen bars, the end of drop one,
# the quiet bar. No ball may land meanwhile: notes in a flip's window become ULTRA-only.
QUICK = 0.55
FLIPS = []
for q in (T(31, 7), T(63, 9), T(79, 11), T(95, 7)):
    a, b = q - 0.12, q + QUICK + 0.12
    hit = [n for n in NOTES if n["lvl"] < 4 and n["t"] <= b and n.get("end_t", n["t"]) >= a]
    if any(n["kind"] in ("comet", "eclipse") for n in hit):
        continue
    for n in hit:
        n["lvl"] = 4
    FLIPS.append(round(q, 4))
print(f"quick flips: {len(FLIPS)}")


# =================================================================== per difficulty

KIND_FLOOR = {"chain": 1, "spike": 1, "prism": 1, "curve": 1}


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
    tidy = []
    for n in out:
        if tidy and abs(n["t"] - tidy[-1]["t"]) < S16 * 0.6:
            if n["kind"] == "spike" or tidy[-1]["kind"] == "spike":
                tidy.append(n)
                continue
            if tidy[-1]["kind"] == "tap" and n["kind"] != "tap":
                tidy[-1] = n
            continue
        tidy.append(n)
    return tidy


def catchable(n):
    return n["kind"] not in ("spike", "eclipse")


def enforce_reach(notes, d):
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


def fix_spikes(notes, d):
    """A spike that ended up on the path (after reach fixes) moves to the far side or goes."""
    cat = [n for n in notes if catchable(n)]
    keep = []
    for n in notes:
        if n["kind"] != "spike":
            keep.append(n)
            continue
        before = [c for c in cat if c["t"] <= n["t"]]
        after = [c for c in cat if c["t"] > n["t"]]
        if before and after:
            a, c = before[-1], after[0]
            k = (n["t"] - a.get("end_t", a["t"])) / max(0.01, c["t"] - a.get("end_t", a["t"]))
            k = max(0.0, min(1.0, k))
            path = a.get("end_x", a["x"]) + (c["x"] - a.get("end_x", a["x"])) * k
            if abs(path - n["x"]) < HALF[d] + 0.12:
                alt = -0.74 if path > 0 else 0.74
                if abs(path - alt) < HALF[d] + 0.12:
                    continue
                n["x"] = alt
        keep.append(n)
    notes[:] = keep


def check(notes, d):
    probs = []
    cat = [n for n in notes if catchable(n)]
    for a, b in zip(cat, cat[1:]):
        gap = b["t"] - a.get("end_t", a["t"])
        if gap < S16 * 0.9 - 1e-3:
            probs.append(f"{b['t']:.2f} gap {gap:.3f}")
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
    with open(f"{OUT}/{d}.json", "w") as f:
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


for d in DIFFS:
    notes = for_diff(d)
    fixed = enforce_reach(notes, d)
    fix_spikes(notes, d)
    probs = check(notes, d)
    write(d, notes)
    if fixed or probs:
        print(f"        reach fixes {fixed}; problems {len(probs)}: {probs[:6]}")

# =================================================================== show.json

parts = [
    ("intro", 0, 6), ("build", 6, 8), ("groove", 8, 24), ("build", 24, 32), ("drop", 32, 64), ("break", 64, 71),
    ("calm", 71, 79), ("build", 79, 80), ("groove", 80, 88), ("build", 88, 96), ("drop", 96, 128), ("outro", 128, NBARS + 1),
]
show = {"parts": [{"t": round(0.0 if a == 0 else T(a), 4), "end": round(T(b), 4), "section": s} for s, a, b in parts], "cues": []}
# Drum hits for the theme's pulses, from the 16th grid of the full mix: kicks are local peaks
# of the low band, snares strong all-band onsets with little low end.
kicks, snares = [], []
for i, r in enumerate(GRID):
    v = r[1]
    if v >= 0.8 and (i == 0 or GRID[i - 1][1] <= v) and (i + 1 >= len(GRID) or GRID[i + 1][1] <= v):
        if not kicks or r[0] - kicks[-1][0] > S16 * 1.5:
            kicks.append([round(r[0], 4), round(min(1.0, v / 2.0), 3)])
    if r[2] >= 1.2 and v < 0.9 and i % 2 == 0:
        snares.append([round(r[0], 4), round(min(1.0, r[2] / 2.0), 3)])
show["flips"] = FLIPS


def _rows(xs, per=8):
    return ",\n    ".join(", ".join(json.dumps(x) for x in xs[i:i + per]) for i in range(0, len(xs), per))


with open(f"{OUT}/show.json", "w") as f:
    f.write("{\n")
    f.write('  "parts": ' + json.dumps(show["parts"], indent=2).replace("\n", "\n  ") + ",\n")
    f.write('  "cues": [],\n')
    f.write('  "flips": ' + json.dumps(show["flips"]) + ",\n")
    f.write('  "kicks": [\n    ' + _rows(kicks) + "\n  ],\n")
    f.write('  "snares": [\n    ' + _rows(snares) + "\n  ]\n")
    f.write("}\n")
print(f"show.json: {len(show['parts'])} parts, {len(kicks)} kicks, {len(snares)} snares")
