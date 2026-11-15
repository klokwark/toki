#!/usr/bin/env python3
"""Hand-choreographed showcase level: Elektronomia - Sky High pt.II (128 BPM).

Usage:
    toki --dump elektronomia-sky-high-pt-ii --json > grid.json
    python3 tools/skyhigh2_level.py grid.json songs/elektronomia-sky-high-pt-ii

The grid gives, per 16th: [t, kick, all, hats, intensity, melody onset, pitch, melody level].
NORMAL is the designed chart (every bar choreographed below); easy / hard / expert are
derived from it. Also writes show.json (hand-set sections + cues on the real bar lines).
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
GRID = G["grid"]
NBARS = len(GRID) // 16
LIM = 0.86

PADDLE_SPEED = 2.7
HALF = {"easy": 0.30, "normal": 0.25, "hard": 0.215, "expert": 0.185}
MOVE = {"easy": 0.45, "normal": 0.62, "hard": 0.85, "expert": 1.0}

# ---- song map (bars on the corrected downbeat grid; verified against beat loudness)
INTRO_A = range(0, 4)
INTRO_B = range(4, 8)
GROOVE_A = range(8, 16)
GROOVE_B = range(16, 24)
PRE1 = 24
DROP1 = range(25, 41)
PAUSE = 41
BUILD1 = range(42, 47)
DROP2 = range(47, 71)
SILENCE = range(71, 73)
BREAK1 = range(73, 79)
BUILD2 = range(79, 81)
FLOW = range(81, 97)
BREAK2 = range(97, 101)
BUILD3 = range(101, 105)
PRE3 = 105
FINAL = range(106, 130)
LAST = 130


def T(bar, slot=0):
    return OFF + (bar * 16 + slot) * S16


def g(bar, slot, col):
    k = bar * 16 + slot
    if k < 0 or k >= len(GRID):
        return 0.0
    return GRID[k][col]


kick = lambda b, s: g(b, s, 1)
onset = lambda b, s: g(b, s, 2)
mel = lambda b, s: g(b, s, 5)
pitch = lambda b, s: g(b, s, 6)


def clamp(v, lo=-LIM, hi=LIM):
    return max(lo, min(hi, v))


def mel_x(b, s, amp=1.5):
    """Higher melody notes sit further right."""
    p = sum(pitch(b, s + k) for k in range(0, 2)) / 2
    return clamp((p - 0.5) * amp, -0.75, 0.75)


NOTES = []


def add(b, s, x, kind="tap", end=None):
    n = {"t": round(T(b, s), 4), "x": round(clamp(x), 3), "kind": kind, "bar": b, "slot": s}
    if end is not None:
        eb, es, ex = end
        n["end_t"] = round(T(eb, es), 4)
        n["end_x"] = round(clamp(ex), 3)
    NOTES.append(n)
    return n


def strong(b, slots, thresh, col=2):
    return [s for s in slots if g(b, s, col) >= thresh]


# =================================================================== NORMAL (designed)

# Intro A: a calm call-and-response around the centre.
for b, xs in zip(INTRO_A, ((0.0, -0.3), (0.3, 0.0), (-0.35, 0.35))):
    add(b, 0, xs[0])
    add(b, 8, xs[1])
for s, x in ((0, 0.0), (4, -0.4), (8, 0.4), (12, -0.5), (14, 0.5)):  # bar 3 rising fill
    add(3, s, x)

# Intro B: quarters riding the melody line.
for b in INTRO_B:
    for s in (0, 4, 8, 12):
        if b == 7 and s >= 8:
            continue
        add(b, s, mel_x(b, s, 1.2))
for k, s in enumerate((8, 10, 12, 14)):  # bar 7: chain run sweeping right into the groove
    add(7, s, -0.3 + 0.2 * k, "chain")

# Grooves A + B: quarters + melodic 8th pickups; 2-bar phrases mirrored left/right.
for b in list(GROOVE_A) + list(GROOVE_B):
    if b in (22, 23):
        continue
    side = 1 if (b // 2) % 2 == 0 else -1
    base = [0, 4, 8, 12]
    extra = [s for s in (6, 14) if b >= 16 and mel(b, s) >= 0.8 and onset(b, s) >= 0.55][:1]
    for s in sorted(base + extra):
        motif = side * (-0.55 + 1.1 * (s / 14.0)) if b % 2 == 0 else side * (0.5 - 0.9 * (s / 14.0))
        x = 0.65 * motif + 0.35 * mel_x(b, s)
        kind = "curve" if (s == 12 and b % 4 == 3) else "tap"
        add(b, s, x, kind)
# Phrase accents.
for b in (12, 16, 20):
    for n in NOTES:
        if n["bar"] == b and n["slot"] == 0:
            n["kind"] = "smash"
# Bar 18: a held synth -> slide across.
NOTES[:] = [n for n in NOTES if not (n["bar"] == 18 and n["slot"] in (4, 8))]
for n in NOTES:
    if n["bar"] == 18 and n["slot"] == 0:
        n["kind"] = "slide"
        n["end_t"] = round(T(18, 9), 4)
        n["end_x"] = round(-n["x"] * 0.9, 3)
# Bar 21: the first glass prism (3 shards on the melody run).
NOTES[:] = [n for n in NOTES if not (n["bar"] == 21 and n["slot"] >= 8)]
for k, s in enumerate((8, 10, 12)):
    add(21, s, -0.45 + 0.42 * k, "prism")
# Bar 22: fill -> chain sweep left to right; bar 23: drop-out, two lonely taps.
add(22, 0, -0.55)
for k, s in enumerate((2, 4, 6, 8, 10, 12, 14)):
    add(22, s, -0.45 + 0.15 * k, "chain")
add(23, 0, 0.55)
add(23, 4, 0.2)
# Pre-drop stabs, then the comet on the drop.
for s, x in ((4, -0.55), (8, 0.55), (12, -0.3)):
    add(PRE1, s, x)
add(25, 0, 0.0, "comet")


def pick_slots(b, base, max_n, thresh, accents=(2, 6, 10, 14)):
    """The beats, then the strongest off-beat hits (never more than max_n per bar)."""
    acc = sorted((s for s in accents if onset(b, s) >= thresh), key=lambda s: -onset(b, s))
    room = max(0, max_n - len(base))
    return sorted(set(base) | set(acc[:room]))


def place(b, slots, period, amp, zig=0.26):
    """A big sweep across the court with a zigzag dance on top of it."""
    for i, s in enumerate(slots):
        beat_pos = (b * 16 + s) / 4.0
        centre = amp * math.sin(2 * math.pi * beat_pos / period)
        off = zig if (s // 2) % 2 == 0 else -zig
        if s % 4 == 2:
            off *= 0.4  # off-beat pickups sit between the dance steps
        add(b, s, centre + off + 0.12 * (mel_x(b, s) / 0.75))


def drop_bar(b, period, amp, max_n, thresh=0.82, skip0=False):
    base = [4, 8, 12] if skip0 else [0, 4, 8, 12]
    place(b, pick_slots(b, base, max_n, thresh), period, amp)


# DROP 1: figure-8 sweeps (2-bar period), smashes on phrase starts, prisms + curves.
for b in DROP1:
    if b == 40:
        continue
    drop_bar(b, 8.0, 0.55, 5 if b % 2 else 4, skip0=(b == 25))
for b, x in ((29, -0.62), (33, 0.62), (37, -0.62)):
    for n in NOTES:
        if n["bar"] == b and n["slot"] == 0:
            n["kind"] = "smash"
            n["x"] = x
for b in (31, 35):
    NOTES[:] = [n for n in NOTES if not (n["bar"] == b and n["slot"] >= 8)]
    d = 1 if b == 31 else -1
    for k, s in enumerate((8, 10, 12)):
        add(b, s, d * (-0.5 + 0.45 * k), "prism")
for n in NOTES:
    if n["bar"] in (27, 39) and n["slot"] == 12:
        n["kind"] = "curve"
add(40, 0, 0.5)
add(40, 4, 0.0)
add(40, 8, -0.5)
for k, s in enumerate((10, 12, 14)):
    add(40, s, -0.35 + 0.17 * k, "chain")

# Build 1 (bar 41 is a full stop): roll rising into drop 2.
add(42, 8, 0.0)
add(42, 12, 0.3)
for s, x in ((0, -0.3), (4, 0.3), (8, -0.4), (12, 0.4)):
    add(43, s, x)
for k, s in enumerate((0, 2, 4, 6, 8, 10, 12, 14)):
    x = 0.6 * math.sin(k * math.pi / 3.5)
    add(44, s, x, "tap" if s % 4 == 0 else "chain")
add(45, 0, -0.5, "slide", (45, 12, 0.5))
add(46, 4, 0.3)
add(46, 12, 0.0, "smash")
add(47, 0, -0.42, "comet")

# DROP 2: the spacious bars jump wall-to-wall, the busy bars run the syncopation.
for b in DROP2:
    if b == 47:
        slots = strong(b, (4, 8, 12), 0.5)
    elif b in (54, 62):
        add(b, 0, -0.6)
        for k, s in enumerate((2, 4, 6, 8, 10, 12, 14)):
            add(b, s, -0.5 + 0.16 * k, "chain")
        continue
    elif b == 70:
        for s, x in ((0, 0.5), (4, -0.2), (8, 0.3)):
            add(b, s, x)
        add(b, 12, -0.3, "smash")
        continue
    else:
        hits = [s for s in range(16) if onset(b, s) >= 0.75]
        if len(hits) <= 3:
            # Spacious bar: wall-to-wall jumps on its two big hits.
            slots = [0, 8]
            for i, s in enumerate(slots):
                add(b, s, 0.7 if (b + i) % 2 == 0 else -0.7)
            continue
        base = [s for s in (0, 4, 8, 12) if onset(b, s) >= 0.5 or kick(b, s) >= 0.6] or [0, 8]
        slots = pick_slots(b, base, 5, 0.75, accents=(2, 3, 6, 10, 11, 13, 14))
        thin = []
        for s in slots:
            if not thin or s - thin[-1] >= 2:
                thin.append(s)
        place(b, thin, 6.0, 0.5, 0.28)
        continue
for b in (51, 55, 59, 63, 67):
    for n in NOTES:
        if n["bar"] == b and n["slot"] == min(m["slot"] for m in NOTES if m["bar"] == b):
            n["kind"] = "smash"
for b in (57, 65):
    NOTES[:] = [n for n in NOTES if not (n["bar"] == b and n["slot"] >= 8)]
    d = -1 if b == 57 else 1
    for k, s in enumerate((8, 10, 12)):
        add(b, s, d * (-0.5 + 0.45 * k), "prism")

# Silence (71-72), then the ECLIPSE lands on the breakdown: played in white light.
add(73, 0, 0.0, "eclipse")
add(74, 0, -0.5, "slide", (74, 12, 0.3))
add(75, 0, 0.45)
add(75, 8, -0.2)
add(76, 0, 0.5, "slide", (76, 12, -0.4))
add(77, 0, -0.5)
add(77, 8, 0.2)
for s, x in ((0, 0.4), (4, -0.1), (8, 0.3), (12, -0.3)):
    add(78, s, x)
# Build 2: the light comes back; quarters into an 8th stream.
for s, x in ((0, -0.35), (4, 0.35), (8, -0.45), (12, 0.45)):
    add(79, s, x)
for k, s in enumerate((0, 2, 4, 6, 8, 10, 12)):
    add(80, s, 0.55 * math.cos(k * math.pi / 3), "tap" if s % 4 == 0 else "chain")
add(80, 14, 0.0, "smash")

# FLOW: a long winding chain river under the 16th hats, then melody, prisms and slides.
for b in FLOW:
    if b in range(82, 88):
        for s in range(0, 16, 2):
            beat_pos = (b * 16 + s) / 4.0
            x = 0.62 * math.sin(2 * math.pi * beat_pos / 12.0)
            add(b, s, x, "tap" if s % 4 == 0 else "chain")
        continue
    if b == 96:
        add(b, 0, 0.5)
        for k, s in enumerate((2, 4, 6, 8, 10, 12, 14)):
            add(b, s, 0.45 - 0.15 * k, "chain")
        continue
    side = 1 if b % 2 == 0 else -1
    for s in (0, 4, 8, 12):
        x = 0.5 * mel_x(b, s) + 0.35 * side * (1 if s in (0, 8) else -1)
        add(b, s, x, "curve" if s == 12 and b % 4 == 1 else "tap")
for b in (81, 89, 93):
    for n in NOTES:
        if n["bar"] == b and n["slot"] == 0:
            n["kind"] = "smash"
for b in (91, 95):
    NOTES[:] = [n for n in NOTES if not (n["bar"] == b and n["slot"] >= 8)]
    for k, s in enumerate((8, 10, 12)):
        add(b, s, (1 if b == 91 else -1) * (-0.5 + 0.45 * k), "prism")
NOTES[:] = [n for n in NOTES if not (n["bar"] == 88 and n["slot"] in (4, 8))]
for n in NOTES:
    if n["bar"] == 88 and n["slot"] == 0:
        n["kind"] = "slide"
        n["end_t"] = round(T(88, 10), 4)
        n["end_x"] = round(-n["x"], 3)

# Breakdown 2 + build 3.
add(97, 0, 0.0)
add(97, 8, -0.5, "slide", (98, 0, 0.4))
add(98, 8, -0.2)
add(99, 0, 0.5, "slide", (99, 12, -0.45))
add(100, 0, 0.3)
add(100, 8, -0.3)
add(100, 12, 0.3)
for b in (101, 102):
    for s in (0, 4, 8, 12):
        add(b, s, (0.4 if (s // 4 + b) % 2 == 0 else -0.4) * (0.6 + 0.1 * (s // 4)))
for k, s in enumerate((0, 2, 4, 6, 8, 10, 12, 14)):
    add(103, s, 0.65 * math.sin(k * math.pi / 3.5 + math.pi), "tap" if s % 4 == 0 else "chain")
add(104, 0, 0.4)
add(104, 4, -0.4)
add(104, 8, 0.0, "smash")
for s, x in ((0, -0.5), (4, 0.5), (8, -0.35)):
    add(PRE3, s, x)
add(PRE3, 12, 0.35, "smash")
add(106, 0, 0.42, "comet")

# FINAL DROP: everything at once.
for b in FINAL:
    if b in (106, 118):
        drop_bar(b, 8.0, 0.55, 5, skip0=True)
        continue
    if b == 129:
        continue
    drop_bar(b, 8.0 if b < 118 else 6.0, 0.6, 5 if b % 2 or b >= 122 else 4, thresh=0.8)
add(118, 0, -0.42, "comet")
for b in (110, 114, 122, 126):
    for n in NOTES:
        if n["bar"] == b and n["slot"] == 0:
            n["kind"] = "smash"
for b in (112, 116, 124):
    NOTES[:] = [n for n in NOTES if not (n["bar"] == b and n["slot"] >= 8)]
    d = 1 if b != 116 else -1
    for k, s in enumerate((8, 10, 12)):
        add(b, s, d * (-0.55 + 0.5 * k), "prism")
for n in NOTES:
    if n["bar"] in (109, 121) and n["slot"] == 12:
        n["kind"] = "curve"
add(129, 0, -0.5)
add(129, 4, 0.5)
for k, s in enumerate((8, 10, 12, 14)):
    add(129, s, 0.45 - 0.22 * k, "chain")
add(LAST, 0, 0.0, "comet")  # the last note is a comet strike


# =================================================================== tidy + reach


def tidy(notes, diff):
    notes.sort(key=lambda n: n["t"])
    out = []
    for n in notes:
        if out and abs(n["t"] - out[-1]["t"]) < S16 * 0.5:
            # same moment twice: keep the special one
            if n["kind"] != "tap" and out[-1]["kind"] == "tap":
                out[-1] = n
            continue
        out.append(n)
    # Avoid stacked taps (same spot twice in a row reads as a stutter).
    for i in range(1, len(out)):
        a, b = out[i - 1], out[i]
        if b["kind"] not in ("chain",) and a["kind"] != "chain" and abs(b["x"] - a["x"]) < 0.14:
            b["x"] = round(clamp(a["x"] + (0.18 if a["x"] < 0.3 else -0.18)), 3)
    return out


def enforce_reach(notes, diff):
    vmax = PADDLE_SPEED * MOVE[diff]
    slack = HALF[diff] * 0.7
    fixed = 0
    for i in range(1, len(notes)):
        prev = notes[i - 1]
        t0 = prev.get("end_t", prev["t"])
        x0 = prev.get("end_x", prev["x"])
        dt = max(0.01, notes[i]["t"] - t0)
        reach = vmax * dt + slack
        dx = notes[i]["x"] - x0
        if abs(dx) > reach:
            notes[i]["x"] = round(x0 + math.copysign(reach * 0.97, dx), 3)
            fixed += 1
    for n in notes:
        n["x"] = round(clamp(n["x"]), 3)
    return fixed


def rate(notes, diff):
    dens = []
    t = notes[0]["t"]
    while t < notes[-1]["t"]:
        dens.append(sum(1 for n in notes if t <= n["t"] < t + 4) / 4)
        t += 1
    dens.sort()
    d85 = dens[int((len(dens) - 1) * 0.85)]
    sp = sorted(max(0, abs(b["x"] - a["x"]) - HALF[diff] * 0.6) / max(0.05, b["t"] - a["t"]) for a, b in zip(notes, notes[1:]))
    s85 = sp[int((len(sp) - 1) * 0.85)]
    smash = sum(1 for n in notes if n["kind"] in ("smash", "comet", "prism")) / len(notes)
    approach = {"easy": 1.55, "normal": 1.32, "hard": 1.12, "expert": 0.96}[diff]
    r = d85 * 1.55 + s85 * 0.9 + smash * 6 + (0.30 - HALF[diff]) * 12 + (1.6 - approach) * 2
    return max(1, min(15, round(r)))


def write(diff, notes):
    level = rate(notes, diff)
    path = f"{OUT}/{diff}.json"
    with open(path, "w") as f:
        f.write("{\n")
        f.write(f'  "difficulty": "{diff}",\n  "level": {level},\n  "auto": false,\n  "author": "Liliya",\n')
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
    print(f"{diff:<7} level {level:>2}  {len(notes):>4} notes  {len(notes) / span:.2f} nps  {kinds}")


normal = tidy([dict(n) for n in NOTES], "normal")
fx = enforce_reach(normal, "normal")
write("normal", normal)

# ---- EASY: on-beat notes only, specials kept, no chains or prism splits.
easy = []
for n in normal:
    if n["kind"] == "chain":
        continue
    n = dict(n)
    if n["kind"] == "prism":
        n["kind"] = "tap"
    if n["slot"] % 4 != 0 and n["kind"] not in ("comet", "eclipse", "smash"):
        continue
    gap = BEAT * (0.98 if n["bar"] in list(DROP1) + list(DROP2) + list(FINAL) else 1.9)
    if easy and n["t"] - easy[-1].get("end_t", easy[-1]["t"]) < gap and n["kind"] not in ("comet", "eclipse"):
        continue
    easy.append(n)
easy = tidy(easy, "easy")
enforce_reach(easy, "easy")
write("easy", easy)

# ---- HARD: normal + offbeat 8ths where the track hits, 16th chains in fills, spikes.
hard = [dict(n) for n in normal]
taken = {round(n["t"], 3) for n in hard}
busy = list(GROOVE_A) + list(GROOVE_B) + list(DROP1) + list(DROP2) + list(FLOW) + list(FINAL)
for b in busy:
    for s in (2, 6, 10, 14):
        t = round(T(b, s), 3)
        if t in taken or onset(b, s) < 0.7:
            continue
        near = [n for n in hard if abs(n["t"] - t) < S16 * 1.9]
        if near or any(n.get("end_t", 0) > t > n["t"] for n in hard):
            continue
        prev = max((n for n in hard if n["t"] < t), key=lambda n: n["t"], default=None)
        nxt = min((n for n in hard if n["t"] > t), key=lambda n: n["t"], default=None)
        x = ((prev["x"] if prev else 0) + (nxt["x"] if nxt else 0)) / 2 + (0.15 if s % 4 == 2 else -0.15)
        hard.append({"t": t, "x": round(clamp(x), 3), "kind": "tap", "bar": b, "slot": s})
        taken.add(t)
for b in (22, 54, 62, 96, 129):  # fills become 16th chain rolls
    for s in range(1, 16, 2):
        t = round(T(b, s), 3)
        if t in taken:
            continue
        prev = max((n for n in hard if n["t"] < t), key=lambda n: n["t"], default=None)
        hard.append({"t": t, "x": prev["x"] if prev else 0, "kind": "chain", "bar": b, "slot": s})
        taken.add(t)
hard = tidy(hard, "hard")
# Smooth the inserted chain positions between their neighbours.
for i in range(1, len(hard) - 1):
    if hard[i]["kind"] == "chain" and hard[i]["slot"] % 2 == 1:
        hard[i]["x"] = round((hard[i - 1]["x"] + hard[i + 1]["x"]) / 2, 3)
for b in (31, 59, 66, 110, 120, 125):  # spikes in the gaps, away from the path
    t = T(b, 6)
    if any(abs(n["t"] - t) < S16 * 1.5 for n in hard):
        t = T(b, 11)
        if any(abs(n["t"] - t) < S16 * 1.5 for n in hard):
            continue
    before = [n for n in hard if n["t"] < t]
    after = [n for n in hard if n["t"] > t]
    if not before or not after:
        continue
    a, c = before[-1], after[0]
    k = (t - a["t"]) / max(0.01, c["t"] - a["t"])
    path = a["x"] + (c["x"] - a["x"]) * k
    hard.append({"t": round(t, 4), "x": -0.72 if path > 0 else 0.72, "kind": "spike", "bar": b, "slot": 6})
hard.sort(key=lambda n: n["t"])
enforce_reach(hard, "hard")
write("hard", hard)

# ---- EXPERT: hard + 16th chains threading the flow section + extra 16th pickups in drops.
ex = [dict(n) for n in hard]
taken = {round(n["t"], 3) for n in ex}
for b in range(82, 88):
    for s in range(1, 16, 2):
        t = round(T(b, s), 3)
        if t not in taken:
            ex.append({"t": t, "x": 0.0, "kind": "chain", "bar": b, "slot": s})
            taken.add(t)
for b in list(DROP1) + list(FINAL):
    for s in (3, 7, 11, 15):
        t = round(T(b, s), 3)
        if t in taken or onset(b, s) < 0.85:
            continue
        if any(abs(n["t"] - t) < S16 * 0.9 for n in ex):
            continue
        ex.append({"t": t, "x": 0.0, "kind": "chain", "bar": b, "slot": s})
        taken.add(t)
ex.sort(key=lambda n: n["t"])
for i in range(1, len(ex) - 1):
    if ex[i]["kind"] == "chain" and ex[i]["slot"] % 2 == 1:
        ex[i]["x"] = round((ex[i - 1]["x"] + ex[i + 1]["x"]) / 2, 3)
ex = tidy(ex, "expert")
enforce_reach(ex, "expert")
write("expert", ex)
print(f"normal reach fixes: {fx}")

# =================================================================== show.json
BAR = BEAT * 4
parts = [
    ("intro", 0, 8), ("groove", 8, 24), ("build", 24, 25), ("drop", 25, 41), ("break", 41, 42),
    ("build", 42, 47), ("drop", 47, 71), ("break", 71, 79), ("build", 79, 81), ("groove", 81, 97),
    ("break", 97, 101), ("build", 101, 106), ("drop", 106, 130), ("outro", 130, NBARS + 1),
]
show = {"parts": [{"t": round(0.0 if a == 0 else T(a), 4), "end": round(T(b), 4), "section": s} for s, a, b in parts], "cues": []}
cues = show["cues"]
cues.append({"t": 0.3, "fx": "title", "dur": round(BAR * 2, 3)})
for d0, d1 in ((25, 41), (47, 71), (106, 130)):
    cues += [{"t": round(T(d0), 4), "fx": f, "dur": dur} for f, dur in (("flash", 0.4), ("shockwave", 0.8), ("confetti", 0.1))]
    for b in range(d0, d1, 4):
        cues.append({"t": round(T(b), 4), "fx": "lasers", "dur": round(BAR * 2, 3)})
    for b in range(d0 + 8, d1, 8):
        cues.append({"t": round(T(b), 4), "fx": "flash", "dur": 0.3})
cues.append({"t": round(T(118), 4), "fx": "confetti", "dur": 0.1})
cues.append({"t": round(T(118), 4), "fx": "shockwave", "dur": 0.8})
for b in (46, 80, 105):
    cues.append({"t": round(T(b), 4), "fx": "strobe", "dur": round(BAR, 3)})
cues.append({"t": round(T(24), 4), "fx": "blackout", "dur": round(BAR * 0.9, 3)})
cues.append({"t": round(T(41), 4), "fx": "blackout", "dur": round(BAR, 3)})
cues.append({"t": round(T(71), 4), "fx": "blackout", "dur": round(BAR * 2, 3)})
cues.sort(key=lambda c: c["t"])
json.dump(show, open(f"{OUT}/show.json", "w"), indent=2)
print(f"show.json: {len(show['parts'])} parts, {len(cues)} cues")
