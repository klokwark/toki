#!/usr/bin/env python3
"""Hand-choreographed charts for RezaDead - pretend (110 BPM).

Usage:
    backbeat --dump rezadead-pretend --json > grid.json
    python3 tools/pretend_level.py grid.json songs/rezadead-pretend

The grid gives, per 16th note: [time, kick, all-onsets, hats, intensity].
Rhythm comes from the music; movement comes from the choreography below.
Writes easy/normal/hard/expert.json and tutorial.json (auto: false).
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

# Bars on the corrected downbeat grid (the drop lands on bar 7 = 17.22 s).
INTRO = range(0, 6)
FILL = [6]
DROP1 = range(7, 15)
DROP2 = range(15, 23)
DROP3 = range(23, 31)
BREAK = range(31, 39)
ROLL = range(39, 44)
OUTRO = range(44, NBARS)


def T(bar, slot):
    return OFF + (bar * 16 + slot) * S16


def g(bar, slot, col):
    k = bar * 16 + slot
    if k < 0 or k >= len(GRID):
        return 0.0
    return GRID[k][col]


def kick(b, s):
    return g(b, s, 1)


def onset(b, s):
    return g(b, s, 2)


def hat(b, s):
    return g(b, s, 3)


def clamp(v, lo=-LIM, hi=LIM):
    return max(lo, min(hi, v))


# ----------------------------------------------------------------- rhythm


def rhythm_expert():
    """Returns list of (bar, slot, tag) - tag marks musical role."""
    out = []
    for b in range(NBARS):
        if b in INTRO:
            if b in (2, 3):
                slots = [0, 8]
            elif b == 6:
                slots = [0, 2, 4, 6, 8, 10, 12, 14]
            else:
                slots = [0, 4, 8, 12] + [s for s in (6, 14) if kick(b, s) > 0.4]
            out += [(b, s, "intro") for s in sorted(set(slots))]
        elif b in FILL:
            slots = [s for s in range(16) if kick(b, s) >= 0.6 and s % 1 == 0]
            out += [(b, s, "fill") for s in slots]
        elif b in DROP1 or b in DROP2 or b in DROP3 or b in BREAK:
            section = "drop1" if b in DROP1 else "drop2" if b in DROP2 else "drop3" if b in DROP3 else "break"
            chosen = set()
            for s in range(16):
                strong_kick = kick(b, s) >= 0.75
                if section == "break":
                    if strong_kick and s % 2 == 0:
                        chosen.add(s)
                    continue
                if strong_kick:
                    chosen.add(s)
                # 16th bursts on hat triplets (### groups) in later drops.
                if section in ("drop2", "drop3") and s + 2 < 16:
                    if onset(b, s) >= 0.75 and onset(b, s + 1) >= 0.75 and onset(b, s + 2) >= 0.75:
                        if section == "drop3" or s % 4 == 0:
                            chosen.update([s, s + 1, s + 2])
            if 0 not in chosen:
                chosen.add(0)
            out += [(b, s, section) for s in sorted(chosen)]
        elif b in ROLL:
            slots = [s for s in (0, 2, 5, 8, 10) if onset(b, s) >= 0.55]
            slots += [12, 13, 14, 15]
            out += [(b, s, "roll") for s in sorted(set(slots))]
        else:  # outro
            if b == NBARS - 1:
                out.append((b, 0, "final"))
            elif b == NBARS - 2:
                slots = [s for s in range(16) if kick(b, s) >= 0.8]
                out += [(b, s, "flourish") for s in slots]
            else:
                out += [(b, s, "outro") for s in (0, 4, 8, 12) if onset(b, s) >= 0.4 or s == 0]
    return out


SMASH_EXPERT = {(8, 0), (12, 0), (16, 0), (20, 0), (24, 0), (26, 0), (28, 0), (31, 0), (35, 0), (39, 0), (41, 0), (43, 0)}


# ----------------------------------------------------------------- movement


def choreograph(rhythm, smashes, amp_scale=1.0):
    notes = []
    x = 0.0
    side = 1.0
    i_in_section = 0
    last_section = None
    phrase_cache = {}
    for idx, (b, s, tag) in enumerate(rhythm):
        t = T(b, s)
        if tag != last_section:
            i_in_section = 0
            last_section = tag
        kind = "smash" if (b, s) in smashes or tag == "final" else "tap"
        prev_t = notes[-1]["t"] if notes else t - 9
        dt = t - prev_t

        if tag == "intro":
            if b == 6:
                k = s // 2
                nx = (1 if k % 2 == 0 else -1) * (0.5 - 0.055 * k)
            else:
                nx = 0.6 * math.sin(i_in_section * math.pi / 2.6)
        elif tag == "fill":
            nx = (1 if i_in_section % 2 == 0 else -1) * (0.15 + 0.11 * i_in_section)
        elif tag in ("drop1", "drop2", "drop3"):
            center = 0.28 * math.sin(b * 1.3)
            amp = {"drop1": 0.42, "drop2": 0.46, "drop3": 0.48}[tag] * amp_scale
            if dt < S16 * 1.5:
                # 16th burst: stair-step toward where the next zig would land.
                nx = x + side * 0.13
            else:
                side = -side
                nx = center + side * amp
            # Mirror every other two-bar phrase for musical repetition.
            key = (tag, (b // 2) % 2, s)
            pkey = (tag, ((b // 2) + 1) % 2, s)
            if (b // 2) % 2 == 1 and pkey in phrase_cache and abs(phrase_cache[pkey] - x) < 2:
                cand = -phrase_cache[pkey]
                if abs(cand - x) <= PADDLE_SPEED * dt + 0.15:
                    nx = cand
            phrase_cache[key] = nx
        elif tag == "break":
            phase = (t - T(31, 0)) / (BEAT * 16) * 2 * math.pi
            nx = 0.72 * amp_scale * math.sin(phase) + 0.12 * math.sin(phase * 2)
        elif tag == "roll":
            if s >= 12:
                nx = x - math.copysign(0.14, x if abs(x) > 0.05 else 1)
            else:
                side = -side
                nx = side * (0.45 + 0.1 * (s % 4)) * amp_scale
        elif tag == "flourish":
            side = -side
            nx = side * (0.65 - 0.06 * i_in_section)
        elif tag == "final":
            nx = 0.0
        else:  # outro
            nx = 0.55 * math.sin(i_in_section * math.pi / 2.2) * (1 - 0.1 * i_in_section)

        if kind == "smash" and tag not in ("final",):
            # Cross-court smash.
            nx = -math.copysign(0.62 * amp_scale, x if abs(x) > 0.05 else 1)
            side = math.copysign(1, nx)
        notes.append({"t": round(t, 4), "x": clamp(nx), "kind": kind})
        x = notes[-1]["x"]
        i_in_section += 1
    return notes


def enforce_reach(notes, diff):
    """Clamp moves to what a keyboard player can physically reach."""
    vmax = PADDLE_SPEED * MOVE[diff]
    slack = HALF[diff] * 0.7
    fixed = 0
    for i in range(1, len(notes)):
        dt = notes[i]["t"] - notes[i - 1]["t"]
        reach = vmax * dt + slack
        dx = notes[i]["x"] - notes[i - 1]["x"]
        if abs(dx) > reach:
            notes[i]["x"] = round(notes[i - 1]["x"] + math.copysign(reach * 0.97, dx), 3)
            fixed += 1
    for n in notes:
        n["x"] = round(clamp(n["x"]), 3)
    return fixed


# ----------------------------------------------------------------- derived difficulties


def thin(rhythm, keep):
    return [r for r in rhythm if keep(r)]


def hard_rhythm():
    out = []
    last_t = -9
    for b, s, tag in rhythm_expert():
        t = T(b, s)
        if t - last_t < S16 * 1.9 and tag not in ("final",):
            continue  # no 16ths on Hard
        out.append((b, s, tag))
        last_t = t
    return out


def normal_rhythm():
    out = []
    last_t = -9
    for b, s, tag in rhythm_expert():
        t = T(b, s)
        if tag in ("roll",) and s in (13, 15):
            continue
        min_gap = BEAT * 0.98 if tag in ("intro", "outro", "break") else S16 * 3.9
        if t - last_t < min_gap and tag != "final":
            continue
        out.append((b, s, tag))
        last_t = t
    return out


def easy_rhythm():
    out = []
    last_t = -9
    for b, s, tag in rhythm_expert():
        t = T(b, s)
        if s % 4 != 0 and tag != "final":
            continue
        if t - last_t < BEAT * 1.9 and tag not in ("drop1", "drop2", "drop3", "final"):
            continue
        if t - last_t < BEAT * 0.98:
            continue
        out.append((b, s, tag))
        last_t = t
    return out


def rate(notes, diff):
    if len(notes) < 2:
        return 1
    dens = []
    t = notes[0]["t"]
    while t < notes[-1]["t"]:
        dens.append(sum(1 for n in notes if t <= n["t"] < t + 4) / 4)
        t += 1
    dens.sort()
    d85 = dens[int((len(dens) - 1) * 0.85)]
    sp = sorted(max(0, abs(b["x"] - a["x"]) - HALF[diff] * 0.6) / max(0.05, b["t"] - a["t"]) for a, b in zip(notes, notes[1:]))
    s85 = sp[int((len(sp) - 1) * 0.85)]
    smash = sum(1 for n in notes if n["kind"] == "smash") / len(notes)
    approach = {"easy": 1.55, "normal": 1.32, "hard": 1.12, "expert": 0.96}[diff]
    r = d85 * 1.55 + s85 * 0.9 + smash * 6 + (0.30 - HALF[diff]) * 12 + (1.6 - approach) * 2
    return max(1, min(15, round(r)))


def write(diff, notes, captions=None, end=None, name=None):
    level = rate(notes, diff)
    doc = {"difficulty": diff, "level": level, "auto": False, "author": "Liliya"}
    if end is not None:
        doc["end"] = round(end, 3)
    if captions:
        doc["captions"] = captions
    doc["notes"] = notes
    path = f"{OUT}/{name or diff}.json"
    with open(path, "w") as f:
        f.write("{\n")
        for k, v in doc.items():
            if k == "notes":
                continue
            f.write(f'  "{k}": {json.dumps(v)},\n')
        f.write('  "notes": [\n')
        for i, n in enumerate(notes):
            comma = "," if i + 1 < len(notes) else ""
            extra = ""
            if "end_t" in n:
                extra = f', "end_t": {n["end_t"]:.4f}, "end_x": {n["end_x"]:.3f}'
            f.write(f'    {{"t": {n["t"]:.4f}, "x": {n["x"]:.3f}, "kind": "{n["kind"]}"{extra}}}{comma}\n')
        f.write("  ]\n}\n")
    smashes = sum(1 for n in notes if n["kind"] == "smash")
    print(f"{(name or diff):<9} level {level:>2}  {len(notes):>4} notes  {smashes:>2} smashes  {len(notes) / (notes[-1]['t'] - notes[0]['t']):.2f} nps")


def add_variety(notes, diff):
    """Slides in the half-time break, chains on stair runs, spikes in drop 3, curves on accents."""
    out = []
    for i, n in enumerate(notes):
        n = dict(n)
        t = n["t"]
        bar = int((t - OFF) / (BEAT * 4) + 1e-6)
        nxt = notes[i + 1] if i + 1 < len(notes) else None
        prv = notes[i - 1] if i > 0 else None
        if n["kind"] == "tap" and nxt and bar in BREAK and diff != "easy":
            gap = nxt["t"] - t
            if gap >= BEAT * 0.95:
                n["kind"] = "slide"
                n["end_t"] = round(nxt["t"] - BEAT * 0.25, 4)
                n["end_x"] = round(clamp(nxt["x"] * 0.75), 3)
        if diff in ("hard", "expert") and n["kind"] == "tap" and prv and t - prv["t"] < S16 * 1.5 and (bar in DROP2 or bar in DROP3):
            n["kind"] = "chain"
        if diff != "easy" and n["kind"] == "tap" and bar in DROP1 and abs(((t - OFF) / BEAT) % 4 - 3) < 0.01:
            n["kind"] = "curve"
        out.append(n)
    if diff in ("hard", "expert"):
        for b in DROP3:
            if b % 2:
                continue
            ts = None
            for slot in (6, 7, 14, 15, 11):
                cand = T(b, slot)
                if not any(abs(m["t"] - cand) < S16 * 0.9 for m in out):
                    ts = cand
                    break
            if ts is None:
                continue
            before = [m for m in out if m["t"] < ts]
            after = [m for m in out if m["t"] > ts]
            if not before or not after:
                continue
            a_, b_ = before[-1], after[0]
            k = (ts - a_["t"]) / max(0.01, b_["t"] - a_["t"])
            path = a_["x"] + (b_["x"] - a_["x"]) * k
            x = -0.72 if path > 0 else 0.72
            if abs(x - path) > HALF[diff] * 2.6:
                out.append({"t": round(ts, 4), "x": x, "kind": "spike"})
    out.sort(key=lambda m: m["t"])
    return out


def nearest(notes, t, tol):
    best = None
    for i, n in enumerate(notes):
        if abs(n["t"] - t) <= tol and n["kind"] in ("tap", "smash", "curve") and (best is None or abs(n["t"] - t) < abs(notes[best]["t"] - t)):
            best = i
    return best


def make_prism(notes, i, count, diff):
    """Turn notes[i..i+count) into one prism group, fanning the shards out sideways."""
    side = -1 if notes[i]["x"] > 0 else 1
    vmax = PADDLE_SPEED * MOVE[diff]
    for k in range(1, count):
        dt = notes[i + k]["t"] - notes[i + k - 1]["t"]
        step = min(0.42, vmax * dt + HALF[diff] * 0.6)
        notes[i + k]["x"] = round(clamp(notes[i + k - 1]["x"] + side * step), 3)
    for k in range(count):
        notes[i + k]["kind"] = "prism"


def add_moments(notes, diff):
    """Comets on every drop downbeat (and the final hit), an eclipse late in the
    breakdown so the lights slam back on at the build, prisms on drop-1/2 phrases."""
    for b in (7, 15, 23, 44):
        i = nearest(notes, T(b, 0), S16 * 1.1)
        if i is not None:
            notes[i]["kind"] = "comet"
            notes[i].pop("end_t", None)
            notes[i].pop("end_x", None)
        else:
            # Nothing on the downbeat: put the comet there, between its neighbours (always reachable).
            t = T(b, 0)
            prv = [n for n in notes if n["t"] < t]
            nxt = [n for n in notes if n["t"] > t]
            if prv and nxt and t - prv[-1]["t"] >= S16 * 1.5 and nxt[0]["t"] - t >= S16 * 1.5 and prv[-1]["kind"] != "slide":
                x = round((prv[-1]["x"] + nxt[0]["x"]) / 2, 3)
                notes.append({"t": round(t, 4), "x": x, "kind": "comet"})
                notes.sort(key=lambda m: m["t"])
    if diff != "easy":
        i = nearest(notes, T(35, 0), BEAT * 1.6)
        if i is None:
            # The break is all slides: let the slide at bar 35 carry the eclipse instead.
            cands = [k for k, n in enumerate(notes) if abs(n["t"] - T(35, 0)) < BEAT * 2]
            i = cands[0] if cands else None
        if i is not None:
            notes[i]["kind"] = "eclipse"
            notes[i].pop("end_t", None)
            notes[i].pop("end_x", None)
        bars = {"normal": (10, 18), "hard": (9, 12, 18, 21), "expert": (9, 12, 17, 20)}[diff]
        for b in bars:
            lo, hi = T(b, 0), T(b + 1, 0)
            for i in range(1, len(notes) - 2):
                n = notes[i]
                if not (lo <= n["t"] < hi) or n["kind"] not in ("tap", "curve"):
                    continue
                if n["t"] - notes[i - 1]["t"] < BEAT * 0.7:
                    continue
                run = 1
                while run < 3 and i + run < len(notes):
                    gap = notes[i + run]["t"] - notes[i + run - 1]["t"]
                    if gap < S16 * 1.9 or gap > BEAT * 1.05 or notes[i + run]["kind"] not in ("tap", "curve"):
                        break
                    run += 1
                after = notes[i + run]["t"] - notes[i + run - 1]["t"] if i + run < len(notes) else 9
                if run >= 2 and after > BEAT * 1.05:
                    make_prism(notes, i, run, diff)
                    break
                if run >= 2 and run == 3:
                    make_prism(notes, i, 2, diff)
                    break
    return notes


ex = choreograph(rhythm_expert(), SMASH_EXPERT, 1.0)
f = enforce_reach(ex, "expert")
ex = add_moments(add_variety(ex, "expert"), "expert")
write("expert", ex)

hd = choreograph(hard_rhythm(), {(7, 0), (15, 0), (23, 0), (27, 0), (31, 0), (39, 0), (43, 0)}, 0.95)
enforce_reach(hd, "hard")
hd = add_moments(add_variety(hd, "hard"), "hard")
write("hard", hd)

nm = choreograph(normal_rhythm(), {(7, 0), (15, 0), (23, 0), (31, 0), (39, 0)}, 0.85)
enforce_reach(nm, "normal")
nm = add_moments(add_variety(nm, "normal"), "normal")
write("normal", nm)

ez = choreograph(easy_rhythm(), {(7, 0), (23, 0)}, 0.7)
enforce_reach(ez, "easy")
ez = add_moments(add_variety(ez, "easy"), "easy")
write("easy", ez)

# ----------------------------------------------------------------- tutorial

tut = []


def add(b, s, x, kind="tap"):
    tut.append({"t": round(T(b, s), 4), "x": x, "kind": kind})


for b in (0, 1):
    add(b, 0, 0.0)
    add(b, 8, 0.0)
for b, xs in ((2, (-0.3, 0.3)), (3, (-0.35, 0.35))):
    add(b, 0, xs[0])
    add(b, 8, xs[1])
for b in (4, 5):
    for k, s in enumerate((0, 4, 8, 12)):
        add(b, s, round(0.5 * math.sin((b * 4 + k) * math.pi / 4), 3))
for k, s in enumerate((0, 4, 8, 12)):
    add(6, s, [0.4, -0.4, 0.4, -0.4][k])
for b in range(7, 11):
    for k, s in enumerate((0, 4, 8, 12)):
        add(b, s, [0.35, -0.35, 0.2, -0.2][k] * (1 if b % 2 == 0 else -1))
for b in range(11, 15):
    add(b, 0, 0.0 if b == 11 else (0.45 if b % 2 else -0.45), "smash")
    add(b, 8, -0.3 if b % 2 else 0.3)
for b in range(15, 19):
    # SLIDES: one slide per bar riding across the court.
    x0 = -0.6 if b % 2 == 0 else 0.6
    tut.append({"t": round(T(b, 0), 4), "x": x0, "kind": "slide", "end_t": round(T(b, 10), 4), "end_x": -x0 * 0.8})
    tut.append({"t": round(T(b, 14), 4), "x": round(-x0 * 0.6, 3), "kind": "tap"})
for b in range(19, 23):
    # CHAINS & SPIKES: a chain sweep, then a spike to dodge.
    side = 1 if b % 2 == 0 else -1
    tut.append({"t": round(T(b, 0), 4), "x": -0.5 * side, "kind": "tap"})
    for k, s16 in enumerate((2, 3, 4, 5, 6)):
        tut.append({"t": round(T(b, s16), 4), "x": round(-0.5 * side + 0.22 * side * (k + 1), 3), "kind": "chain"})
    tut.append({"t": round(T(b, 10), 4), "x": round(-0.6 * side, 3), "kind": "spike"})
    tut.append({"t": round(T(b, 12), 4), "x": round(0.55 * side, 3), "kind": "tap"})
for n in nm:
    if T(23, 0) - 0.01 <= n["t"] < T(31, 0) - 0.01:
        tut.append(dict(n))
add(31, 0, 0.0, "smash")
tut.sort(key=lambda m: m["t"])
enforce_reach(tut, "easy")
for n in tut:
    if abs(n["t"] - T(23, 0)) < 0.01:
        n["kind"] = "comet"
pr = [k for k, n in enumerate(tut) if T(27, 0) - 0.01 <= n["t"] < T(28, 0) and n["kind"] in ("tap", "curve")]
if len(pr) >= 2 and tut[pr[1]]["t"] - tut[pr[0]]["t"] <= BEAT * 1.05:
    make_prism(tut, pr[0], 2, "normal")

captions = [
    {"t": -3.2, "d": 4.4, "title": "WELCOME TO EUPHONIA", "sub": "Balls fly at you on the beat. Send every one of them back."},
    {"t": round(T(0, 0) - 0.3, 3), "d": 5.6, "title": "MOVE YOUR PADDLE", "sub": "Mouse - or the arrow keys / A and D. Hold SHIFT to dash.", "focus": "paddle"},
    {"t": round(T(2, 0) - 0.4, 3), "d": 7.5, "title": "FOLLOW THE LIGHT", "sub": "A pool of light marks where each ball lands. Line your paddle's ticks up with it.", "focus": "rings"},
    {"t": round(T(6, 0), 3), "d": 2.1, "title": "HERE COMES THE DROP", "sub": ""},
    {"t": round(T(7, 0) + 0.1, 3), "d": 6.5, "title": "CATCH IT CENTERED", "sub": "Middle of the paddle = PERFECT. Edges = GOOD.", "focus": "paddle"},
    {"t": round(T(11, 0) - 1.0, 3), "d": 9.5, "title": "SMASH!", "sub": "Pink balls: catch them AND press SPACE (or click) the moment they land.", "focus": "smash"},
    {"t": round(T(15, 0) - 1.0, 3), "d": 8.5, "title": "SLIDES", "sub": "Some balls stick to your paddle and slide. Stay under them until they let go.", "focus": "slides"},
    {"t": round(T(19, 0) - 1.0, 3), "d": 8.5, "title": "CHAINS & SPIKES", "sub": "Sweep through the small chain orbs. Red spiked balls: get OUT of the way!", "focus": "chains"},
    {"t": round(T(23, 0) - 2.2, 3), "d": 3.4, "title": "COMET INCOMING", "sub": "It waits on the horizon, then streaks in. Be on its burning lane."},
    {"t": round(T(23, 0) + 1.2, 3), "d": 5.0, "title": "NOW YOU", "sub": "PERFECTs fill the DRIVE meter - when it fires, your score doubles. Go!", "focus": "drive"},
    {"t": round(T(27, 0) - 1.8, 3), "d": 3.6, "title": "PRISM", "sub": "A glass sphere shatters on the beat. Catch every shard."},
    {"t": round(T(31, 0) - 0.4, 3), "d": 5.0, "title": "TUTORIAL COMPLETE", "sub": "You're ready. Pick a song and go."},
]
write("easy", tut, captions=captions, end=T(31, 0) + 4.5, name="tutorial")
print(f"reach fixes on expert: {f}")
