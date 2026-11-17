#!/usr/bin/env python3
"""Cut Toki's studio sounds (assets/sfx/studio/*.ogg) from the University of Iowa Musical
Instrument Samples (https://theremin.music.uiowa.edu/MIS.html: "may be downloaded and used for
any projects, without restrictions").

    python3 tools/sfx_studio.py <folder with the downloaded .aif/.aiff files> assets/sfx/studio

Each excerpt: decoded and resampled to 48 kHz with soxr, mono, a gentle low cut, started 3 ms
before the hit with a 1 ms fade-in, cut to length with a smooth fade-out, peak-normalised to
-1 dBFS and saved as Ogg Vorbis. Sources that clip in the original are refused. The game layers
and levels them (src/sfx.rs, PackSound); this only makes clean, onset-aligned cuts.

Needs ffmpeg and numpy.
"""

import subprocess
import sys
from pathlib import Path

import numpy as np

SR = 48000

# (output name, source file, hit time in s or None for the first hit, length s, low cut Hz)
CUTS = [
    # Real balls bouncing ("Soundmined" found objects): the catch.
    # (Unclipped, isolated hits of one ball for the takes; a big ball's thump for weight.)
    ("ball-1", "Balls3.aif", 10.672, 0.16, 120),
    ("ball-2", "Balls3.aif", 1.968, 0.16, 120),
    ("ball-3", "Balls3.aif", 5.980, 0.16, 120),
    ("ball-4", "Balls3.aif", 11.099, 0.16, 120),
    ("ball-low", "Balls1.aif", 8.116, 0.20, 40),
    # Granite blocks.
    ("granite-1", "graniteblock2.ff.aif", None, 0.22, 90),
    ("granite-2", "graniteblock3.ff.aif", None, 0.22, 90),
    ("granite-3", "graniteblock4.ff.aif", None, 0.22, 90),
    ("granite-low", "graniteblock1.ff.aif", None, 0.30, 60),
    ("granite-soft", "graniteblock5.mf.aif", None, 0.14, 150),
    # Claves.
    ("clave-1", "clave3.ff.aif", None, 0.18, 200),
    ("clave-2", "clave4.ff.aif", None, 0.18, 200),
    ("clave-3", "clave5.ff.aif", None, 0.18, 200),
    ("clave-4", "clave6.ff.aif", None, 0.18, 200),
    ("castanet", "castanet1.ff.aif", None, 0.08, 300),
    # Wood blocks (5.5" is the highest).
    ("wood-1", "7wb.ff.aif", None, 0.18, 120),
    ("wood-2", "6.5wb.ff.aif", None, 0.18, 120),
    ("wood-3", "8.5wb.ff.aif", None, 0.22, 90),
    ("wood-low", "10wb.ff.aif", None, 0.30, 60),
    ("wood-high", "5.5wb.mf.aif", None, 0.14, 150),
    # Crotales (antique cymbals): bell tones.
    ("crotale-e6", "crotale.E6.ff.aif", None, 1.6, 300),
    ("crotale-b6", "crotale.B6.ff.aif", None, 1.6, 300),
    ("crotale-e7", "crotale.E7.ff.aif", None, 1.4, 400),
    ("crotale-b7", "crotale.B7.ff.aif", None, 1.2, 400),
    ("crotale-c8", "crotale.C8.ff.aif", None, 1.0, 500),
    # SMASH layers.
    ("balloon", "Balloon.pop.aiff", None, 0.6, 30),
    ("splash", "splash.stick.normal.ff.aif", None, 1.2, 200),
    ("crash", "13crash.stick.normal.ff.aif", None, 1.6, 150),
    ("tambourine-1", "tambourine1.sforzando.aif", None, 0.45, 300),
    ("tambourine-2", "tambourine2.sforzando.aif", None, 0.45, 300),
]


def decode(path: Path, rate: int | None) -> np.ndarray:
    args = ["ffmpeg", "-loglevel", "error", "-i", str(path), "-ac", "1"]
    if rate:
        args += ["-af", f"aresample={rate}:resampler=soxr:precision=28"]
    out = subprocess.run(args + ["-f", "f32le", "-"], capture_output=True, check=True).stdout
    return np.frombuffer(out, dtype=np.float32).astype(np.float64)


def first_hit(x: np.ndarray, sr: int) -> float:
    pk = np.abs(x).max()
    return float(np.argmax(np.abs(x) > pk * 0.1)) / sr


def onset_near(x: np.ndarray, sr: int, t: float) -> float:
    """The attack around `t`: the first sample above 10 % of the peak within ±30 ms."""
    a, b = max(0, int((t - 0.03) * sr)), int((t + 0.03) * sr)
    w = np.abs(x[a:b])
    return (a + int(np.argmax(w > w.max() * 0.1))) / sr


def clipped(path: Path, t: float, length: float) -> int:
    """Samples at full scale in the original (native rate) around the cut."""
    raw = subprocess.run(["ffmpeg", "-loglevel", "error", "-i", str(path), "-f", "s32le", "-"], capture_output=True, check=True).stdout
    x = np.abs(np.frombuffer(raw, dtype=np.int32).astype(np.float64) / 2**31)
    info = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "stream=sample_rate,channels", "-of", "csv=p=0", str(path)], capture_output=True, text=True, check=True).stdout.split(",")
    sr, ch = int(info[0]), int(info[1])
    a, b = int(max(0.0, t - 0.01) * sr) * ch, int((t + length) * sr) * ch
    return int((x[a:b] > 0.999).sum())


def highpass(x: np.ndarray, hz: float, sr: int) -> np.ndarray:
    """2nd-order Butterworth high-pass, run forward and backward (no phase shift)."""
    w = np.tan(np.pi * hz / sr)
    k = 1.0 / (1.0 + np.sqrt(2.0) * w + w * w)
    b = np.array([k, -2 * k, k])
    a = np.array([1.0, 2 * (w * w - 1) * k, (1 - np.sqrt(2.0) * w + w * w) * k])

    def run(s: np.ndarray) -> np.ndarray:
        y = np.zeros_like(s)
        x1 = x2 = y1 = y2 = 0.0
        for i, v in enumerate(s):
            o = b[0] * v + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2
            x2, x1, y2, y1 = x1, v, y1, o
            y[i] = o
        return y

    return run(run(x)[::-1])[::-1]


def cut(src: Path, t: float | None, length: float, lowcut: float) -> np.ndarray:
    x = decode(src, SR)
    t = first_hit(x, SR) if t is None else onset_near(x, SR, t)
    if (n := clipped(src, t, length)) > 2:
        raise SystemExit(f"{src.name} @ {t:.3f}s clips ({n} samples at full scale): pick another hit")
    pre = int(0.003 * SR)
    # Filter a little extra on both sides so the filter settles outside the cut.
    a = max(0, int(t * SR) - pre - SR // 20)
    seg = highpass(x[a : int(t * SR) + int(length * SR) + SR // 20], lowcut, SR)
    s0 = int(t * SR) - pre - a
    seg = seg[s0 : s0 + int(length * SR) + pre]
    env = np.ones(len(seg))
    fi = int(0.001 * SR)
    env[:fi] = np.linspace(0, 1, fi)
    fo = int(len(seg) * 0.35)
    env[-fo:] = 0.5 * (1 + np.cos(np.linspace(0, np.pi, fo)))
    seg = seg * env
    return seg / np.abs(seg).max() * 10 ** (-1 / 20)


def main() -> None:
    src, dst = Path(sys.argv[1]), Path(sys.argv[2])
    dst.mkdir(parents=True, exist_ok=True)
    for name, f, t, length, lowcut in CUTS:
        y = cut(src / f, t, length, lowcut).astype(np.float32)
        out = dst / f"{name}.ogg"
        subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-y", "-f", "f32le", "-ar", str(SR), "-ac", "1", "-i", "-", "-c:a", "libvorbis", "-q:a", "8", str(out)],
            input=y.tobytes(),
            check=True,
        )
        print(f"{name:14s} {len(y) / SR:.2f}s  <- {f}" + (f" @ {t:.3f}s" if t is not None else ""))


if __name__ == "__main__":
    main()
