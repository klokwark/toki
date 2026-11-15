#!/usr/bin/env python3
"""She Likes a Boy: rebuild word timing from whisper DTW clips + the chorus rhythm grid.

usage: slab_timing.py <song_dir> <clip_dir>
<clip_dir> holds whisper.cpp -ojf -dtw outputs c1..c6.json (clips of the full mix).

* verses: DTW token times (whisper's own segment times drift), aligned with align_lyrics.py
* choruses: every chorus sings the same rhythm on the 16th grid ("she likes a BOY" on the
  eighths, BOY on beats 1 and 3); choruses B/C/D are copies of the same audio 64/80 beats on.
* the LRC's first four lines (a chorus at 0-8 s) and the "Mm, boy" ad-libs are not sung in
  this version and are dropped; the original LRC is kept as <name>.lrc.orig.
* smash flags: every chorus/outro "boy"; chorus 1 doubles some with a second smash one beat on.
Prints statistics only.
"""
import glob
import json
import os
import re
import subprocess
import sys

SONG, CLIPS = sys.argv[1], sys.argv[2]
HERE = os.path.dirname(os.path.abspath(__file__))
BPM, OFF = 106.0, 0.1078
S16 = 60.0 / BPM / 4
DTW_LAG = 0.04  # DTW token times sit ~40 ms after the sung onset


def grid(bar, k):
    return OFF + (bar * 16 + k) * S16


# ---- 1. merge DTW clips into a whisper-like word list (core range per clip, no collapsed runs)
CORE = {"c1": (5.5, 26.3), "c2": (26.3, 45.5), "c3": (45.5, 54.5), "c4": (62.8, 90.0), "c6": (106.0, 129.2)}
segs = []
for name, (lo, hi) in CORE.items():
    d = json.load(open(f"{CLIPS}/{name}.json"))
    toks = []
    for s in d["transcription"]:
        for tk in s["tokens"]:
            txt = tk["text"]
            if txt.startswith("[_") or "♪" in txt or tk.get("t_dtw", -1) < 0:
                continue
            toks.append([tk["t_dtw"] / 100.0 - DTW_LAG, txt])
    # whisper collapses the tail of a clip onto one timestamp: drop runs of 3+ equal times
    keep = []
    for i, (t, txt) in enumerate(toks):
        run = sum(1 for j in range(max(0, i - 2), min(len(toks), i + 3)) if abs(toks[j][0] - t) < 1e-6)
        if run < 3 and lo <= t < hi:
            keep.append((t, txt))
    for i, (t, txt) in enumerate(keep):
        nxt = keep[i + 1][0] if i + 1 < len(keep) else t + 0.4
        segs.append({"text": txt, "offsets": {"from": int(t * 1000), "to": int(min(nxt, t + 0.8) * 1000)}})
tmp = f"{CLIPS}/merged_dtw.json"
json.dump({"transcription": segs}, open(tmp, "w"))

# ---- 2. align to the ORIGINAL lrc (restore it first if we rewrote it before)
lrc = sorted(glob.glob(SONG + "/*.lrc"))[0]
orig = lrc + ".orig"
if not os.path.exists(orig):
    os.rename(lrc, orig)
os.makedirs(f"{CLIPS}/orig_song", exist_ok=True)
for f in glob.glob(f"{CLIPS}/orig_song/*"):
    os.remove(f)
os.symlink(os.path.abspath(orig), f"{CLIPS}/orig_song/orig.lrc")
subprocess.run([sys.executable, f"{HERE}/align_lyrics.py", f"{CLIPS}/orig_song", tmp], check=True)
words = json.load(open(f"{CLIPS}/orig_song/lyrics.words.json"))

# original LRC lines (same parsing as the game / align_lyrics)
raw = []
for line in open(orig, encoding="utf-8", errors="replace").read().splitlines():
    rest, stamps = line.strip(), []
    while rest.startswith("["):
        e = rest.find("]")
        if e < 0:
            break
        tag, rest = rest[1:e], rest[e + 1:].lstrip()
        if ":" in tag:
            m, s = tag.split(":", 1)
            try:
                stamps.append(float(m) * 60 + float(s))
            except ValueError:
                pass
    for t in stamps:
        raw.append((t, rest))
raw.sort(key=lambda r: r[0])
lines = [text for t, text in raw if text.strip()]
by_line = {}
for w in words:
    by_line.setdefault(w["l"], []).append(w)


def has_boy(w):
    return re.sub(r"[^a-z]", "", w.lower()) == "boy"


# ---- 3. chorus template (chorus-relative 16ths per line, by word position)
TEMPLATE = [[2, 4, 6, 8, 10, 12, 14, 16], [18, 20, 22, 24, 26, 28, 30, 32],
            [33, 34, 36, 38, 40, 42, 44, 46, 48], [50, 52, 54, 56, 58, 60, 62, 64]]
CHORUSES = {14: 20, 18: 24, 33: 40, 37: 44}  # first lrc line -> start bar
DOUBLE = {16, 32, 40, 48}  # chorus 1: boys the second smash follows one beat later
smash_at = {}
for first, bar in CHORUSES.items():
    for li in range(4):
        ws = by_line[first + li]
        tpl = TEMPLATE[li]
        assert len(ws) <= len(tpl), (first + li, len(ws))
        for k, w in enumerate(ws):
            w["t"] = round(grid(bar, tpl[k]), 3)
            w["e"] = round(grid(bar, tpl[k + 1]) if k + 1 < len(ws) else grid(bar, tpl[k] + 3), 3)
            if has_boy(w["w"]):
                w["smash"] = 1
                if first == 14 and tpl[k] in DOUBLE:
                    smash_at[(first, tpl[k] + 4)] = True
        for k, w in enumerate(ws):
            if (first, tpl[k]) in smash_at:
                w["smash"] = 1  # the beat after a doubled boy
# outro "I'm not a boy" (boy on bar 52 beat 1) and the last line
for k, w in enumerate(by_line[42]):
    w["t"] = round(grid(51, 10 + 2 * k), 3)
    w["e"] = round(grid(51, 12 + 2 * k), 3)
    if has_boy(w["w"]):
        w["smash"] = 1
        w["e"] = round(w["t"] + 0.45, 3)
for k, t in enumerate([126.28, 126.40, 126.66]):
    by_line[44][k]["t"], by_line[44][k]["e"] = t, round(t + (0.12 if k < 2 else 0.5), 3)

# ---- 4. drop lines not sung in this version, write the new lrc + words
DROP = {0, 1, 2, 3, 41, 43}
out_lines, out_words = [], []
for li, text in enumerate(lines):
    if li in DROP:
        continue
    ws = by_line[li]
    nl = len(out_lines)
    out_lines.append((ws[0]["t"], ws[-1]["e"], text))
    for w in ws:
        o = {"t": w["t"], "e": w["e"], "w": w["w"], "l": nl}
        if w.get("smash"):
            o["smash"] = 1
        out_words.append(o)


def stamp(t):
    t = max(0.0, t)
    return f"[{int(t // 60):02d}:{t % 60:05.2f}]"


rows = []
for i, (t0, t1, text) in enumerate(out_lines):
    rows.append(stamp(t0 - 0.06) + text)
    nxt = out_lines[i + 1][0] if i + 1 < len(out_lines) else t1 + 3.0
    if nxt - t1 > 1.6:
        rows.append(stamp(t1 + 0.7))  # line ends before a long gap
open(lrc, "w", encoding="utf-8").write("\n".join(rows) + "\n")
json.dump(out_words, open(SONG + "/lyrics.words.json", "w"), indent=1)
print(f"lines {len(out_lines)} (dropped {len(DROP)})  words {len(out_words)}  smash {sum(1 for w in out_words if w.get('smash'))}")
