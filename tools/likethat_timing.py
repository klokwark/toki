#!/usr/bin/env python3
"""Like That (loveshy): finish the word timing after tools/lyrics_from_whisper.py.

The three choruses are the same 32 bars apart (43.9 s). Chorus 2 is the best heard, so it is
the template: chorus 1 = template - 43.9 s, chorus 3 = template + 43.9 s. The echoed
"(that, that, that, that)" backing vocals sit on the beat two bars after the call; the
break's lines hang around the "Like that" whisper heard at 112.5 s. Rewrites
lyrics.words.json and the .lrc. Prints statistics only.
"""
import json
import os
import sys

SONG = sys.argv[1]
BPM, OFF = 175.0, 0.1802
BEAT = 60.0 / BPM
BAR = BEAT * 4
SHIFT = 43.9
words = json.load(open(f"{SONG}/lyrics.words.json"))
by = {}
for w in words:
    by.setdefault(w["l"], []).append(w)


def beat_snap(t):
    k = round((t - OFF) / BEAT)
    return OFF + k * BEAT


def place(line, times):
    ws = by[line]
    assert len(times) == len(ws), (line, len(times), len(ws))
    for w, t in zip(ws, times):
        w["t"] = round(t, 3)


def echo(start):
    s = beat_snap(start)
    return [s + k * BEAT for k in range(4)]


# chorus 2 (lines 21-26) is the template; 21-24 are already well heard
first_that = next(w["t"] for w in by[24] if w["w"].lower().startswith("that"))
cause25 = [94.80, 95.20, 95.50, 95.74, 96.00, 96.30]
cause26 = [100.36, 100.66, 100.96, 101.26, 101.50, 101.80]
place(25, echo(first_that + 2 * BAR) + cause25)
place(26, echo(cause25[-1] + BAR) + cause26)
template = {k: [w["t"] for w in by[k]] for k in range(21, 27)}
# chorus 1: lines 7-11 (+ line 12 = only the echo); chorus 3: lines 30-35
for k in range(21, 26):
    place(k - 14, [t - SHIFT for t in template[k]])
place(12, [t - SHIFT for t in template[26][:4]])
for k in range(21, 27):
    place(k + 9, [t + SHIFT for t in template[k]])
# break: "('Cause I like it—)" / "Like that" (heard at 112.46) / "(Like that)"
lt = beat_snap(112.46)
place(27, [lt - BAR + k * BEAT * 0.5 for k in range(4)])
place(28, [lt, lt + BEAT])
place(29, [lt + BAR, lt + BAR + BEAT])

# ends: next word in the line, held a little at the end
for k, ws in by.items():
    for i, w in enumerate(ws):
        w["e"] = round(ws[i + 1]["t"] if i + 1 < len(ws) else w["t"] + 0.55, 3)
out = [w for k in sorted(by) for w in by[k]]
for a, b in zip(out, out[1:]):
    assert b["t"] > a["t"], (a["l"], b["l"], a["t"], b["t"])
json.dump(out, open(f"{SONG}/lyrics.words.json", "w"), indent=1)

# .lrc from the same timing
text = [l.strip() for l in open(f"{SONG}/lyrics.txt", encoding="utf-8") if l.strip() and not l.strip().startswith("[")]


def stamp(t):
    return f"[{int(max(0, t) // 60):02d}:{max(0, t) % 60:05.2f}]"


rows = []
keys = sorted(by)
for i, k in enumerate(keys):
    rows.append(stamp(by[k][0]["t"] - 0.05) + text[k])
    nxt = by[keys[i + 1]][0]["t"] if i + 1 < len(keys) else 1e9
    if nxt - by[k][-1]["e"] > 1.6:
        rows.append(stamp(by[k][-1]["e"] + 0.6))
meta = json.load(open(f"{SONG}/song.json"))
for f in os.listdir(SONG):
    if f.endswith(".lrc"):
        os.remove(f"{SONG}/{f}")
open(f"{SONG}/{meta['artist']} - {meta['title']}.lrc", "w", encoding="utf-8").write("\n".join(rows) + "\n")
for k in keys:
    print(f"  {k:2d} {by[k][0]['s']:<9} {by[k][0]['t']:7.2f} - {by[k][-1]['e']:7.2f}")
