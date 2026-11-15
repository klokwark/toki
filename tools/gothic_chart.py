#!/usr/bin/env python3
"""Chart a song from its sung words using every ball type, guided by the lyric sections
(lyrics.words.json with "s" = verse / prechorus / chorus / break, from lyrics_from_whisper.py).

  comet    first word of every chorus (the drop)
  smash    each "... like THAT" that closes a hook phrase, and the pre-chorus questions
  chain    "that, that, that" runs and the (echoed) backing vocals
  prism    "such a killer" in each pre-chorus (one ball splits into three)
  eclipse  the bare "Like that" of the break: the nave goes dark
  curve    the wicked words in the verses (devil, lies, bitter, drug, ...)
  slide    held words
  spike    a few dodge balls in the instrumental fills
  tap      every other sung word, plus kick fills between the vocals

usage: gothic_chart.py <grid.json> <song_dir> [difficulty=normal]
"""
import json
import math
import re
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
CURVY = {"wicked", "devil", "devils", "lies", "pray", "sign", "bitter", "drug", "falling", "rabbit", "hole", "deny", "smile"}


def clean(w):
    return re.sub(r"[^a-z]", "", w.lower())


def g(t, col):
    k = int(round((t - OFF) / S16))
    return GRID[k][col] if 0 <= k < len(GRID) else 0.0


def snap(t):
    k = round((t - OFF) / S16)
    ts = OFF + k * S16
    return ts if abs(ts - t) <= 0.07 else t


def clamp(v):
    return max(-LIM, min(LIM, v))


lines = {}
for w in words:
    lines.setdefault(w["l"], []).append(w)
keys = sorted(lines)

# ---- one note per sung word, kind from its role in the song
notes = []
prev_sec = None
for li in keys:
    ws = lines[li]
    sec = ws[0].get("s", "verse")
    joined = " ".join(clean(w["w"]) for w in ws)
    hook = "like that" in joined or "like it" in joined
    chorus_start = sec == "chorus" and prev_sec != "chorus"
    prev_sec = sec
    paren = False
    for k, w in enumerate(ws):
        if w["w"].startswith("("):
            paren = True
        c = clean(w["w"])
        prev_c = clean(ws[k - 1]["w"]) if k > 0 else ""
        closing = w["w"].rstrip().endswith((",", "?", ")", "—")) or k == len(ws) - 1
        kind = "tap"
        if chorus_start and k == 0:
            kind = "comet"
        elif paren or (c == "that" and prev_c == "that"):
            kind = "chain"
        elif hook and c == "that" and closing and not paren:
            kind = "smash"
        elif sec == "prechorus" and k == len(ws) - 1 and w["w"].endswith("?"):
            kind = "smash"
        elif sec == "prechorus" and "killer" in joined and c in ("such", "a", "killer") and k >= 2 and clean(ws[k - 1]["w"]) != "killer":
            kind = "prism"
        elif sec == "break" and not paren and k == 0 and "like" == c:
            kind = "eclipse"
        elif sec in ("verse", "prechorus") and c in CURVY:
            kind = "curve"
        if w["w"].endswith(")"):
            paren = False
        t = snap(w["t"])
        n = {"t": round(t, 4), "x": 0.0, "kind": kind, "_l": li, "_k": k, "_n": len(ws), "_hook": hook, "_dur": w["e"] - w["t"]}
        special = kind in ("comet", "smash", "eclipse", "prism")
        if notes and t - notes[-1]["t"] < (MIN_GAP if kind != "chain" else MIN_GAP * 0.7):
            if not special or notes[-1]["kind"] in ("comet", "smash", "eclipse", "prism"):
                continue
            notes.pop()  # a special ball is never thinned out
        if kind == "tap" and w["e"] - w["t"] > 0.7 and DIFF != "easy":
            n["kind"] = "slide"
            n["end_t"] = round(w["t"] + min(w["e"] - w["t"], 1.4) * 0.85, 4)
        notes.append(n)

# rule: every eclipse ("black hole") is ended by a comet — the next one must exist
for i, n in enumerate(notes):
    if n["kind"] == "eclipse" and not any(m["kind"] == "comet" and m["t"] > n["t"] for m in notes[i + 1:]):
        nxt = next((m for m in notes[i + 1:] if m["kind"] == "tap" and m["t"] - n["t"] > BEAT * 8), None)
        if nxt:
            nxt["kind"] = "comet"

# a prism group must be 2-3 balls in a row: drop strays
for i, n in enumerate(notes):
    if n["kind"] == "prism":
        nb = sum(1 for j in (i - 1, i + 1) if 0 <= j < len(notes) and notes[j]["kind"] == "prism")
        if nb == 0:
            n["kind"] = "tap"

# ---- what the balls follow, section by section (normal and up): the lyrics, the beat or
# the instruments. Special balls (comet, smash, eclipse, prism, echo chains) always stay.
SPECIAL = ("comet", "smash", "eclipse", "prism", "chain")
line_span = {}
for li in keys:
    ws = lines[li]
    line_span[li] = (ws[0]["t"] - 0.15, ws[-1]["e"] + 0.1, ws[0].get("s", "verse"))
blocks = []  # [sec, [line ids]]
for li in keys:
    sec = line_span[li][2]
    if blocks and blocks[-1][0] == sec and line_span[li][0] - line_span[blocks[-1][1][-1]][1] < 2.5:
        blocks[-1][1].append(li)
    else:
        blocks.append([sec, [li]])
PLAN = {("verse", 0): "lyrics", ("verse", 1): "inst", ("prechorus", 0): "beat", ("prechorus", 1): "lyrics",
        ("chorus", 0): "lyrics", ("chorus", 1): "alt", ("chorus", 2): "lyrics+beat", ("break", 0): "lyrics"}
windows = []  # (t0, t1, source)
count = {}
for sec, lis in blocks:
    n = count.get(sec, 0)
    count[sec] = n + 1
    src = PLAN.get((sec, n), "lyrics") if DIFF != "easy" else "lyrics"
    for k, li in enumerate(lis):
        s_ = src
        if src == "alt":
            s_ = "lyrics" if k % 2 == 0 else "beat"
        windows.append((line_span[li][0], line_span[li][1], s_))
# gaps between sung parts follow the instruments
end = OFF + len(GRID) * S16
filled = []
cursor = OFF
for w0, w1, s_ in windows:
    if w0 - cursor > 1.2:
        filled.append((cursor + 0.2, w0 - 0.2, "inst"))
    filled.append((w0, w1, s_))
    cursor = max(cursor, w1)
if end - cursor > 1.2:
    filled.append((cursor + 0.2, end - 1.0, "inst"))
windows = filled


def src_at(t):
    for w0, w1, s_ in windows:
        if w0 <= t < w1:
            return s_
    return "inst"


step_min = {"easy": BEAT * 2, "normal": BEAT, "hard": BEAT * 0.5, "expert": BEAT * 0.5}[DIFF]
gen = []
pend = 1
for w0, w1, s_ in windows:
    if s_ == "lyrics":
        continue
    t = OFF + math.ceil((w0 - OFF) / S16) * S16
    last = -9.0
    kicks = 0
    while t < w1:
        dt_ok = t - last >= step_min - 1e-6
        if s_ in ("beat", "lyrics+beat"):
            kick = g(t, 1) >= 0.5
            snare = g(t, 2) >= 0.62 and g(t, 1) < 0.3
            on8 = abs(((t - OFF) / (BEAT / 2)) - round((t - OFF) / (BEAT / 2))) < 0.05
            if dt_ok and on8 and (kick or snare):
                if s_ == "lyrics+beat" and any(abs(w["t"] - t) < BEAT * 1.2 for w in words):
                    t += S16
                    continue
                # pendulum: kicks swing side to side, snares crack wide on the far side
                if kick:
                    pend = -pend
                    x = pend * 0.42
                else:
                    x = -pend * 0.72
                kicks += 1
                gen.append({"t": round(t, 4), "x": x, "kind": "tap", "_l": -1, "_k": 0, "_n": 1, "_hook": False, "_dur": 0.0, "_src": "beat"})
                last = t
        else:  # instruments: the melody line draws the path
            onset = g(t, 5) >= 0.45 and g(t, 7) > 0.15
            if dt_ok and onset:
                x = max(-0.75, min(0.75, (g(t, 6) - 0.5) * 1.6))
                gen.append({"t": round(t, 4), "x": round(x, 3), "kind": "tap", "_l": -1, "_k": 0, "_n": 1, "_hook": False, "_dur": 0.0, "_src": "inst"})
                last = t
        t += S16
# held synth notes become slides toward the next note
for a_, b_ in zip(gen, gen[1:]):
    if a_["_src"] == "inst" and b_["_src"] == "inst" and b_["t"] - a_["t"] >= BEAT * 2.5 and DIFF != "easy":
        held = all(g(a_["t"] + k * S16, 7) > 0.25 for k in range(1, 6))
        if held:
            a_["kind"] = "slide"
            a_["end_t"] = round(b_["t"] - BEAT * 0.75, 4)
            a_["end_x"] = b_["x"]
# lyric taps only where the lyrics lead
notes = [n for n in notes if n["kind"] in SPECIAL or src_at(n["t"]) in ("lyrics", "lyrics+beat")]
notes = sorted(notes + gen, key=lambda n: n["t"])
dedup = []
for n in notes:
    if dedup and n["t"] - dedup[-1].get("end_t", dedup[-1]["t"]) < MIN_GAP * (0.7 if n["kind"] == "chain" else 1.0):
        if n["kind"] in ("tap", "chain", "curve") or dedup[-1]["kind"] in ("comet", "smash", "eclipse", "prism"):
            continue
        dedup.pop()
    dedup.append(n)
notes = dedup

# ---- positions: melody contour + zigzag; hooks sweep; smashes go wide
prev = 0.0
side = 1
for i, n in enumerate(notes):
    p = (sum(g(n["t"] + d * S16, 6) for d in range(2)) / 2.0 - 0.5) * 1.3
    if n.get("_src") in ("beat", "inst"):
        prev = n["x"]
        continue
    if n["kind"] == "smash":
        side = -side
        x = side * 0.62
    elif n["_hook"]:
        f = n["_k"] / max(1, n["_n"] - 1)
        x = (1 if n["_l"] % 2 else -1) * (-0.55 + 1.1 * f)
    else:
        zig = 0.3 if i % 2 == 0 else -0.3
        x = 0.6 * p + zig
    if abs(x - prev) < 0.14:
        x += 0.22 if x < 0.4 else -0.22
    n["x"] = round(clamp(x), 3)
    if n["kind"] == "slide":
        n["end_x"] = round(clamp(-n["x"] * 0.8), 3)
    prev = n["x"]

# chains glide between their neighbours
i = 0
while i < len(notes):
    if notes[i]["kind"] != "chain":
        i += 1
        continue
    j = i
    while j < len(notes) and notes[j]["kind"] == "chain":
        j += 1
    x0 = notes[i - 1]["x"] if i > 0 else 0.0
    x1 = notes[j]["x"] if j < len(notes) else -x0
    bow = 0.3 if x0 < x1 else -0.3
    for k in range(i, j):
        f = (k - i + 1) / (j - i + 1)
        notes[k]["x"] = round(clamp(x0 + (x1 - x0) * f + bow * math.sin(math.pi * f)), 3)
    i = j

# prism shards fan out sideways
i = 0
while i < len(notes):
    if notes[i]["kind"] != "prism":
        i += 1
        continue
    j = i
    while j < len(notes) and notes[j]["kind"] == "prism":
        j += 1
    d = -1 if notes[i]["x"] > 0 else 1
    for k in range(i + 1, j):
        notes[k]["x"] = round(clamp(notes[k - 1]["x"] + d * 0.42), 3)
    i = j

# ---- reach (keyboard-playable)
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

# ---- spikes: in the fills, opposite the path the paddle is taking
if DIFF != "easy":
    every = BEAT * 4 * (6 if DIFF == "normal" else 3)
    last = -100.0
    spikes = []
    for a, b in zip(notes, notes[1:]):
        if a.get("_src") not in ("beat", "inst") or b["t"] - a["t"] < BEAT * 1.8 or a["kind"] == "slide":
            continue
        t = a["t"] + (b["t"] - a["t"]) / 2
        if t - last < every:
            continue
        path = (a["x"] + b["x"]) / 2
        x = -0.7 if path > 0 else 0.7
        if abs(x - path) < HALF * 2.6:
            continue
        spikes.append({"t": round(t, 4), "x": x, "kind": "spike"})
        last = t
    notes = sorted(notes + spikes, key=lambda n: n["t"])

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
