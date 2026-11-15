#!/usr/bin/env python3
"""Word-level lyric timing: align whisper.cpp word timestamps to a song's .lrc lines.

usage: align_lyrics.py <song_dir> <whisper.json>
Writes <song_dir>/lyrics.words.json: [{"t": start, "e": end, "w": word, "l": line_index}]
(line_index counts the non-empty .lrc lines in time order, like the in-game visualizer).
Only statistics are printed.
"""
import glob
import json
import re
import sys

song_dir, wjson = sys.argv[1], sys.argv[2]
lrc_path = sorted(glob.glob(song_dir + "/*.lrc"))[0]

# ---- lyric lines (same parsing as the game)
raw = []
for line in open(lrc_path, encoding="utf-8", errors="replace").read().splitlines():
    rest = line.strip()
    stamps = []
    while rest.startswith("["):
        end = rest.find("]")
        if end < 0:
            break
        tag = rest[1:end]
        rest = rest[end + 1:].lstrip()
        if ":" in tag:
            m, sec = tag.split(":", 1)
            try:
                stamps.append(float(m) * 60 + float(sec))
            except ValueError:
                pass
    for t in stamps:
        raw.append((t, rest))
raw.sort(key=lambda r: r[0])
lines = []
for i, (t, text) in enumerate(raw):
    nxt = raw[i + 1][0] if i + 1 < len(raw) else t + 5.0
    if text.strip():
        lines.append({"t": t, "end": nxt, "words": text.split()})


def norm(w):
    return re.sub(r"[^a-z0-9]", "", w.lower())


lyr = []  # (line, word, norm)
for li, l in enumerate(lines):
    for w in l["words"]:
        lyr.append((li, w, norm(w)))

# ---- whisper words
d = json.load(open(wjson))
hw = []
# whisper.cpp with -ml 1 emits sub-word tokens; a token starting with a space starts a new word.
cur = None
for seg in d.get("transcription", []):
    raw_txt = seg.get("text", "")
    txt = raw_txt.strip()
    if not txt or txt.startswith("[") or txt.startswith("("):
        cur = None
        continue
    t0, t1 = seg["offsets"]["from"] / 1000.0, seg["offsets"]["to"] / 1000.0
    if cur is None or raw_txt.startswith(" ") or not re.match(r"[a-z0-9']", txt.lower()):
        if cur and norm(cur[2]):
            hw.append((cur[0], cur[1], norm(cur[2])))
        cur = [t0, t1, txt]
    else:
        cur[1] = t1
        cur[2] += txt
if cur and norm(cur[2]):
    hw.append((cur[0], cur[1], norm(cur[2])))


def sim(a, b):
    if a == b:
        return 3.0
    if not a or not b:
        return -1.0
    # cheap similarity: common prefix / length
    k = 0
    while k < min(len(a), len(b)) and a[k] == b[k]:
        k += 1
    r = k / max(len(a), len(b))
    return 1.0 if r >= 0.6 or (a in b or b in a) and min(len(a), len(b)) >= 3 else -1.0


# ---- global alignment (Needleman-Wunsch) with a time window per line
n, m = len(lyr), len(hw)
GAP = -0.6
score = [[0.0] * (m + 1) for _ in range(n + 1)]
back = [[0] * (m + 1) for _ in range(n + 1)]
for i in range(1, n + 1):
    score[i][0] = score[i - 1][0] + GAP
    back[i][0] = 1
for j in range(1, m + 1):
    score[0][j] = score[0][j - 1] + GAP
    back[0][j] = 2
for i in range(1, n + 1):
    li, _, a = lyr[i - 1]
    lo, hi = lines[li]["t"] - 1.5, lines[li]["end"] + 1.5
    for j in range(1, m + 1):
        t0, _, b = hw[j - 1]
        s = sim(a, b) if lo <= t0 <= hi else -2.0
        best, arg = score[i - 1][j - 1] + s, 0
        if score[i - 1][j] + GAP > best:
            best, arg = score[i - 1][j] + GAP, 1
        if score[i][j - 1] + GAP > best:
            best, arg = score[i][j - 1] + GAP, 2
        score[i][j] = best
        back[i][j] = arg
match = [None] * n
i, j = n, m
while i > 0 and j > 0:
    a = back[i][j]
    if a == 0:
        li, _, x = lyr[i - 1]
        t0, t1, y = hw[j - 1]
        lo, hi = lines[li]["t"] - 1.5, lines[li]["end"] + 1.5
        if sim(x, y) > 0 and lo <= t0 <= hi:
            match[i - 1] = (t0, t1)
        i, j = i - 1, j - 1
    elif a == 1:
        i -= 1
    else:
        j -= 1

# ---- fill unmatched words inside their line
out = []
for li, l in enumerate(lines):
    idx = [k for k in range(n) if lyr[k][0] == li]
    times = [match[k] for k in idx]
    for p, k in enumerate(idx):
        if times[p] is not None:
            continue
        prev = next((times[q] for q in range(p - 1, -1, -1) if times[q] is not None), None)
        nxt = next(((q, times[q]) for q in range(p + 1, len(idx)) if times[q] is not None), None)
        start = prev[1] if prev else l["t"]
        stop = nxt[1][0] if nxt else min(l["end"], start + 0.45 * (len(idx) - p))
        gap_n = (nxt[0] - p) if nxt else (len(idx) - p)
        step = max(0.08, (stop - start) / max(1, gap_n))
        times[p] = (start, start + step)
    prev_t = l["t"] - 0.6
    for p, k in enumerate(idx):
        t0, t1 = times[p]
        t0 = max(t0, prev_t + 0.03)
        t1 = max(t1, t0 + 0.08)
        prev_t = t0
        out.append({"t": round(t0, 3), "e": round(t1, 3), "w": lyr[k][1], "l": li})

json.dump(out, open(song_dir + "/lyrics.words.json", "w"), indent=1)
matched = sum(1 for x in match if x is not None)
print(f"lines {len(lines)}  words {n}  whisper words {m}  matched {matched} ({100 * matched / max(1, n):.0f}%)")
