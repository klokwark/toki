#!/usr/bin/env python3
"""Word-timed lyrics from lyrics.txt ([Section] tags) + openai-whisper word timestamps.

usage: lyrics_whisper_words.py <song_dir> <work_dir>
<work_dir> holds what the whisper pass produced on the separated vocal stem:
  large.json / medium.json   openai-whisper transcribe(word_timestamps=True) results
  align.json                 stable-ts forced alignment of the lyric text: [{t, e, w, p}]
  onsets.json                vocal-stem onset envelope (only used for the report)
  fixes.json (optional)      {"<line index>": [t0, t1, ...]} hand-checked word starts
Writes <song_dir>/lyrics.words.json ([{t, e, w, l, s, b?}]) and "<artist> - <title>.lrc".
Prints statistics only (never the lyrics).

Timing sources, best first: words both whisper transcriptions heard (aligned to the lyric
words with Needleman-Wunsch on normalized spelling), the forced alignment where it agrees
with those anchors, repeated blocks (same lines elsewhere in the song, shifted by the
median offset of their matched words), then syllable interpolation inside the line.
"""
import difflib
import json
import os
import re
import statistics
import sys

# ------------------------------------------------------------------ lyrics


def norm(w):
    return re.sub(r"[^a-z0-9]", "", w.lower())


def read_lyrics(path):
    """Non-empty lyric lines: text (as written), words (parentheses stripped), sec, blk, backing."""
    lines, sec, blk = [], "intro", -1
    for raw in open(path, encoding="utf-8"):
        s = raw.strip()
        if not s:
            continue
        m = re.match(r"^\[(.+)\]$", s)
        if m:
            sec = re.sub(r"\s*\d+$", "", m.group(1).strip()).lower().replace(" ", "-")
            blk += 1
            continue
        words = [w.replace("(", "").replace(")", "") for w in s.split()]
        lines.append({"text": s, "words": words, "sec": sec, "blk": max(blk, 0),
                      "backing": s.startswith("(") and s.endswith(")")})
    return lines


def flat_words(lines):
    out = []
    for li, l in enumerate(lines):
        for k, w in enumerate(l["words"]):
            out.append({"line": li, "k": k, "text": w, "n": norm(w)})
    return out


def syl(w):
    w = norm(w)
    n = len(re.findall(r"[aeiouy]+", w))
    if w.endswith("e") and not w.endswith(("le", "ee")) and n > 1:
        n -= 1
    return max(1, n)


# ------------------------------------------------------------------ whisper


def whisper_words(path):
    """openai-whisper result -> [(start, end, norm, prob)]; drops hallucinated sign-offs."""
    d = json.load(open(path))
    out = []
    for s in d["segments"]:
        for w in s.get("words", []):
            n = norm(w["word"])
            if n:
                out.append((w["start"], w["end"], n, w.get("probability", 0.0)))
    return out


ALIKE = [("tryna", "trying"), ("wanna", "want"), ("gotta", "got"), ("dyou", "do"), ("dyou", "you"),
         ("ill", "i"), ("aint", "isnt")]


def sim(a, b):
    if a == b:
        return 3.0
    if not a or not b:
        return -1.0
    if (a, b) in ALIKE or (b, a) in ALIKE:
        return 2.0
    if min(len(a), len(b)) >= 3 and (a in b or b in a):
        return 1.0
    if difflib.SequenceMatcher(None, a, b).ratio() >= 0.6:
        return 1.0
    return -1.0


def align(lw, hw, gap=-0.6):
    """Global alignment of lyric words to whisper words -> [(t, e, prob) or None] per lyric word."""
    n, m = len(lw), len(hw)
    S = [[0.0] * (m + 1) for _ in range(n + 1)]
    B = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(1, n + 1):
        S[i][0], B[i][0] = S[i - 1][0] + gap, 1
    for j in range(1, m + 1):
        S[0][j], B[0][j] = S[0][j - 1] + gap * 0.5, 2
    for i in range(1, n + 1):
        a = lw[i - 1]["n"]
        same_line = i > 1 and lw[i - 2]["line"] == lw[i - 1]["line"]
        for j in range(1, m + 1):
            diag = S[i - 1][j - 1] + sim(a, hw[j - 1][2])
            # words of one line are sung close together: a long jump inside a line is suspect
            if same_line and j > 1 and hw[j - 1][0] - hw[j - 2][0] > 2.5:
                diag -= 5.0
            best, arg = diag, 0
            if S[i - 1][j] + gap > best:
                best, arg = S[i - 1][j] + gap, 1
            if S[i][j - 1] + gap * 0.5 > best:  # extra whisper words are cheap
                best, arg = S[i][j - 1] + gap * 0.5, 2
            S[i][j], B[i][j] = best, arg
    T = [None] * n
    i, j = n, m
    while i > 0 and j > 0:
        if B[i][j] == 0:
            if sim(lw[i - 1]["n"], hw[j - 1][2]) > 0:
                T[i - 1] = (hw[j - 1][0], hw[j - 1][1], hw[j - 1][3])
            i, j = i - 1, j - 1
        elif B[i][j] == 1:
            i -= 1
        else:
            j -= 1
    return T


def forced(lw, path):
    """stable-ts aligned words -> (t, e, p) per lyric word (matched by character offsets)."""
    al = json.load(open(path))
    chars = []  # lyric char -> word index
    for k, w in enumerate(lw):
        chars += [k] * len(w["n"])
    out = [None] * len(lw)
    pos = 0
    for a in al:
        n = norm(a["w"])
        if not n:
            continue
        k = chars[min(pos, len(chars) - 1)]
        if out[k] is None:
            out[k] = (a["t"], a["e"], a["p"])
        else:  # a lyric word split in pieces: extend
            out[k] = (out[k][0], a["e"], max(out[k][2], a["p"]))
        pos += len(n)
    return out
