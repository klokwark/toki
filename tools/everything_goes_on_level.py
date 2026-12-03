#!/usr/bin/env python3
"""Charts for Porter Robinson & League of Legends - Everything Goes On (157 BPM), by klokwark.

Usage:
    toki --dump <song-id> --json > grid.json
    python3 tools/everything_goes_on_level.py grid.json stems_grid.json words.json songs/<song-id>

stems_grid.json holds per-16th values from the Demucs stems: kick / snare / hat (drums),
voc_on / voc_p / voc_lvl (vocal onset strength, pitch in MIDI, level) and oth_on / oth_p /
oth_lvl (the "other" stem: piano and synth lead). words.json is the aligned lyrics
({t, e, w, l, s} per word, the game's lyrics.words.json).

The voice leads. Every sung word is a ball, its pitch decides where it lands (high to the
right), and each line answers the one before it in mirror image, so the lane sways like a
lullaby. Held words are slides. A few words get their own moment: "darling" is a smash,
"Everything" splits into three prisms (Ev-ery-thing), "goes on" is one long slide across the
lane, the sea and the waves swerve, the setting sun sinks to the edge, "overcast" is an eclipse
that keeps the stage dark until chorus two strikes in on a comet and the light floods back.
The intro and the instrumental hook follow the piano/synth motif, the drums fill the gaps
between lines on hard and up, hats run as chains on ULTRA. Spikes are rare: this one is soft.

Every note carries the lowest difficulty it appears on (0 easy .. 4 ultra). Writes
easy/normal/hard/expert/ultra.json and show.json, and checks every chart.
"""
import json
import math
import statistics
import sys

G = json.load(open(sys.argv[1]))
ST = json.load(open(sys.argv[2]))
WORDS = json.load(open(sys.argv[3]))
OUT = sys.argv[4]
AUTHOR = "klokwark"
BPM = G["bpm"]
OFF = G["offset"]
BEAT = 60.0 / BPM
S16 = BEAT / 4
BAR = BEAT * 4
NSLOT = len(ST["kick"])
NBARS = NSLOT // 16
LIM = 0.86

PADDLE_SPEED = 2.7
HALF = {"easy": 0.30, "normal": 0.25, "hard": 0.215, "expert": 0.185, "ultra": 0.17}
DIFFS = ["easy", "normal", "hard", "expert", "ultra"]
MOVE = {"easy": 0.42, "normal": 0.6, "hard": 0.82, "expert": 1.0, "ultra": 1.3}

# (name, first bar, end bar, show section, drums)
SECTIONS = [
    ("intro", 0, 10, "intro", False),
    ("chorus1", 10, 26, "calm", False),
    ("verse1", 26, 42, "groove", True),
    ("verse2", 42, 57, "calm", False),
    ("chorus2", 57, 73, "drop", True),
    ("hook", 73, 81, "drop", True),
    ("bridge", 81, 90, "break", False),
    ("bridge2", 90, 98, "build", True),
    ("verse3", 98, 114, "calm", False),
    ("chorus3", 114, 130, "drop", True),
    ("outro", 130, NBARS + 1, "outro", False),
]


def T(bar, slot=0.0):
    return OFF + (bar * 16 + slot) * S16


def TS(slot):
    return OFF + slot * S16


def sl(t):
    return (t - OFF) / S16


def st(key, k):
    return ST[key][k] if 0 <= k < NSLOT else 0.0


def clamp(v, lo=-LIM, hi=LIM):
    return max(lo, min(hi, v))


def section_at(slot):
    b = slot / 16
    for s in SECTIONS:
        if s[1] <= b < s[2]:
            return s
    return SECTIONS[-1]


NOTES = []


def add(t, x, kind="tap", lvl=0, end=None, tag="", mx=4):
    n = {"t": round(t, 4), "x": round(clamp(x), 3), "kind": kind, "lvl": lvl, "tag": tag, "max": mx}
    if end is not None:
        n["end_t"] = round(end[0], 4)
        n["end_x"] = round(clamp(end[1]), 3)
    NOTES.append(n)
    return n


def clear(t0, t1, keep=()):
    NOTES[:] = [n for n in NOTES if not (t0 - 1e-4 <= n["t"] < t1 - 1e-4) or n["kind"] in keep]


def seen(n, at):
    return n["lvl"] <= at <= n.get("max", 4)


def free(t, slack, lvl):
    """No ball near t on any difficulty from `lvl` up."""
    return not any(busy(t, slack, a) for a in range(lvl, 5))


def busy(t, slack=1.6, at=4):
    """Is there a ball near t on difficulty `at` (ULTRA sees the most)?"""
    ns = [n for n in NOTES if seen(n, at)]
    return any(abs(n["t"] - t) < S16 * slack for n in ns) or any(n.get("end_t", n["t"]) + S16 * 0.9 > t > n["t"] - 1e-4 for n in ns)


def lvl_of(s, strength, base=0):
    """Half bars easy, beats normal, 8ths hard, 16ths expert (a weak 8th waits for expert)."""
    if s % 8 == 0:
        return base
    if s % 4 == 0:
        return max(base, 1 if strength >= 1.3 else 2)
    if s % 2 == 0:
        return max(base, 2 if strength >= 1.6 else (3 if strength >= 1.1 else 4))
    return max(base, 3 if strength >= 1.8 else 4)


def plain(w):
    return "".join(c for c in w.lower() if c.isalpha())


# =================================================================== the voice

def word_pitch(a, b):
    ps = [st("voc_p", k) for k in range(a, max(a + 1, b)) if st("voc_lvl", k) > 0.15 and st("voc_p", k) > 0]
    return statistics.median(ps) if ps else 0.0


def syllables(a, b):
    """Onsets inside a word (16ths after its start), at least an 8th apart."""
    out, last = [], 0
    for k in range(a + 2, b - 1):
        if st("voc_on", k) > 0.6 and k - a - last >= 2:
            out.append(k - a)
            last = k - a
    return out


LINES = {}
for w in WORDS:
    LINES.setdefault(w["l"], []).append(w)

prev_end_x = 0.0
for L in sorted(LINES):
    ws = sorted(LINES[L], key=lambda w: w["t"])
    slots = [(round(sl(w["t"])), round(sl(w["e"]))) for w in ws]
    raw = [word_pitch(a, b) for a, b in slots]
    known = [p for p in raw if p > 0]
    M = statistics.median(known) if known else 66.0
    ps = []
    for p in raw:
        p = p or (ps[-1] if ps else M)
        while p - M > 9.5:
            p -= 12
        while M - p > 9.5:
            p += 12
        ps.append(p)
    sgn = 1 if L % 2 == 0 else -1
    # Each line leans to its own side of the lane, the next one answers from the other.
    xs = [sgn * clamp(0.14 + (p - M) / 7.0 * 0.62, -0.78, 0.78) for p in ps]
    for i, (w, (a, b), x) in enumerate(zip(ws, slots, xs)):
        word = plain(w["w"])
        dur = max(1, b - a)
        nxt = slots[i + 1][0] if i + 1 < len(slots) else a + 64
        nx = xs[i + 1] if i + 1 < len(xs) else -x
        first = i == 0
        strength = st("voc_on", a) + (0.5 if dur >= 4 else 0) + (0.4 if dur >= 8 else 0) + (0.7 if first else 0)
        lvl = 0 if (dur >= 6 or first or (a % 4 == 0 and strength >= 0.9)) else lvl_of(a % 16, strength + 0.4)
        t = TS(a)
        end_slot = min(b, nxt - 2)
        long = end_slot - a >= 5
        tag = f"w{L}"

        if word == "darling":
            add(t, x, "smash", 0, tag="darling")
            if end_slot - a >= 10:
                add(TS(a + 4), x * 0.6, "slide", 1, end=(TS(end_slot), -x * 0.5), tag="darling")
            continue
        if word == "everything":
            for j in range(3):
                add(TS(a + 2 * j), (-0.5 + 0.5 * j) * sgn, "prism", 0 if j == 0 else 1, tag="every")
            if end_slot - (a + 8) >= 5:
                add(TS(a + 8), 0.55 * sgn, "slide", 1, end=(TS(end_slot), -0.25 * sgn), tag="every")
            continue
        if word == "on" and dur >= 6:
            # "goes on": one long slide across the lane.
            add(t, x, "slide", 0, end=(TS(end_slot), clamp(-x * 0.9 if abs(x) > 0.25 else -0.6 * sgn)), tag="goes-on")
            continue
        if word == "overcast":
            add(t, x * 0.5, "eclipse", 0, tag="overcast")
            continue
        if word == "crash":
            add(t, x, "smash", 1, tag="crash")
            continue
        if word in ("waves", "vines"):
            add(t, x, "curve", 0, tag=word)
            continue
        if word == "daylight":
            add(t, x, "smash", 1, tag="daylight")
            continue
        if word == "sea" and long:
            add(t, x, "slide", 0, end=(TS(end_slot), clamp(-x if abs(x) > 0.3 else 0.65 * sgn)), tag="sea")
            continue
        if word == "sea":
            add(t, x, "curve", 0, tag="sea")
            continue
        if word == "sun" and long:
            add(t, x, "slide", 0, end=(TS(end_slot), 0.8 if x >= 0 else -0.8), tag="sun")
            continue
        if word == "side" and dur >= 4:
            e = max(end_slot, a + 4)
            add(t, x, "slide", 0, end=(TS(e), 0.78 if x >= 0 else -0.78), tag="side")
            continue
        if word == "tethered":
            # A tether of droplets, then the paddle is let go.
            add(t, x, "tap", 0, tag="tether")
            for k in range(a + 2, end_slot, 2):
                f = (k - a) / max(1, end_slot - a)
                add(TS(k), x + (nx - x) * f * 0.8, "chain", 3, tag="tether")
            continue
        if word == "keep" and L == 8:
            add(t, x, "tap", 0, tag="keep")
            for sgn2 in (-1, 1):
                xs2 = x + sgn2 * 0.62
                if abs(xs2) <= LIM:
                    add(t, xs2, "spike", 3, tag="spike")
            continue
        if long:
            ex = x + clamp(nx - x, -0.5, 0.5) * 0.7
            if abs(ex - x) < 0.15:
                ex = x + (0.3 if x <= 0 else -0.3)
            lv = lvl if lvl == 0 else min(lvl, 1)
            if section_at(a)[0] in ("chorus2", "chorus3"):
                # Over drums, expert and ULTRA catch the word and then ride the music under it.
                add(t, x, "slide", lv, end=(TS(end_slot), ex), tag="held", mx=2)
                add(t, x, "tap", max(lv, 3), tag="held-tap")
            else:
                add(t, x, "slide", lv, end=(TS(end_slot), ex), tag="held")
            continue
        add(t, x, "tap", lvl, tag=tag)
        # The syllables of a word that isn't held: hard and up.
        if dur >= 4:
            for k in syllables(a, min(b, nxt - 1)):
                f = k / max(1, nxt - a)
                add(TS(a + k), x + (nx - x) * f, "tap", 2 if k % 2 == 0 else 3, tag="syl")
    prev_end_x = xs[-1]

NOTES.sort(key=lambda n: n["t"])

# =================================================================== piano / synth motif


def other_x(p, m=1.0):
    return m * clamp((p - 69.0) / 18.0 * 0.72, -0.74, 0.74)


def motif(b0, b1, base=0, mirror_every=2, prism_bars=(), chains=True):
    for b in range(b0, b1):
        m = -1 if ((b - b0) // mirror_every) % 2 else 1
        prism_slots = (10, 12, 14) if b in prism_bars and all(st("oth_on", b * 16 + s) > 0.55 for s in (10, 14)) else ()
        if prism_slots:
            for i, s in enumerate(prism_slots):
                add(T(b, s), (-0.5 + 0.5 * i) * m, "prism", base + 1, tag="motif-prism")
        for s in range(16):
            k = b * 16 + s
            on = st("oth_on", k)
            if on < 0.55 or s in prism_slots or (prism_slots and s == 11):
                continue
            t = T(b, s)
            if busy(t, 0.9):
                continue
            x = other_x(st("oth_p", k), m)
            fast = s % 2 == 1 and st("oth_on", k - 1) > 0.55
            kind = "chain" if chains and fast else "tap"
            # Easy gets the motif's two strong offbeats (it never lands on the beat).
            lvl = base if s in (2, 10) and on >= 0.8 else lvl_of(s, on * 1.7, base)
            add(t, x, kind, lvl, tag="motif")
    NOTES.sort(key=lambda n: n["t"])


motif(2, 10, base=0)
# The hook: the intro's motif comes back on the synth, over drums, opened by a comet.
add(T(73, 0), 0.0, "comet", 0, tag="comet")
motif(73, 81, base=0, prism_bars=(73, 76, 78, 79))

# The piano between the lines (expert: strong 8ths; ULTRA: everything).
for name, b0, b1, _, _ in SECTIONS:
    if name in ("intro", "hook", "outro"):
        continue
    for b in range(b0, b1):
        for s in range(16):
            k = b * 16 + s
            on = st("oth_on", k)
            if on < 0.6:
                continue
            t = T(b, s)
            lvl = 3 if (s % 2 == 0 and on >= 0.8) else 4
            if name == "chorus3" and s % 2 == 0 and on >= 0.85:
                lvl = 2
            fast = s % 2 == 1 and st("oth_on", k - 1) > 0.6
            if not free(t, 1.1 if fast else 2.2, lvl):
                continue
            add(t, other_x(st("oth_p", k), 1 if (b // 2) % 2 == 0 else -1), "chain" if fast else "tap", lvl, tag="piano")
    NOTES.sort(key=lambda n: n["t"])

# =================================================================== drums between the lines


def path_x(t, at=4):
    before = [n for n in NOTES if n["t"] < t and n["kind"] not in ("spike",) and seen(n, at)]
    after = [n for n in NOTES if n["t"] > t and n["kind"] not in ("spike",) and seen(n, at)]
    if not before and not after:
        return 0.0
    if not before:
        return after[0]["x"]
    if not after:
        return before[-1].get("end_x", before[-1]["x"])
    a, c = before[-1], after[0]
    k = (t - a.get("end_t", a["t"])) / max(0.01, c["t"] - a.get("end_t", a["t"]))
    return a.get("end_x", a["x"]) + (c["x"] - a.get("end_x", a["x"])) * max(0.0, min(1.0, k))


fill_side = 1
for name, b0, b1, _, drums in SECTIONS:
    if not drums:
        continue
    for b in range(b0, b1):
        for s in range(16):
            k = b * 16 + s
            kick, snare = st("kick", k), st("snare", k)
            if kick < 0.5 and snare < 0.5:
                continue
            t = T(b, s)
            snr = snare >= 0.5 and s % 4 == 0
            lvl = (2 if s % 8 == 4 else 3) if snr else (2 if s % 4 == 0 else 3)
            if not free(t, 1.6 if name in ("hook", "chorus2", "chorus3") else 2.6, lvl):
                continue
            x = path_x(t, lvl) + 0.28 * fill_side
            if abs(x) > 0.8:
                x = path_x(t, lvl) - 0.28 * fill_side
            fill_side = -fill_side
            n = add(t, x, "tap", lvl, tag="snare" if snr else "kick")
            if snr:
                n["ultra_kind"] = "smash"
        NOTES.sort(key=lambda n: n["t"])

# A couple of spikes in the hook (expert and up): stay on the melody.
for b, s in ((77, 4), (80, 4)):
    t = T(b, s)
    x = path_x(t)
    for sg in (-1, 1):
        xs = x + sg * 0.66
        if abs(xs) <= LIM and not any(abs(n["t"] - t) < S16 * 0.5 and abs(n["x"] - xs) < 0.3 for n in NOTES):
            add(t, xs, "spike", 3, tag="spike")

# Hats as chains: the hook on expert, every drum section on ULTRA.


def hat_chains(b0, b1, lvl):
    for b in range(b0, b1):
        for s in range(1, 16, 2):
            t = T(b, s)
            if st("hat", b * 16 + s) < 0.5 or not free(t, 0.9, lvl):
                continue
            NOTES.append({"t": round(t, 4), "x": round(clamp(path_x(t, lvl)), 3), "kind": "chain", "lvl": lvl, "tag": "hat", "max": 4})
        NOTES.sort(key=lambda n: n["t"])


hat_chains(73, 81, 3)
for name, b0, b1, _, drums in SECTIONS:
    if drums and name != "hook":
        hat_chains(b0, b1, 3 if name == "chorus3" else 4)

# =================================================================== the big moments

# Chorus two and three strike in on comets (chorus two also ends the overcast eclipse).
for bar in (57, 114):
    t = T(bar, 0)
    clear(t - S16 * 2.5, t + S16 * 2.5)
    for n in NOTES:
        if n.get("end_t", n["t"]) > t - S16 * 2 and n["t"] < t:
            n["end_t"] = round(t - S16 * 2.5, 4)
            if n["end_t"] - n["t"] < S16 * 3:
                n["kind"] = "tap"
                n.pop("end_t", None)
                n.pop("end_x", None)
    add(t, 0.0, "comet", 0, tag="comet")
NOTES.sort(key=lambda n: n["t"])

# Nothing lands on top of the hook's comet but the comet.
clear(T(72, 15), T(73, 0))
clear(T(73, 0) + 1e-3, T(73, 2))
# The eclipse needs room: no other ball lands in the beat it spawns.
for n in [n for n in NOTES if n["kind"] == "eclipse"]:
    NOTES[:] = [m for m in NOTES if m is n or not (abs(m["t"] - n["t"]) < BEAT * 0.75)]


# The lyric moments win over whatever comes just before them.
KEY_TAGS = {"darling", "every", "goes-on", "overcast", "sea", "sun", "side", "crash", "waves", "vines", "daylight"}


def assign_levels():
    """Keep each difficulty's spacing: a note too close to the previous one on its own
    difficulty moves up a level."""
    NOTES.sort(key=lambda n: n["t"])
    gaps = [BEAT * 0.95, BEAT * 0.48, S16 * 1.9, S16 * 0.95, S16 * 0.95]
    for d in range(5):
        last = None
        for n in NOTES:
            if n["lvl"] > d or n.get("max", 4) < d:
                continue
            if last is not None and n["t"] - last.get("end_t", last["t"]) < gaps[d] - 1e-3 and n["kind"] != "spike":
                if n["kind"] in ("comet", "eclipse") or (n["tag"] in KEY_TAGS and last["tag"] not in KEY_TAGS):
                    last["lvl"] = max(last["lvl"], d + 1)
                    last = n
                    continue
                n["lvl"] = d + 1
                continue
            if n["kind"] != "spike":
                last = n


assign_levels()

# Prism groups keep together: a group is only as easy as its hardest ball (the first one
# stays as a plain tap below that).
groups, cur = [], []
for n in NOTES:
    if n["kind"] == "prism" and cur and n["t"] - cur[-1]["t"] < S16 * 2.5:
        cur.append(n)
    else:
        if len(cur) > 1:
            groups.append(cur)
        cur = [n] if n["kind"] == "prism" else []
if len(cur) > 1:
    groups.append(cur)
for grp in groups:
    top = max(n["lvl"] for n in grp)
    for n in grp[1:]:
        n["lvl"] = top
    if grp[0]["lvl"] < top:
        grp[0]["below_kind"] = (top, "tap")

# ---- Quick flips in the two silent bars (the breath after chorus one, before bridge two).
QUICK = 0.55
FLIPS = []
for q in (T(25, 1), T(88, 10)):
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
        if n["lvl"] > di or n.get("max", 4) < di:
            continue
        n = dict(n)
        if d == "ultra" and n.get("ultra_kind"):
            n["kind"] = n["ultra_kind"]
        if n.get("below_kind") and di < n["below_kind"][0]:
            n["kind"] = n["below_kind"][1]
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
    # A prism left alone is just a tap.
    for i, n in enumerate(tidy):
        if n["kind"] != "prism":
            continue
        near = [m for m in tidy[max(0, i - 1):i + 2] if m is not n and m["kind"] == "prism" and abs(m["t"] - n["t"]) < S16 * 2.5]
        if not near:
            n["kind"] = "tap"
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
        if "end_x" in n:
            # The slide itself must be followable.
            span = max(0.01, n["end_t"] - n["t"])
            room = vmax * span * 0.9
            if abs(n["end_x"] - n["x"]) > room:
                n["end_x"] = round(n["x"] + math.copysign(room, n["end_x"] - n["x"]), 3)
        prev = n
    return fixed


def fix_spikes(notes, d):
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
        f.write(f'  "difficulty": "{d}",\n  "level": {level},\n  "auto": false,\n  "author": "{AUTHOR}",\n')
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

parts = [{"t": round(0.0 if a == 0 else T(a), 4), "end": round(min(T(b), G["duration"]), 4), "section": sec} for _, a, b, sec, _ in SECTIONS]
kicks, snares = [], []
for k in range(NSLOT):
    v = ST["kick"][k]
    if v >= 0.5 and (k == 0 or ST["kick"][k - 1] <= v) and (k + 1 >= NSLOT or ST["kick"][k + 1] <= v):
        if not kicks or TS(k) - kicks[-1][0] > S16 * 1.5:
            kicks.append([round(TS(k), 4), round(min(1.0, v), 3)])
    s = ST["snare"][k]
    if s >= 0.5 and (k == 0 or ST["snare"][k - 1] <= s) and (k + 1 >= NSLOT or ST["snare"][k + 1] <= s):
        snares.append([round(TS(k), 4), round(min(1.0, s), 3)])


def _rows(xs, per=8):
    return ",\n    ".join(", ".join(json.dumps(x) for x in xs[i:i + per]) for i in range(0, len(xs), per))


with open(f"{OUT}/show.json", "w") as f:
    f.write("{\n")
    f.write('  "parts": ' + json.dumps(parts, indent=2).replace("\n", "\n  ") + ",\n")
    f.write('  "cues": [],\n')
    f.write('  "flips": ' + json.dumps(FLIPS) + ",\n")
    f.write('  "kicks": [\n    ' + _rows(kicks) + "\n  ],\n")
    f.write('  "snares": [\n    ' + _rows(snares) + "\n  ]\n")
    f.write("}\n")
print(f"show.json: {len(parts)} parts, {len(kicks)} kicks, {len(snares)} snares")
