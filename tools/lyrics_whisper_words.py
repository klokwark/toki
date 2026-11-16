#!/usr/bin/env python3
"""Word-timed lyrics from lyrics.txt ([Section] tags) + whisper word timestamps.

usage: lyrics_whisper_words.py prepare <song_dir> <work_dir> [<model_dir>]   (slow, needs torch)
       lyrics_whisper_words.py build <song_dir> <work_dir>                   (pure Python)

prepare (CPU, ~25 min for a 3 min song; Python 3.12 venv with
  pip install torch torchaudio --index-url https://download.pytorch.org/whl/cpu
  pip install demucs openai-whisper stable-ts soundfile scipy)
writes into <work_dir>:
  vocals.wav / vocals16k.wav  vocal stem (htdemucs_ft vocals model, safetensors from Hugging Face)
  onsets.json                 SuperFlux onsets of the vocal stem
  large.json / medium.json    openai-whisper large-v3 / medium.en transcribe(word_timestamps=True)
  align.json / align_medium.json  stable-ts forced alignment of the lyric text: [{t, e, w, p}]

build writes <song_dir>/lyrics.words.json ([{t, e, w, l, s, b?}]: l = index of the non-empty
.lrc line, s = section, b = backing line in parentheses) and "<artist> - <title>.lrc" (one
stamp per lyric line + an empty stamp where the voice rests > 2.5 s). Prints statistics only.

Timing per word ("src" in the statistics):
  whisper      every whisper reading of the word (both forced alignments, both transcriptions;
               medium's constant lag measured and removed; a transcription segment's first
               word only after a pause) votes, weighted by its probability; repeated lines
               (choruses, refrains, bridge/outro, echoes: same words, offset by whole bars of
               song.json's bpm) pool their readings, so a misplaced word in one repeat follows
               the others. Near-ties go to the reading nearer a vocal onset.
  borrowed     no usable reading of its own: the pooled time of the same word in a repeat
  whisper-low  a weak reading that still fits between its neighbours
  interp       syllable interpolation inside the line
  fixed        placed by hand on vocal-stem onsets (FIXES below / <work_dir>/fixes.json):
               ad-libs whisper cannot read
"""
import bisect
import difflib
import json
import math
import os
import re
import statistics
import sys

# Hand placements per song folder: {"<line>": [[t, e], ...] for every word of the line,
# "<line>.<word>": [t, e or null]}. Times from the vocal stem's onsets/energy.
FIXES = {
    "south-arcade-splitscreen": {
        # "(Oh-ah-oh, oh-ah-oh)": a melisma whisper hears as "ooh-ah-ah"; two vocal swells
        "0": [[0.37, 3.66], [4.18, 6.5]],
        # "Kee-": the stutter syllable at 14.6 that whisper folds into "keeps" (14.82)
        "3.0": [14.6, None],
        # refrain 1 "Bet": whisper pools it onto the "bet" of "I bet" (+0.25 s) in the later refrains
        "14.0": [48.37, None],
        # "(But, but, but, yeah)": four held vocal-chop swells whisper hears as "bye"/"why"
        "45": [[131.48, 133.8], [134.89, 137.2], [138.65, 141.16], [142.36, 142.9]],
        # the "Oh," pickups: whisper's forced alignment glues them to the previous phrase
        "46.0": [143.08, 143.86],
        "52.0": [174.53, 174.8],
    },
}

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
    """openai-whisper result -> [(start, end, norm, prob, first)]; first = 0 inside a segment,
    1 first word after a pause (> 0.3 s), 2 first word straight after the previous segment
    (whisper stretches those back to where the last segment ended: their start is no use)."""
    d = json.load(open(path))
    out = []
    prev_end = -1.0
    for s in d["segments"]:
        first = True
        for w in s.get("words", []):
            n = norm(w["word"])
            if n:
                f = 0 if not first else (1 if w["start"] - prev_end > 0.3 else 2)
                out.append((w["start"], w["end"], n, w.get("probability", 0.0), f))
                first = False
                prev_end = w["end"]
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
    """Global alignment of lyric words to whisper words -> [(t, e, prob, first) or None]."""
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
    J = [None] * n  # matched whisper index
    i, j = n, m
    while i > 0 and j > 0:
        if B[i][j] == 0:
            if sim(lw[i - 1]["n"], hw[j - 1][2]) > 0:
                T[i - 1] = hw[j - 1][0:2] + hw[j - 1][3:5] + (False,)
                J[i - 1] = j - 1
            i, j = i - 1, j - 1
        elif B[i][j] == 1:
            i -= 1
        else:
            j -= 1
    # misheard stretches: between two matched words of one line, as many unmatched lyric
    # words as unmatched whisper words -> pair them in order (flagged as substitutions)
    k = 0
    while k < n:
        if T[k] is None and k > 0 and J[k - 1] is not None:
            q = k
            while q < n and T[q] is None:
                q += 1
            if q < n and J[q] is not None and lw[k - 1]["line"] == lw[q]["line"] and J[q] - J[k - 1] - 1 == q - k:
                for x in range(k, q):
                    h = hw[J[k - 1] + 1 + x - k]
                    T[x] = h[0:2] + h[3:5] + (True,)
            k = q
        k += 1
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


def lcs_pairs(a, b):
    """Index pairs of the longest common subsequence of two normalized word lists."""
    n, m = len(a), len(b)
    L = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(n - 1, -1, -1):
        for j in range(m - 1, -1, -1):
            L[i][j] = L[i + 1][j + 1] + 1 if a[i] == b[j] else max(L[i + 1][j], L[i][j + 1])
    out, i, j = [], 0, 0
    while i < n and j < m:
        if a[i] == b[j]:
            out.append((i, j))
            i, j = i + 1, j + 1
        elif L[i + 1][j] >= L[i][j + 1]:
            i += 1
        else:
            j += 1
    return out


# ------------------------------------------------------------------ build


def build(song, work):
    lines = read_lyrics(f"{song}/lyrics.txt")
    lw = flat_words(lines)
    n = len(lw)
    meta = json.load(open(f"{song}/song.json"))
    bar = 4 * 60.0 / meta["bpm"]
    F = forced(lw, f"{work}/align.json")
    FM = forced(lw, f"{work}/align_medium.json") if os.path.exists(f"{work}/align_medium.json") else [None] * n
    A = align(lw, whisper_words(f"{work}/large.json"))
    M = align(lw, whisper_words(f"{work}/medium.json")) if os.path.exists(f"{work}/medium.json") else [None] * n
    fixes = dict(FIXES.get(os.path.basename(os.path.normpath(song)), {}))
    if os.path.exists(f"{work}/fixes.json"):
        fixes.update(json.load(open(f"{work}/fixes.json")))
    fixes = {k: v for k, v in fixes.items() if not k.startswith("_")}
    onsets = sorted(json.load(open(f"{work}/onsets.json"))["onsets"]) if os.path.exists(f"{work}/onsets.json") else []

    def onset_dist(t):
        if not onsets:
            return 0.0
        i = bisect.bisect_left(onsets, t)
        return min(abs(t - onsets[j]) for j in (i - 1, i) if 0 <= j < len(onsets))

    def lag(X):
        d = [X[k][0] - F[k][0] for k in range(n) if X[k] and F[k] and F[k][2] >= 0.5 and X[k][2] >= 0.5]
        return statistics.median(d) if d else 0.0

    lagM, lagFM = lag(M), lag(FM)
    by_line = {}
    for k, w in enumerate(lw):
        by_line.setdefault(w["line"], []).append(k)
    same_line = [k > 0 and lw[k - 1]["line"] == lw[k]["line"] for k in range(n)]

    # ---- 1. whisper readings of every word, weighted by kind and probability:
    # F forced alignment (large), FM forced alignment (medium, lag removed), A / M free
    # transcriptions (large / medium; "s" = a misheard word in the right place); a
    # transcription segment's first word only counts after a pause.
    C = []
    for k in range(n):
        c = []  # (t, e, weight, kind)
        for X, kind, lg, w0, w1 in ((F, "F", 0.0, 0.1, 1.1), (FM, "FM", lagFM, 0.08, 0.85),
                                    (A, "A", 0.0, 0.15, 0.85), (M, "M", lagM, 0.1, 0.6)):
            x = X[k]
            if not x:
                continue
            w = w0 + w1 * x[2]
            if kind in ("A", "M"):
                if x[3] == 2 or x[2] < 0.1:
                    continue
                if x[3] == 1:  # segment start after a pause: usable, less sure
                    w *= 0.6
                if x[4]:  # misheard word in the right place
                    w *= 0.5
                    kind += "s"
            if not 0.03 <= x[1] - x[0] <= 2.5:
                continue
            c.append((x[0] - lg, x[1] - lg, w, kind))
        C.append(c)

    def support(pool, t):
        return sum(e[2] for e in pool if abs(e[0] - t) <= 0.1)

    def pick(own, pool):
        """Best own reading by support in the pool; near-ties go to the one nearer an onset."""
        if not own:
            return None, 0.0
        sc = sorted(((support(pool, c[0]), c) for c in own), key=lambda x: -x[0])
        best = sc[0]
        for s2, c2 in sc[1:]:
            if best[0] - s2 < 0.15 and abs(c2[0] - best[1][0]) > 0.12 and onset_dist(c2[0]) + 0.08 < onset_dist(best[1][0]):
                best = (s2, c2)
                break
        return best[1], best[0]

    T = [None] * n   # start
    E = [None] * n   # own end estimate (None = until the next word)
    src = [None] * n
    trust = [0.0] * n
    for k in range(n):
        c, sc = pick(C[k], C[k])
        if c and sc >= 0.8:
            T[k], E[k], src[k], trust[k] = c[0], c[1], "whisper", sc

    def apply_fixes():
        for key, ws in fixes.items():
            if "." in key:
                li, wi = map(int, key.split("."))
                items = [(by_line[li][wi], ws)]
            else:
                assert len(ws) == len(by_line[int(key)]), (key, len(ws))
                items = list(zip(by_line[int(key)], ws))
            for k, (t, e) in items:
                T[k], E[k], src[k], trust[k] = t, e, "fixed", 99.0

    def clean():
        # two readings of one line closer than 75 ms: keep the more trusted one
        for k in range(1, n):
            if same_line[k] and T[k] is not None and T[k - 1] is not None and T[k] - T[k - 1] < 0.075:
                q = k if trust[k] <= trust[k - 1] else k - 1
                if src[q] != "fixed":
                    T[q] = E[q] = src[q] = None

    dbg = [tuple(map(int, x.split("."))) for x in os.environ.get("LYRICS_DEBUG", "").split(",") if x]
    dbg = {by_line[li][wi] for li, wi in dbg}

    def trace(stage):
        for k in sorted(dbg):
            print(f"[{stage}] {lw[k]['line']}.{lw[k]['k']} {lw[k]['text']}: T={T[k]} src={src[k]} trust={trust[k]:.2f}"
                  + ("  cands " + " ".join(f"{c[3]}@{c[0]:.2f}/{c[2]:.2f}" for c in C[k]) if stage == "direct" else ""))

    trace("direct")
    apply_fixes()
    clean()
    trace("clean1")

    # ---- 2. repeated lines share timing: components of similar lines (>= 3 shared words);
    # offsets are whole bars, voted per line pair, else per block pair
    def similar(la, lb):
        na = [lw[k]["n"] for k in by_line[la]]
        nb = [lw[k]["n"] for k in by_line[lb]]
        pairs = lcs_pairs(na, nb)
        ok = len(pairs) >= 3 and len(pairs) >= 0.5 * max(len(na), len(nb)) and len(pairs) >= min(len(na), len(nb)) - 1
        return pairs if ok else None

    def bar_vote(diffs, need):
        best = None
        for nb in {round(d / bar) for d in diffs}:
            off = nb * bar
            sup = [abs(d - off) for d in diffs if abs(d - off) <= 0.15]
            key = (len(sup), -sum(sup))
            if (len(sup) >= need or (len(diffs) == 1 and sup and sup[0] <= 0.06)) and (best is None or key > best[0]):
                best = (key, off)
        return best[1] if best else None

    fixed_lines = {int(k) for k in fixes if "." not in k}
    L = len(lines)
    parent = list(range(L))

    def root(x):
        while parent[x] != x:
            x = parent[x]
        return x

    simpairs = {}
    for la in range(L):
        for lb in range(la + 1, L):
            if la in fixed_lines or lb in fixed_lines:
                continue
            pr = similar(la, lb)
            if pr:
                simpairs[(la, lb)] = pr
                parent[root(lb)] = root(la)

    guess = [T[k] if T[k] is not None else (pick(C[k], C[k])[0] or [None])[0] for k in range(n)]

    def pair_diffs(la, lb):
        """Time differences of the shared words (accepted readings, else best guesses)."""
        pr = simpairs.get((la, lb)) or [(j, i) for i, j in simpairs.get((lb, la), [])]
        return [guess[by_line[lb][j]] - guess[by_line[la][i]] for i, j in pr
                if guess[by_line[la][i]] is not None and guess[by_line[lb][j]] is not None]

    blk_off = {}
    for b1 in range(lines[-1]["blk"] + 1):
        for b2 in range(b1 + 1, lines[-1]["blk"] + 1):
            between = [(la, lb) for (la, lb) in simpairs if lines[la]["blk"] == b1 and lines[lb]["blk"] == b2]
            if not between:
                continue
            # parallel lines: the most common line-index shift between the two blocks
            shift = statistics.mode(lb - la for la, lb in between)
            d = [x for (la, lb) in between if lb - la == shift for x in pair_diffs(la, lb)]
            off = bar_vote(d, 3) if len(d) >= 3 else None
            if off is not None:
                blk_off[(b1, b2)], blk_off[(b2, b1)] = (off, shift), (-off, -shift)
    comps = {}
    for li in range(L):
        if li not in fixed_lines:
            comps.setdefault(root(li), []).append(li)
    groups = []
    newT = {}
    for members in comps.values():
        if len(members) < 2:
            continue
        ref = max(members, key=lambda li: (sum(T[k] is not None for k in by_line[li]), len(by_line[li]), -li))
        nref = [lw[k]["n"] for k in by_line[ref]]
        wmap = {li: dict(lcs_pairs([lw[k]["n"] for k in by_line[li]], nref)) for li in members}
        offs = {ref: 0.0}
        for _ in range(len(members)):
            for li in members:
                if li in offs:
                    continue
                for o in list(offs):
                    off = bar_vote(pair_diffs(o, li), 2)
                    bo = blk_off.get((lines[o]["blk"], lines[li]["blk"]))
                    if off is None and bo and li - o == bo[1]:
                        off = bo[0]
                    if off is not None:
                        offs[li] = offs[o] + off
                        break
        groups.append((ref, sorted(offs), [li for li in members if li not in offs]))
        # pool every reading of the same word across the instances (others weigh 0.8)
        for i in range(len(nref)):
            inst = []  # (word index, offset)
            for li, off in offs.items():
                j = next((j for j, r in wmap[li].items() if r == i), None)
                if j is not None:
                    inst.append((by_line[li][j], off))
            if len(inst) < 2:
                continue
            for k, off in inst:
                if src[k] == "fixed":
                    continue
                pool = [(c[0] - o2, c[1] - o2, c[2] * (1.0 if k2 == k else 0.8), c[3], k2)
                        for k2, o2 in inst for c in C[k2]]
                own = [p for p in pool if p[4] == k]
                c, sc = pick(own, pool)
                allb = max(((support(pool, p[0]), p) for p in pool), key=lambda x: x[0], default=(0.0, None))
                exact = [lw[q]["n"] for q in by_line[lw[k]["line"]]] == nref
                # a differently worded line keeps its own reading unless that is a lone, weak one
                if c and sc >= 0.8 and (sc >= 0.6 * allb[0] or (not exact and sc >= 1.0)):
                    newT[k] = (c[0] + off, c[1] + off, "whisper", sc)
                elif allb[1] and allb[0] >= 1.0 and len({p[4] for p in pool if abs(p[0] - allb[1][0]) <= 0.1}) >= 2:
                    near = [p for p in pool if abs(p[0] - allb[1][0]) <= 0.1]
                    t = sum(p[0] * p[2] for p in near) / sum(p[2] for p in near)
                    d = statistics.median(p[1] - p[0] for p in near)
                    newT[k] = (t + off, t + off + d, "borrowed", allb[0] * 0.8)
    for k, (t, e, s_, tr) in newT.items():
        T[k], E[k], src[k], trust[k] = t, e, s_, tr
    trace("groups")
    clean()
    trace("clean2")

    # ---- 3/4. what is left: whisper's low-confidence time if it fits, else interpolate
    def fill():
        known = [k for k in range(n) if T[k] is not None]
        for k in range(n):
            if T[k] is not None:
                continue
            p = max([q for q in known if q < k], default=None)
            nx = min([q for q in known if q > k], default=None)
            lo = T[p] if p is not None else 0.0
            hi = T[nx] if nx is not None else lo + 3.0
            glo = 0.08 if p is not None and lw[p]["line"] == lw[k]["line"] else 0.05
            ghi = 0.08 if nx is not None and lw[nx]["line"] == lw[k]["line"] else 0.05
            fit = [c for c in C[k] if lo + glo < c[0] < hi - ghi and c[1] - c[0] >= 0.05]
            c, _ = pick(fit, C[k])
            if c:
                T[k], E[k], src[k] = c[0], min(c[1], hi), "whisper-low"
                known = sorted(known + [k])
                continue
            # syllable interpolation over the unknown words of this line: between known
            # words of the same line evenly, else hugging the known neighbour of the line
            li = lw[k]["line"]
            run = []
            q = k
            while q < n and T[q] is None and lw[q]["line"] == li:
                run.append(q)
                q += 1
            nx = q if q < n and T[q] is not None else min([x for x in known if x > k], default=None)
            hi = T[nx] if nx is not None else lo + 3.0
            ws = [syl(lw[q]["text"]) for q in run]
            tot, span = sum(ws), hi - lo
            same_p = p is not None and lw[p]["line"] == li
            same_n = nx is not None and lw[nx]["line"] == li
            sp = syl(lw[p]["text"]) if same_p else 0
            if same_p and same_n:
                per = span / (sp + tot)
            else:
                per = min(0.3, span / (sp + tot + 1))
            t = lo + per * sp if same_p else hi - per * tot
            for q, s_ in zip(run, ws):
                T[q], src[q] = t, "interp"
                t += per * s_
            known = sorted(set(known) | set(run))

    fill()
    # order repair: a word earlier than its predecessor loses its reading, then re-fill
    for _ in range(5):
        bad = [k for k in range(1, n) if T[k] < T[k - 1] + (0.08 if same_line[k] else 0.03)]
        if not bad:
            break
        for k in bad:
            if T[k] is None or T[k - 1] is None:
                continue
            # drop the less trustworthy of the two
            rank = {"fixed": 4, "whisper": 3, "borrowed": 2, "whisper-low": 1, "interp": 0}
            q = k if rank[src[k]] <= rank[src[k - 1]] else k - 1
            if src[q] == "fixed":
                continue
            T[q] = E[q] = src[q] = None
        fill()
    for k in range(1, n):
        gap = 0.06 if same_line[k] else 0.03
        if T[k] < T[k - 1] + gap:
            T[k] = T[k - 1] + gap

    # ---- line boundaries: a line ends before the next begins; give a crowded last word room
    first = {li: ks[0] for li, ks in by_line.items()}
    last = {li: ks[-1] for li, ks in by_line.items()}
    # crowded words (a backing line running into the next lead line): move earlier words back
    # (at most 0.15 s) into free space, keeping 0.1 s per word and 0.12 s before a new line
    orig = T[:]
    for k in range(n - 1, 0, -1):
        gap = 0.1 if same_line[k] else 0.12
        if T[k] - T[k - 1] < gap and src[k - 1] != "fixed":
            T[k - 1] = min(T[k - 1], max(T[k] - gap, orig[k - 1] - 0.15))
    for k in range(1, n):
        T[k] = max(T[k], T[k - 1] + 0.03)

    # ---- ends
    out = []
    for k in range(n):
        li = lw[k]["line"]
        nxt = T[k + 1] if k + 1 < n else T[k] + 3.0
        if k != last[li]:
            e = nxt if E[k] is None or src[k] != "fixed" else min(E[k], nxt)
            if src[k] != "fixed":
                e = min(e, T[k] + 2.5)
        else:
            dur = (E[k] - T[k]) if E[k] is not None else 0.25 + 0.15 * syl(lw[k]["text"])
            e = min(nxt, T[k] + (dur if src[k] == "fixed" else min(max(dur, 0.15), 2.5)))
        e = max(e, T[k] + 0.02)
        o = {"t": round(T[k], 3), "e": round(min(e, nxt), 3), "w": lw[k]["text"], "l": li, "s": lines[li]["sec"]}
        if lines[li]["backing"]:
            o["b"] = True
        out.append(o)
    json.dump(out, open(f"{song}/lyrics.words.json", "w"), indent=1)
    json.dump(src, open(f"{work}/sources.json", "w"))

    # ---- .lrc
    def stamp(t):
        t = max(0.0, t)
        cs = int(math.floor(t * 100 + 1e-6))
        return f"[{cs // 6000:02d}:{(cs % 6000) // 100:02d}.{cs % 100:02d}]"

    rows = []
    for li, l in enumerate(lines):
        ws = [o for o in out if o["l"] == li]
        rows.append(stamp(ws[0]["t"]) + l["text"])
        nxt = next((o["t"] for o in out if o["l"] == li + 1), None)
        end = ws[-1]["e"]
        if nxt is None or nxt - end > 2.5:
            rows.append(stamp(end + 0.4))
    for f in os.listdir(song):
        if f.lower().endswith(".lrc"):
            os.remove(f"{song}/{f}")
    open(f"{song}/{meta['artist']} - {meta['title']}.lrc", "w", encoding="utf-8").write("\n".join(rows) + "\n")

    # ---- report
    cnt = {s: src.count(s) for s in ("whisper", "whisper-low", "borrowed", "interp", "fixed")}
    print(f"lines {len(lines)}  words {n}  medium lag {lagM:+.3f}s  " + "  ".join(f"{a} {b}" for a, b in cnt.items()))
    print("repeat groups (ref: timed members / members without an offset): "
          + ", ".join(f"{r}: {m}" + (f" / {x}" if x else "") for r, m, x in groups))
    blocks = {}
    for o in out:
        b = lines[o["l"]]["blk"]
        blocks.setdefault(b, [lines[o["l"]]["sec"], o["t"], o["e"]])
        blocks[b][2] = o["e"]
    for b, (s, t0, t1) in blocks.items():
        print(f"  block {b:2d} {s:<10} {t0:7.2f} - {t1:7.2f}")
    if os.path.exists(f"{work}/onsets.json"):
        on = sorted(json.load(open(f"{work}/onsets.json"))["onsets"])

        def dist(t):
            import bisect
            i = bisect.bisect_left(on, t)
            return min(abs(t - on[j]) for j in (i - 1, i) if 0 <= j < len(on))

        for s in ("whisper", "whisper-low", "borrowed", "interp", "fixed"):
            d = [dist(T[k]) for k in range(n) if src[k] == s]
            if d:
                print(f"  onset distance {s:<11} median {statistics.median(d):.3f}s  (n={len(d)})")
        print(f"  onset distance all         median {statistics.median([dist(t) for t in T]):.3f}s")
    for li in range(len(lines)):
        ks = by_line[li]
        tag = "".join({"whisper": "W", "whisper-low": "w", "borrowed": "B", "interp": "i", "fixed": "F"}[src[k]] for k in ks)
        print(f"  {li:2d} {lines[li]['sec'][:9]:<9} {T[ks[0]]:7.2f} - {out[ks[-1]]['e']:7.2f}  {tag}")


# ------------------------------------------------------------------ prepare (the whisper pass)


def lyric_text(song):
    return "\n".join(l["text"].replace("(", "").replace(")", "") for l in read_lyrics(f"{song}/lyrics.txt"))


def superflux(wav, out):
    """SuperFlux-style onsets (log-mel 100 Hz-4 kHz, frequency max-filter, 10 ms hop)."""
    import numpy as np
    import soundfile as sf
    from scipy.ndimage import maximum_filter1d

    x, sr = sf.read(wav, dtype="float32")
    if x.ndim > 1:
        x = x.mean(1)
    hop, win = int(sr * 0.01), 2048
    n = (len(x) - win) // hop
    fr = np.lib.stride_tricks.as_strided(x, shape=(n, win), strides=(x.strides[0] * hop, x.strides[0]))
    spec = np.abs(np.fft.rfft(fr * np.hanning(win).astype(np.float32), axis=1))
    freqs = np.fft.rfftfreq(win, 1 / sr)
    mel = lambda f: 2595 * np.log10(1 + f / 700)  # noqa: E731
    edges = 700 * (10 ** (np.linspace(mel(100), mel(4000), 62) / 2595) - 1)
    fb = np.zeros((60, len(freqs)), dtype=np.float32)
    for i in range(60):
        lo, c, hi = edges[i], edges[i + 1], edges[i + 2]
        fb[i] = np.clip(np.minimum((freqs - lo) / (c - lo), (hi - freqs) / (hi - c)), 0, None)
    m = np.log10(1 + spec @ fb.T)
    mf = maximum_filter1d(m, 3, axis=1)
    flux = np.zeros(n)
    flux[2:] = np.maximum(0, m[2:] - mf[:-2]).sum(1)
    flux /= np.percentile(flux, 99) + 1e-9
    rdb = 20 * np.log10(np.sqrt((fr ** 2).mean(1)) + 1e-9)
    rdb -= np.percentile(rdb, 99.5)
    on = []
    for i in range(10, n - 10):
        if flux[i] < flux[i - 3:i + 4].max():
            continue
        if flux[i] >= flux[max(0, i - 10):i + 7].mean() + 0.12 and rdb[min(n - 1, i + 4)] > -30 and (not on or i - on[-1] >= 5):
            on.append(i)
    json.dump({"onsets": [round((i * hop + win / 2) / sr, 3) for i in on]}, open(out, "w"))


def prepare(song, work, mdir):
    import subprocess

    import numpy as np
    import soundfile as sf
    import torch

    torch.set_num_threads(os.cpu_count() or 4)
    os.makedirs(work, exist_ok=True)
    meta = json.load(open(f"{song}/song.json"))
    if not os.path.exists(f"{work}/vocals16k.wav"):
        from demucs.apply import apply_model
        from demucs.hf import load_safetensors_model
        from huggingface_hub import hf_hub_download

        model = load_safetensors_model(hf_hub_download("adefossez/HTDemucs-ft", "04573f0d.safetensors"))
        model.eval()
        sr = model.samplerate
        raw = subprocess.run(["ffmpeg", "-v", "error", "-i", f"{song}/{meta.get('audio', 'audio.mp3')}", "-f", "f32le",
                              "-ac", "2", "-ar", str(sr), "-"], check=True, capture_output=True).stdout
        wav = torch.from_numpy(np.frombuffer(raw, dtype=np.float32).reshape(-1, 2).T.copy())
        ref = wav.mean(0)
        with torch.no_grad():
            y = apply_model(model, ((wav - ref.mean()) / ref.std())[None], shifts=1, split=True, overlap=0.25)[0]
        voc = (y[model.sources.index("vocals")] * ref.std() + ref.mean()).numpy().T
        sf.write(f"{work}/vocals.wav", voc, sr, subtype="FLOAT")
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", f"{work}/vocals.wav", "-ac", "1", "-ar", "16000",
                        f"{work}/vocals16k.wav"], check=True)
    if not os.path.exists(f"{work}/onsets.json"):
        superflux(f"{work}/vocals.wav", f"{work}/onsets.json")
    v16, _ = sf.read(f"{work}/vocals16k.wav", dtype="float32")
    text = lyric_text(song)
    for name, tag in (("large-v3", "large"), ("medium.en", "medium")):
        if not os.path.exists(f"{work}/{tag}.json"):
            import whisper

            model = whisper.load_model(name, download_root=mdir, device="cpu")
            res = model.transcribe(v16, language="en", word_timestamps=True, condition_on_previous_text=False, fp16=False)
            json.dump(res, open(f"{work}/{tag}.json", "w"))
        out = f"{work}/align.json" if tag == "large" else f"{work}/align_medium.json"
        if not os.path.exists(out):
            import stable_whisper

            model = stable_whisper.load_model(name, download_root=mdir, device="cpu")
            res = model.align(v16, text, language="en", original_split=True, fast_mode=False)
            json.dump([{"t": round(w.start, 3), "e": round(w.end, 3), "w": w.word, "p": round(float(w.probability or 0), 3)}
                       for sg in res.segments for w in sg.words], open(out, "w"))
        print(f"{name}: done", flush=True)


if __name__ == "__main__":
    if len(sys.argv) >= 4 and sys.argv[1] == "prepare":
        prepare(sys.argv[2], sys.argv[3], sys.argv[4] if len(sys.argv) > 4 else None)
    elif len(sys.argv) == 4 and sys.argv[1] == "build":
        build(sys.argv[2], sys.argv[3])
    else:
        sys.exit(__doc__)
