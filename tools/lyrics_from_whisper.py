#!/usr/bin/env python3
"""Word-timed lyrics from plain lyrics.txt (with [Section] tags) + whisper.cpp DTW clips.

usage: lyrics_from_whisper.py <song_dir> <clip_dir> name:core_start:core_end ...
Each clip <clip_dir>/<name>.json is whisper-cli -ojf -dtw output for a slice of the song;
only tokens inside its core range are used. Writes <song_dir>/lyrics.words.json
([{t, e, w, l, s}] with s = section) and an .lrc. Repeated blocks (choruses, pre-choruses)
borrow timing from each other where whisper heard nothing. Prints statistics only.
"""
import json
import os
import re
import statistics
import sys

SONG, CLIPS = sys.argv[1], sys.argv[2]
CORES = [(a.split(":")[0], float(a.split(":")[1]), float(a.split(":")[2])) for a in sys.argv[3:]]
DTW_LAG = 0.04


def norm(w):
    return re.sub(r"[^a-z0-9]", "", w.lower())


# ---- lyrics with sections; every [Section] tag starts a new block
lines, sec, blk = [], "intro", -1
for raw in open(f"{SONG}/lyrics.txt", encoding="utf-8"):
    s = raw.strip()
    if not s:
        continue
    m = re.match(r"^\[(.+)\]$", s)
    if m:
        sec = m.group(1).lower().split()[0].replace("-", "")
        blk += 1
        continue
    lines.append({"text": s, "sec": sec, "blk": max(blk, 0), "words": s.split()})
lw = []  # (line, k, norm)
for li, l in enumerate(lines):
    for k, w in enumerate(l["words"]):
        lw.append((li, k, norm(w)))

# ---- whisper words
toks = []
for name, lo, hi in CORES:
    d = json.load(open(f"{CLIPS}/{name}.json"))
    seq, paren = [], False
    for s in d["transcription"]:
        for tk in s["tokens"]:
            txt = tk["text"]
            if txt.startswith("[_") or "♪" in txt or tk.get("t_dtw", -1) < 0:
                continue
            if "(" in txt:
                paren = True
            if paren:
                paren = ")" not in txt
                continue
            seq.append([tk["t_dtw"] / 100.0 - DTW_LAG, txt])
    for i, (t, txt) in enumerate(seq):
        run = sum(1 for j in range(max(0, i - 2), min(len(seq), i + 3)) if abs(seq[j][0] - t) < 1e-6)
        if run < 3 and lo <= t < hi:
            toks.append((t, txt))
toks.sort(key=lambda x: x[0])
hw, cur = [], None
for t, txt in toks:
    if cur is None or txt.startswith(" ") or not re.match(r"[a-z0-9']", txt.strip().lower()[:1] or " "):
        if cur and norm(cur[1]):
            hw.append((cur[0], norm(cur[1])))
        cur = [t, txt.strip()]
    else:
        cur[1] += txt.strip()
if cur and norm(cur[1]):
    hw.append((cur[0], norm(cur[1])))


def sim(a, b):
    if a == b:
        return 3.0
    if not a or not b:
        return -1.0
    k = 0
    while k < min(len(a), len(b)) and a[k] == b[k]:
        k += 1
    return 1.0 if k / max(len(a), len(b)) >= 0.6 or ((a in b or b in a) and min(len(a), len(b)) >= 3) else -1.0


# ---- global alignment
n, m = len(lw), len(hw)
GAP = -0.6
S = [[0.0] * (m + 1) for _ in range(n + 1)]
B = [[0] * (m + 1) for _ in range(n + 1)]
for i in range(1, n + 1):
    S[i][0], B[i][0] = S[i - 1][0] + GAP, 1
for j in range(1, m + 1):
    S[0][j], B[0][j] = S[0][j - 1] + GAP * 0.5, 2
for i in range(1, n + 1):
    a = lw[i - 1][2]
    for j in range(1, m + 1):
        diag = S[i - 1][j - 1] + sim(a, hw[j - 1][1])
        # words of one line are sung close together: a long jump inside a line is suspect
        if i > 1 and j > 1 and lw[i - 2][0] == lw[i - 1][0] and hw[j - 1][0] - hw[j - 2][0] > 2.5:
            diag -= 5.0
        best, arg = diag, 0
        if S[i - 1][j] + GAP > best:
            best, arg = S[i - 1][j] + GAP, 1
        if S[i][j - 1] + GAP * 0.5 > best:  # extra whisper words are cheap
            best, arg = S[i][j - 1] + GAP * 0.5, 2
        S[i][j], B[i][j] = best, arg
T = [None] * n
i, j = n, m
while i > 0 and j > 0:
    if B[i][j] == 0:
        if sim(lw[i - 1][2], hw[j - 1][1]) > 0:
            T[i - 1] = hw[j - 1][0]
        i, j = i - 1, j - 1
    elif B[i][j] == 1:
        i -= 1
    else:
        j -= 1
matched = sum(t is not None for t in T)

# ---- repeated blocks lend timing: same section name + same text
idx = {}  # (line) -> list of word indices
for wi, (li, k, _) in enumerate(lw):
    idx.setdefault(li, []).append(wi)
blocks = {}
for li, l in enumerate(lines):
    blocks.setdefault(l["blk"], []).append(li)
borrowed = 0
for b, lis in blocks.items():
    for b2, lis2 in blocks.items():
        if b2 == b or lines[lis[0]]["sec"] != lines[lis2[0]]["sec"]:
            continue
        pairs = []  # word pairs with the same text position
        for la, lb in zip(lis, lis2):
            if norm(lines[la]["text"]) != norm(lines[lb]["text"]):
                continue
            for wa, wb in zip(idx[la], idx[lb]):
                if T[wa] is not None and T[wb] is not None:
                    pairs.append(T[wa] - T[wb])
        if len(pairs) < 3:
            continue
        off = statistics.median(pairs)
        for la, lb in zip(lis, lis2):
            if norm(lines[la]["text"]) != norm(lines[lb]["text"]):
                continue
            for wa, wb in zip(idx[la], idx[lb]):
                if T[wa] is None and T[wb] is not None:
                    T[wa] = T[wb] + off
                    borrowed += 1

# ---- fill the rest by syllables between known neighbours
def syl(w):
    return max(1, len(re.findall(r"[aeiouy]+", w.lower())))


known = [k for k in range(n) if T[k] is not None]
for k in range(n):
    if T[k] is not None:
        continue
    p = max([q for q in known if q < k], default=None)
    nx = min([q for q in known if q > k], default=None)
    if p is None and nx is None:
        continue
    if p is None:
        T[k] = T[nx] - 0.3 * (nx - k)
        continue
    if nx is None:
        T[k] = T[p] + 0.3 * (k - p)
        continue
    if lines[lw[k][0]]["text"].startswith("("):
        # backing-vocal echoes: spread evenly through the gap
        T[k] = T[p] + (T[nx] - T[p]) * (k - p) / (nx - p + 0.6)
        continue
    wsum = sum(syl(lw[q][2]) for q in range(p, nx))
    before = sum(syl(lw[q][2]) for q in range(p, k))
    span = T[nx] - T[p]
    # never stretch a run slower than 0.5 s per syllable: hug the next known word instead
    if span > wsum * 0.5:
        T[k] = T[nx] - (wsum - before) * 0.32
    else:
        T[k] = T[p] + span * before / wsum
# keep word order strictly increasing
for k in range(1, n):
    if T[k] <= T[k - 1] + 0.05:
        T[k] = T[k - 1] + 0.05

out = []
for k, (li, wk, _) in enumerate(lw):
    nxt = T[k + 1] if k + 1 < n and lw[k + 1][0] == li else T[k] + 0.6
    out.append({"t": round(T[k], 3), "e": round(min(nxt, T[k] + 1.2), 3), "w": lines[li]["words"][wk], "l": li, "s": lines[li]["sec"]})
json.dump(out, open(f"{SONG}/lyrics.words.json", "w"), indent=1)

meta = json.load(open(f"{SONG}/song.json"))


def stamp(t):
    t = max(0.0, t)
    return f"[{int(t // 60):02d}:{t % 60:05.2f}]"


rows = []
for li, l in enumerate(lines):
    ws = [o for o in out if o["l"] == li]
    rows.append(stamp(ws[0]["t"] - 0.05) + l["text"])
    nxt = next((o["t"] for o in out if o["l"] == li + 1), None)
    if nxt is None or nxt - ws[-1]["e"] > 1.6:
        rows.append(stamp(ws[-1]["e"] + 0.6))
for f in os.listdir(SONG):
    if f.endswith(".lrc"):
        os.remove(f"{SONG}/{f}")
open(f"{SONG}/{meta['artist']} - {meta['title']}.lrc", "w", encoding="utf-8").write("\n".join(rows) + "\n")
print(f"lines {len(lines)}  words {n}  whisper words {m}  matched {matched} ({100 * matched / n:.0f}%)  borrowed {borrowed}")
matched_line = {}
for k, (li, _, _) in enumerate(lw):
    matched_line.setdefault(li, [0, 0])
    matched_line[li][1] += 1
for li, l in enumerate(lines):
    ws = [o for o in out if o["l"] == li]
    print(f"  {li:2d} {l['sec']:<7} blk {l['blk']}  {ws[0]['t']:7.2f} - {ws[-1]['e']:7.2f}  {len(ws):2d} words")
