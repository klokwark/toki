//! The lyrics, set like a lyric video: every line has its own type, place and motion, cut to
//! the words' timings. Written into the sky in constellations, stickers, a window, a sticky
//! note, speech bubbles, a polaroid, a vine, neon; words that are what they say ("longer"
//! stretches, "gone" dissolves, "waves crash" tumbles, the "setting sun" sets, "cry" rains,
//! "forget me" is rubbed out, "leaving" drifts off down the lane).
use crate::data::{LINES, WORDS};
use crate::kit::*;
use crate::world::{atan2, horizon, vine};
use toki_script::*;

// The display faces (toki-script `text` fonts).
const BOWLBY: i32 = 2;
const BUNGEE: i32 = 3;
const KRONA: i32 = 6;
const THIN: i32 = 7; // Major Mono Display
const NEON: i32 = 8; // Monoton
const RIGHT: i32 = 12; // Righteous
const DRIP: i32 = 16; // Rubik Wet Paint
const HAND: i32 = 17; // Sedgwick Ave Display
const CUTE: i32 = 18; // Shrikhand
const TALE: i32 = 20; // UnifrakturMaguntia

// ------------------------------------------------------------------ measuring

static mut OFFS: [f32; 2600] = [0.0; 2600];
static mut WSTART: [u16; 256] = [0; 256];
static mut WFONT: [i32; 256] = [-99; 256];
static mut NEXT_OFF: usize = 0;

fn word(wi: usize) -> &'static str {
    WORDS[wi].2
}

/// The prefix widths of word `wi` in `font` at size 100 (letters + 1 values).
fn offs(wi: usize, font: i32) -> &'static [f32] {
    let w = word(wi);
    let n = w.len();
    unsafe {
        if WFONT[wi] != font {
            if WFONT[wi] == -99 {
                WSTART[wi] = NEXT_OFF as u16;
                NEXT_OFF += n + 1;
            }
            let s0 = WSTART[wi] as usize;
            let total = measure(w, 100.0, font);
            for i in 0..=n {
                OFFS[s0 + i] = if total > 0.0 { if i == 0 { 0.0 } else { measure(&w[..i], 100.0, font) } } else { i as f32 * 56.0 };
            }
            if total > 0.0 {
                WFONT[wi] = font;
            }
        }
        let s0 = WSTART[wi] as usize;
        &OFFS[s0..s0 + n + 1]
    }
}

fn wwidth(wi: usize, font: i32, size: f32, track: f32) -> f32 {
    let n = word(wi).len();
    offs(wi, font)[n] * size / 100.0 + track * size * (n as f32 - 1.0).max(0.0)
}

/// A word's letters: f(i, letter, centre x (from the word's left), letter width).
fn each(wi: usize, font: i32, size: f32, track: f32, mut f: impl FnMut(usize, &'static str, f32, f32)) {
    let o = offs(wi, font);
    let w = word(wi);
    let k = size / 100.0;
    for i in 0..w.len() {
        f(i, &w[i..i + 1], (o[i] + o[i + 1]) * 0.5 * k + i as f32 * track * size, (o[i + 1] - o[i]) * k);
    }
}

// ------------------------------------------------------------------ inking

#[derive(Clone, Copy)]
enum Fin {
    Plain,
    Shadow,
    Outline,
    Neon(C),
}

fn glyph(s: &str, x: f32, y: f32, size: f32, r: f32, col: C, a: f32, font: i32, fin: Fin) {
    if a <= 0.004 || size < 2.0 {
        return;
    }
    match fin {
        Fin::Shadow => text_rot(s, x + size * 0.04, y + size * 0.06, size, r, INK.a(0.6 * a), font),
        Fin::Outline => {
            let o = (size * 0.05).max(2.0);
            for k in 0..8 {
                let an = k as f32 * TAU / 8.0;
                text_rot(s, x + cos(an) * o, y + sin(an) * o, size, r, INK.a(0.92 * a), font);
            }
            text_rot(s, x + size * 0.03, y + size * 0.1, size, r, INK.a(0.55 * a), font);
        }
        Fin::Neon(g) => {
            additive(true);
            glow(x, y, size * 0.8, g.a(0.18 * a));
            text_rot(s, x, y, size * 1.03, r, g.a(0.35 * a), font);
            additive(false);
        }
        Fin::Plain => {}
    }
    text_rot(s, x, y, size, r, col.a(a), font);
}

/// Soft shade behind a block of type so it reads on any sky.
fn shade(x0: f32, x1: f32, y: f32, h: f32, a: f32) {
    let n = (((x1 - x0) / (h * 1.1)) as i32).clamp(1, 14);
    for i in 0..=n {
        let x = x0 + (x1 - x0) * i as f32 / n as f32;
        blot(x, y, h * 1.25, INK.a(0.16 * a));
    }
}

// ------------------------------------------------------------------ layout

#[derive(Clone, Copy)]
struct P {
    x: f32,
    y: f32,
    s: f32,
    f: i32,
    w: f32,
}
const P0: P = P { x: 0.0, y: 0.0, s: 0.0, f: 0, w: 0.0 };
static mut PS: [P; 16] = [P0; 16];
static mut BOX: (f32, f32, f32, f32) = (0.0, 0.0, 0.0, 0.0);

/// Lays a line's words out in centred rows around (cx, cy); `sf(j)` gives word j's size and font.
fn flow(ln: &Ln, cx: f32, cy: f32, maxw: f32, lh: f32, track: f32, sf: &dyn Fn(usize) -> (f32, i32)) -> &'static [P] {
    unsafe {
        let mut row = [0usize; 16];
        let mut roww = [0.0f32; 8];
        let mut r = 0usize;
        let mut x = 0.0f32;
        for j in 0..ln.n {
            let (s, f) = sf(j);
            let w = wwidth(ln.i0 + j, f, s, track);
            let gap = if x > 0.0 { s * (0.3 + track * 3.0) } else { 0.0 };
            if x > 0.0 && x + gap + w > maxw && r < 7 {
                roww[r] = x;
                r += 1;
                x = 0.0;
            }
            let gap = if x > 0.0 { s * (0.3 + track * 3.0) } else { 0.0 };
            PS[j] = P { x: x + gap, y: 0.0, s, f, w };
            x += gap + w;
            row[j] = r;
        }
        roww[r] = x;
        let rows = r + 1;
        let mut b = (1e9f32, 1e9f32, -1e9f32, -1e9f32);
        for j in 0..ln.n {
            let rr = row[j];
            PS[j].x += cx - roww[rr] * 0.5;
            PS[j].y = cy + (rr as f32 - (rows as f32 - 1.0) * 0.5) * lh;
            b.0 = b.0.min(PS[j].x);
            b.2 = b.2.max(PS[j].x + PS[j].w);
            b.1 = b.1.min(PS[j].y - PS[j].s * 0.5);
            b.3 = b.3.max(PS[j].y + PS[j].s * 0.5);
        }
        BOX = b;
        &PS[..ln.n]
    }
}

// ------------------------------------------------------------------ a line on screen

struct Ln {
    li: usize,
    i0: usize,
    n: usize,
    t0: f32,
    out: f32,
    now: f32,
    /// 1 → 0 as the line leaves.
    a: f32,
}

impl Ln {
    fn t(&self, j: usize) -> f32 {
        WORDS[self.i0 + j].0
    }
    fn e(&self, j: usize) -> f32 {
        WORDS[self.i0 + j].1
    }
    fn wi(&self, j: usize) -> usize {
        self.i0 + j
    }
    /// 0..1 as word j comes in (it starts a hair early).
    fn k(&self, j: usize, dur: f32) -> f32 {
        prog(self.now, self.t(j) - 0.05, dur)
    }
    /// Through word j's singing, 0..1.
    fn sung(&self, j: usize) -> f32 {
        prog(self.now, self.t(j), (self.e(j) - self.t(j)).max(0.08))
    }
    /// 0..1 as the line leaves.
    fn gone(&self) -> f32 {
        prog(self.now, self.out - 0.3, 0.3)
    }
    fn last(&self) -> usize {
        self.n - 1
    }
}

/// Letter i of n in word j appears this long after the word starts (handwriting, typing).
fn letter_t(ln: &Ln, j: usize, i: usize, n: usize, part: f32) -> f32 {
    ln.t(j) + (ln.e(j) - ln.t(j)).max(0.1) * part * i as f32 / n.max(1) as f32
}

// ------------------------------------------------------------------ the styles

/// Chorus 1, the night still out: the words are a constellation, "darling" the star of it.
fn constellation(ln: &Ln) {
    const PTS: [(f32, f32); 6] = [(330.0, 196.0), (540.0, 140.0), (690.0, 214.0), (850.0, 150.0), (1060.0, 196.0), (1320.0, 144.0)];
    let a = ln.a;
    let lift = -24.0 * ln.gone();
    additive(true);
    for j in 1..6 {
        let k = prog(ln.now, ln.t(j) - 0.25, 0.3);
        let (p, q) = (PTS[j - 1], PTS[j]);
        let (x, y) = (lerp(p.0, q.0, k), lerp(p.1 - 36.0, q.1 - 36.0, k));
        line(p.0, p.1 - 36.0 + lift, x, y + lift, 1.5, CREAM.a(0.35 * a * (k > 0.0) as i32 as f32));
    }
    additive(false);
    for j in 0..6 {
        let (px, py) = PTS[j];
        let wi = ln.wi(j);
        let size = 40.0;
        let w = wwidth(wi, THIN, size, 0.08);
        let pop = ease_back(ln.k(j, 0.3));
        additive(true);
        sparkle(px, py - 36.0 + lift, 13.0 * pop, WHITE.a(a));
        glow(px, py - 36.0 + lift, 40.0 * pop, LILAC.a(0.4 * a));
        additive(false);
        let n = word(wi).len();
        each(wi, THIN, size, 0.08, |i, s, cx, _| {
            let k = prog(ln.now, letter_t(ln, j, i, n, 0.7), 0.2);
            glyph(s, px - w * 0.5 + cx, py + 8.0 * (1.0 - k) + lift, size, 0.0, CREAM, k * a, THIN, Fin::Shadow);
        });
    }
    // "darling"
    let j = 6;
    let wi = ln.wi(j);
    let size = 104.0;
    let w = wwidth(wi, CUTE, size, 0.0);
    let (x0, y) = (960.0 - w * 0.5, 330.0 + lift);
    if ln.now > ln.t(j) - 0.1 {
        let k = ease_out(ln.k(j, 0.5));
        additive(true);
        glow(960.0, y, 260.0 * k, HOT.a(0.25 * a));
        additive(false);
        each(wi, CUTE, size, 0.0, |i, s, cx, _| {
            let ki = prog(ln.now, ln.t(j) + i as f32 * 0.06, 0.4);
            let sc = ease_back(ki);
            let r = (1.0 - ease_out(ki)) * if i % 2 == 0 { -0.5 } else { 0.5 };
            glyph(s, x0 + cx, y - 30.0 * (1.0 - ki), size * sc, r, PINK.bright(0.25), a * clamp01(ki * 3.0), CUTE, Fin::Outline);
        });
        let hk = ease_back(prog(ln.now, ln.t(j) + 0.45, 0.4));
        heart_r(x0 + w + 40.0, y - 38.0, 22.0 * hk, 0.25, HOT.a(a));
    }
}

/// A storybook line, handwritten as it's sung; "story" in fairy-tale blackletter with a swash.
fn storybook(ln: &Ln) {
    let a = ln.a;
    let story = (0..ln.n).position(|j| word(ln.wi(j)).starts_with("story")).unwrap_or(99);
    let ps = flow(ln, 960.0, 250.0, 1100.0, 88.0, 0.0, &|j| if j == story { (84.0, TALE) } else { (56.0, HAND) });
    let b = unsafe { BOX };
    shade(b.0, b.2, (b.1 + b.3) * 0.5, (b.3 - b.1) * 0.6, a);
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        let n = word(wi).len();
        let col = if j == story { GOLD } else { CREAM };
        each(wi, p.f, p.s, 0.0, |i, s, cx, _| {
            let k = prog(ln.now, letter_t(ln, j, i, n, 0.8), 0.22);
            let r = (hash(wi as u32, i as u32) - 0.5) * 0.12 + (1.0 - ease_out(k)) * 0.4;
            glyph(s, p.x + cx, p.y - 10.0 * (1.0 - k), p.s * (0.5 + 0.5 * ease_back(k)), r, col, a * clamp01(k * 2.5), p.f, Fin::Shadow);
        });
        if j == story {
            let k = ease_out(prog(ln.now, ln.t(j), 0.8));
            let (p0, p1, p2, p3) = ((p.x - 20.0, p.y + 44.0), (p.x + p.w * 0.3, p.y + 74.0), (p.x + p.w * 0.7, p.y + 20.0), (p.x + p.w + 30.0, p.y + 46.0));
            let mut prev = p0;
            for i in 1..=24 {
                let f = i as f32 / 24.0;
                if f > k {
                    break;
                }
                let q = bez3(p0, p1, p2, p3, f);
                line(prev.0, prev.1, q.0, q.1, 3.0 * (1.0 - (f - 0.5).abs()), GOLD.a(a));
                prev = q;
            }
            additive(true);
            sparkle(prev.0, prev.1, 12.0 * k, WHITE.a(a * k));
            additive(false);
        }
    }
}

/// "a little longer": the last word stretches while it's held (wider every chorus).
fn stretch(ln: &Ln, v: usize) {
    let a = ln.a;
    let last = ln.last();
    // The lead-in words.
    let lead_font = [RIGHT, BOWLBY, KRONA][v];
    let lead_size = [56.0, 54.0, 48.0][v];
    let saved = Ln { n: last, ..*ln };
    let ps = flow(&saved, 960.0, 214.0, 1300.0, 70.0, 0.0, &|_| (lead_size, lead_font));
    for j in 0..last {
        let p = ps[j];
        let k = ease_back(ln.k(j, 0.25));
        each(ln.wi(j), p.f, p.s, 0.0, |_, s, cx, _| {
            glyph(s, p.x + cx, p.y - 14.0 * (1.0 - k), p.s * (0.7 + 0.3 * k), 0.0, CREAM, a * clamp01(k * 2.0), p.f, Fin::Shadow);
        });
    }
    // "longer"
    let wi = ln.wi(last);
    if ln.now < ln.t(last) - 0.05 {
        return;
    }
    let size = [92.0, 100.0, 104.0][v];
    let w = wwidth(wi, CUTE, size, 0.0);
    let max_w = [w * 1.9, w * 2.8, 1560.0][v];
    let held = ease_io(ln.sung(last));
    let spread = 1.0 + (max_w / w - 1.0) * held;
    let n = word(wi).len();
    let kk = if v > 0 { kick() } else { 0.0 };
    let cols = [PINK, HOT, PEACH, GOLD, AQUA, LILAC];
    each(wi, CUTE, size, 0.0, |i, s, cx, _| {
        let x = 960.0 + (cx - w * 0.5) * spread;
        let pop = ease_back(prog(ln.now, ln.t(last) + i as f32 * 0.03, 0.3));
        let bob = if v == 2 { 10.0 * sin(ln.now * 5.0 + i as f32 * 0.9) } else { 0.0 };
        let y = 318.0 + bob - 18.0 * kk * (i % 2) as f32;
        let col = if v == 2 { cols[i % 6] } else if v == 1 { HOT.bright(0.2) } else { PINK.bright(0.2) };
        let r = 0.08 * held * (i as f32 - (n as f32 - 1.0) * 0.5) / n as f32;
        glyph(s, x, y, size * pop * (1.0 + 0.06 * kk), r, col, a, CUTE, Fin::Outline);
    });
}

/// "'Cause when we're gone": "gone" goes (sparkles in chorus 1, shatters in 2, hearts in 3).
fn gone(ln: &Ln, v: usize) {
    let a = ln.a;
    let font = [RIGHT, BUNGEE, CUTE][v];
    let size = [62.0, 66.0, 70.0][v];
    let ps = flow(ln, 960.0, 260.0, 1300.0, 80.0, 0.0, &|_| (size, font));
    let last = ln.last();
    for j in 0..ln.n {
        let p = ps[j];
        let k = ease_back(ln.k(j, 0.25));
        let wi = ln.wi(j);
        let n = word(wi).len();
        each(wi, p.f, p.s, 0.0, |i, s, cx, _| {
            let (x, y) = (p.x + cx, p.y - 16.0 * (1.0 - k));
            if j != last {
                glyph(s, x, y, p.s * (0.6 + 0.4 * k), 0.0, CREAM, a * clamp01(k * 2.0), p.f, Fin::Shadow);
                return;
            }
            let d = prog(ln.now, ln.e(j) + 0.1 + i as f32 * 0.07, 1.0);
            let h1 = hash(wi as u32, i as u32 + 7);
            match v {
                0 => {
                    glyph(s, x, y - 50.0 * d, p.s, 0.0, LILAC.bright(0.4), a * k * (1.0 - d), p.f, Fin::Shadow);
                    if d > 0.0 && d < 1.0 {
                        additive(true);
                        sparkle(x + 30.0 * (h1 - 0.5) * d, y - 90.0 * d, 14.0 * (1.0 - d), WHITE.a(a));
                        additive(false);
                    }
                }
                1 => {
                    let r = (h1 - 0.5) * 5.0 * d;
                    let (dx, dy) = ((h1 - 0.5) * 520.0 * d, -180.0 * d + 520.0 * d * d);
                    glyph(s, x + dx, y + dy, p.s * (1.0 - 0.3 * d), r, HOT.bright(0.3), a * k * (1.0 - d), p.f, Fin::Outline);
                    if d > 0.0 && d < 1.0 {
                        star5(x + dx * 1.3, y + dy * 0.8 - 40.0, 10.0 * (1.0 - d), 0.45, r, GOLD.a(a * (1.0 - d)));
                    }
                }
                _ => {
                    glyph(s, x, y, p.s, 0.0, PINK.bright(0.3), a * k * (1.0 - clamp01(d * 2.0)), p.f, Fin::Outline);
                    if d > 0.0 && d < 1.0 {
                        heart(x + 20.0 * sin(ln.now * 3.0 + i as f32), y - 160.0 * ease_out(d), 16.0 * ease_back(clamp01(d * 3.0)), HOT.a(a * (1.0 - d * d)));
                    }
                }
            }
            let _ = n;
        });
    }
}

/// "Everything goes on": the hook, on its syllables (Ev-ery-thing).
fn everything(ln: &Ln, v: usize) {
    let a = ln.a;
    let size = [112.0, 140.0, 150.0][v];
    let y = [230.0, 220.0, 236.0][v];
    let wi = ln.wi(0);
    let w = wwidth(wi, CUTE, size, 0.0);
    let n = word(wi).len();
    let blow = if v == 1 { prog(ln.now, bar(73.0), 0.8) } else { 0.0 };
    let kk = if v >= 1 && crate::world::drums(ln.now) { kick() } else { 0.0 };
    let breathe = if v == 2 { 1.0 + 0.03 * sin(ln.now * 2.0) } else { 1.0 };
    let shade_a = a * (1.0 - blow);
    shade(960.0 - w * 0.5, 960.0 + w * 0.5, y + 50.0, 110.0, shade_a);
    let (t, e) = (ln.t(0), ln.e(0));
    each(wi, CUTE, size, 0.0, |i, s, cx, _| {
        let syl = if i < 2 { 0 } else if i < 5 { 1 } else { 2 };
        let ts = t + (e - t) * syl as f32 / 3.0 + i as f32 * 0.015;
        let k = prog(ln.now, ts - 0.04, 0.32);
        if k <= 0.0 {
            return;
        }
        let col = if i * 2 < n { PINK.mix(LILAC, i as f32 * 2.0 / n as f32) } else { LILAC.mix(AQUA, (i as f32 * 2.0 - n as f32) / n as f32) };
        let mut x = 960.0 - w * 0.5 + cx;
        let mut yy = y - 46.0 * (1.0 - ease_out(k));
        let mut r = (1.0 - ease_out(k)) * if syl == 1 { 0.4 } else { -0.4 };
        if blow > 0.0 {
            let h = hash(i as u32, 77);
            x += (x - 960.0) * 2.2 * blow;
            yy += (h - 0.5) * 300.0 * blow - 120.0 * blow;
            r += (h - 0.5) * 4.0 * blow;
        }
        glyph(s, x, yy, size * ease_back(k) * breathe * (1.0 + 0.05 * kk), r, col.bright(0.2), a * (1.0 - blow), CUTE, Fin::Outline);
        if k < 1.0 {
            additive(true);
            sparkle(x, yy - size * 0.5, 16.0 * (1.0 - k), WHITE.a(a));
            additive(false);
        }
    });
    if blow > 0.0 && blow < 1.0 {
        additive(true);
        for i in 0..24u32 {
            let an = i as f32 / 24.0 * TAU;
            let r = 80.0 + 900.0 * ease_out(blow);
            sparkle(960.0 + cos(an) * r, y + sin(an) * r * 0.55, 18.0 * (1.0 - blow), c([0xff9ad0u32, 0x9fe8ff, 0xffe08a][(i % 3) as usize]).a(1.0 - blow));
        }
        additive(false);
    }
    // "goes on"
    let gw = wwidth(ln.wi(1), RIGHT, 70.0, 0.0);
    let ow = wwidth(ln.wi(2), CUTE, 96.0, 0.0);
    let total = gw + 30.0 + ow;
    let gx = 960.0 - total * 0.5;
    let yy = y + [118.0, 136.0, 142.0][v];
    let gk = ease_back(ln.k(1, 0.3));
    each(ln.wi(1), RIGHT, 70.0, 0.0, |_, s, cx, _| {
        glyph(s, gx + cx, yy - 20.0 * (1.0 - gk), 70.0 * gk, 0.0, CREAM, a * clamp01(gk * 2.0) * (1.0 - blow), RIGHT, Fin::Shadow);
    });
    let ok = ease_back(ln.k(2, 0.35));
    if ok > 0.0 {
        let held = 1.0 + 0.16 * ease_io(ln.sung(2));
        let ox = gx + gw + 30.0;
        additive(true);
        let rk = prog(ln.now, ln.t(2), 1.2);
        ring(ox + ow * 0.5, yy, 40.0 + 220.0 * ease_out(rk), 3.0, GOLD.a(a * (1.0 - rk) * quiet()));
        glow(ox + ow * 0.5, yy, 150.0, GOLD.a(0.25 * a * ok));
        additive(false);
        each(ln.wi(2), CUTE, 96.0, 0.0, |_, s, cx, _| {
            let x = ox + ow * 0.5 + (cx - ow * 0.5) * held;
            glyph(s, x, yy, 96.0 * ok * held * breathe, 0.0, GOLD.bright(0.25), a * (1.0 - blow), CUTE, Fin::Outline);
        });
    }
}

/// "staring at the window": the line behind a window's glass.
fn window_line(ln: &Ln) {
    let a = ln.a * ease_out(prog(ln.now, ln.t0 - 0.35, 0.35));
    let (cx, cy, w, h) = (600.0, 252.0, 620.0, 210.0);
    plate(cx + 8.0, cy + 10.0, w + 28.0, h + 28.0, 0.0, 20.0, INK.a(0.25 * a));
    plate(cx, cy, w + 28.0, h + 28.0, 0.0, 20.0, c(0xfff6ee).a(0.95 * a));
    plate(cx, cy, w, h, 0.0, 10.0, c(0xcfe9ff).a(0.8 * a));
    // Panes and a streak of reflected light sliding over them.
    rect(cx - 3.0, cy - h * 0.5, 6.0, h, c(0xfff6ee).a(0.95 * a));
    rect(cx - w * 0.5, cy - 3.0, w, 6.0, c(0xfff6ee).a(0.95 * a));
    let sl = fract(ln.now * 0.35);
    let sx = cx - w * 0.5 + 60.0 + (w - 160.0) * sl;
    quad([(sx, cy - h * 0.5 + 6.0), (sx + 40.0, cy - h * 0.5 + 6.0), (sx - 20.0, cy + h * 0.5 - 6.0), (sx - 60.0, cy + h * 0.5 - 6.0)], WHITE.a(0.3 * a));
    // Curtains tied back.
    for side in [-1.0f32, 1.0] {
        let x = cx + side * (w * 0.5 + 6.0);
        quad([(x, cy - h * 0.5 - 16.0), (x - side * 70.0, cy - h * 0.5 - 16.0), (x - side * 14.0, cy + 10.0), (x, cy + h * 0.5 + 14.0)], c(0xffb3cc).a(0.95 * a));
        circle(x - side * 16.0, cy + 8.0, 6.0, HOT.a(a));
    }
    let ps = flow(ln, cx, cy, w - 70.0, 64.0, 0.0, &|j| if j == ln.last() { (58.0, CUTE) } else { (46.0, RIGHT) });
    for j in 0..ln.n {
        let p = ps[j];
        let k = ease_out(ln.k(j, 0.3));
        let col = if j == ln.last() { HOT.dark(0.1) } else { INK };
        each(ln.wi(j), p.f, p.s, 0.0, |_, s, cx2, _| glyph(s, p.x + cx2, p.y + 10.0 * (1.0 - k), p.s, 0.0, col, a * k, p.f, Fin::Plain));
    }
}

/// Words afloat: they bob like they're on water; "sea" sits on its own waves. v1 washes the
/// line in from the left like a wave.
fn afloat(ln: &Ln, v: usize) {
    let a = ln.a;
    let sea = (0..ln.n).position(|j| word(ln.wi(j)) == "sea").unwrap_or(99);
    let ps = flow(ln, 960.0, if v == 0 { 262.0 } else { 250.0 }, 1250.0, 92.0, 0.0, &|j| if j == sea { (104.0, CUTE) } else { (54.0, RIGHT) });
    let b = unsafe { BOX };
    shade(b.0, b.2, (b.1 + b.3) * 0.5, (b.3 - b.1) * 0.55, a);
    let mut gi = 0usize;
    for j in 0..ln.n {
        let p = ps[j];
        let k = if v == 1 { ease_out(prog(ln.now, ln.t(j) - 0.4, 0.45)) } else { ease_out(ln.k(j, 0.3)) };
        let wash = if v == 1 { -1100.0 * (1.0 - k) } else { 0.0 };
        let col = if j == sea { AQUA.bright(0.25) } else { CREAM };
        let fin = if j == sea { Fin::Outline } else { Fin::Shadow };
        each(ln.wi(j), p.f, p.s, 0.0, |_, s, cx, _| {
            let bob = 9.0 * sin(ln.now * 2.4 - (gi as f32) * 0.45);
            let r = 0.07 * cos(ln.now * 2.4 - (gi as f32) * 0.45);
            glyph(s, p.x + cx + wash, p.y + bob, p.s, r, col, a * clamp01(k * 1.5), p.f, fin);
            gi += 1;
        });
        if v == 1 && k > 0.0 && k < 1.0 {
            for f in 0..5 {
                let fy = p.y - 30.0 + f as f32 * 16.0;
                circle(p.x + p.w + wash + 20.0 + 10.0 * sin(f as f32 * 2.0 + ln.now * 8.0), fy, 7.0 - f as f32, WHITE.a(0.8 * a * (1.0 - k)));
            }
        }
        if j == sea && k > 0.0 {
            for wv in 0..3 {
                let y = p.y + 58.0 + wv as f32 * 12.0;
                let mut prev = (p.x - 30.0 + wash, y);
                for i in 1..=20 {
                    let x = p.x - 30.0 + (p.w + 60.0) * i as f32 / 20.0 + wash;
                    let q = (x, y + 6.0 * sin(x * 0.05 - ln.now * 4.0 + wv as f32));
                    line(prev.0, prev.1, q.0, q.1, 3.0 - wv as f32 * 0.7, AQUA.a(a * k * (0.9 - wv as f32 * 0.25)));
                    prev = q;
                }
            }
        }
    }
}

/// Each word a sticker, slapped on on its beat; the last word is the big one.
fn stickers(ln: &Ln, v: usize) {
    let a = ln.a;
    let last = ln.last();
    let plates = [PINK, LILAC, AQUA, GOLD, PEACH, c(0xb8f0c8)];
    let size = if v == 0 { 46.0 } else { 52.0 };
    let short = Ln { n: last, ..*ln };
    let ps = flow(&short, 960.0, if v == 0 { 205.0 } else { 172.0 }, 1250.0, 88.0, 0.0, &|_| (size, BOWLBY));
    let sn = if v == 1 { snare() } else { 0.0 };
    for j in 0..last {
        let p = ps[j];
        let wi = ln.wi(j);
        let k = ln.k(j, 0.18);
        if k <= 0.0 {
            continue;
        }
        let sc = 1.0 + 0.6 * (1.0 - ease_out(k));
        let r = (hash(wi as u32, 3) - 0.5) * 0.22 + 0.02 * sn * (hash(wi as u32, 4) - 0.5);
        let (cx, cy) = (p.x + p.w * 0.5, p.y);
        plate(cx + 5.0, cy + 7.0, (p.w + 40.0) * sc, (size * 1.25) * sc, r, 16.0, INK.a(0.35 * a * k));
        plate(cx, cy, (p.w + 40.0) * sc, (size * 1.25) * sc, r, 16.0, WHITE.a(a * k));
        plate(cx, cy, (p.w + 28.0) * sc, (size * 1.25 - 12.0) * sc, r, 12.0, plates[(wi + v) % plates.len()].a(a * k));
        each(wi, BOWLBY, size * sc, 0.0, |_, s, lx, _| {
            let (dx, dy) = rot(lx - p.w * sc * 0.5, 0.0, r);
            glyph(s, cx + dx, cy + dy, size * sc, r, INK, a * k, BOWLBY, Fin::Plain);
        });
    }
    // The last word: "everything" in rainbow letters, or "darling" on a big heart.
    let wi = ln.wi(last);
    let k = ln.k(last, 0.3);
    if k <= 0.0 {
        return;
    }
    let big = if v == 0 { 92.0 } else { 108.0 };
    let w = wwidth(wi, CUTE, big, 0.0);
    let (cx, cy) = (960.0, if v == 0 { 340.0 } else { 372.0 });
    if v == 1 {
        let hk = ease_back(k);
        additive(true);
        glow(cx, cy, 380.0 * hk, HOT.a(0.3 * a));
        additive(false);
        heart_r(cx, cy - 16.0, (w * 0.3) * hk * (1.0 + 0.06 * kick()), 0.0, HOT.a(0.92 * a));
        heart_r(cx - w * 0.1, cy - 46.0, w * 0.06 * hk, 0.0, WHITE.a(0.5 * a));
    }
    let cols = [HOT, PEACH, GOLD, c(0x8fe8a8), AQUA, LILAC];
    each(wi, CUTE, big, 0.0, |i, s, lx, _| {
        let ki = ease_back(prog(ln.now, ln.t(last) + i as f32 * 0.05, 0.3));
        let col = if v == 0 { cols[i % 6].bright(0.15) } else { WHITE };
        glyph(s, cx - w * 0.5 + lx, cy - 24.0 * (1.0 - ki), big * ki, (1.0 - ki) * 0.5, col, a, CUTE, Fin::Outline);
    });
}

/// "promises I can't keep": written on a sticky note; "keep" gets crossed out.
fn note(ln: &Ln) {
    let k0 = ease_back(prog(ln.now, ln.t0 - 0.4, 0.45));
    let a = ln.a * clamp01(k0 * 2.0);
    let (nx, ny, rr) = (1290.0, 262.0 - 40.0 * (1.0 - k0), -0.06 + 0.3 * (1.0 - k0));
    plate(nx + 8.0, ny + 12.0, 600.0, 230.0, rr, 6.0, INK.a(0.25 * a));
    plate(nx, ny, 600.0, 230.0, rr, 6.0, c(0xfff1a0).a(a));
    // The tape.
    let tp = rot(0.0, -118.0, rr);
    plate(nx + tp.0, ny + tp.1, 120.0, 30.0, rr + 0.05, 3.0, c(0xffc1d9).a(0.8 * a));
    let ps = flow(ln, 0.0, 0.0, 520.0, 70.0, 0.0, &|_| (50.0, HAND));
    let place = |x: f32, y: f32| {
        let (dx, dy) = rot(x, y, rr);
        (nx + dx, ny + dy)
    };
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        let n = word(wi).len();
        each(wi, HAND, p.s, 0.0, |i, s, cx, _| {
            let k = prog(ln.now, letter_t(ln, j, i, n, 0.8), 0.15);
            let (x, y) = place(p.x + cx, p.y);
            glyph(s, x, y, p.s * (0.6 + 0.4 * ease_back(k)), rr + (hash(wi as u32, i as u32) - 0.5) * 0.1, INK, a * clamp01(k * 2.0), HAND, Fin::Plain);
        });
        let w = word(wi);
        if w.starts_with("promises") {
            let k = ease_out(prog(ln.now, ln.t(j) + 0.2, 0.6));
            let mut prev = place(p.x, p.y + 30.0);
            for i in 1..=16 {
                let f = i as f32 / 16.0;
                if f > k {
                    break;
                }
                let q = place(p.x + p.w * f, p.y + 30.0 + if i % 2 == 0 { 4.0 } else { -3.0 });
                line(prev.0, prev.1, q.0, q.1, 3.0, HOT.a(a));
                prev = q;
            }
        }
        if w == "keep" {
            let k = ease_out(prog(ln.now, ln.e(j) + 0.1, 0.35));
            let (p0, p1) = (place(p.x - 10.0, p.y + 4.0), place(p.x - 10.0 + (p.w + 20.0) * k, p.y - 6.0));
            line(p0.0, p0.1, p1.0, p1.1, 5.0, c(0xe0405a).a(a * (k > 0.0) as i32 as f32));
        }
    }
    let hp = place(250.0, 80.0);
    heart_r(hp.0, hp.1, 14.0, rr - 0.3, HOT.a(a));
}

/// Thin, spaced-out type that fades at the edges. v0 "gone tomorrow", v1 "scared" (trembles
/// until "used to this"), v2 "leaving here" (each word drifts off down the lane).
fn ghost(ln: &Ln, v: usize) {
    let a = ln.a;
    let hy = horizon();
    let (font, size, track) = if v == 2 { (RIGHT, 54.0, 0.0) } else { (THIN, 48.0, 0.12) };
    let ps = flow(ln, 960.0, 258.0, 1400.0, 70.0, track, &|_| (size, font));
    let b = unsafe { BOX };
    shade(b.0, b.2, (b.1 + b.3) * 0.5, 40.0, a);
    let used = (0..ln.n).position(|j| word(ln.wi(j)) == "used").map(|j| ln.t(j)).unwrap_or(1e9);
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        let k = ease_out(ln.k(j, 0.5));
        let w = word(wi);
        let mut x0 = p.x;
        let mut y0 = p.y;
        let mut sc = 1.0;
        let mut al = a * k;
        if v == 0 && w == "tomorrow" {
            x0 += 90.0 * ease_io(prog(ln.now, ln.t(j), 2.0));
        }
        if v == 2 && j < ln.last() {
            let d = ease_in(prog(ln.now, ln.e(j) + 0.5, 2.4));
            x0 = lerp(x0, 960.0 - p.w * 0.1, d);
            y0 = lerp(y0, hy - 20.0, d);
            sc = 1.0 - 0.85 * d;
            al *= 1.0 - d * 0.8;
        }
        let trem = if v == 1 { 1.0 - sstep(used, used + 1.6, ln.now) } else { 0.0 };
        let col = if v == 1 { c(0xbfd8ff).mix(CREAM, 1.0 - trem) } else { CREAM };
        each(wi, font, size * sc, track, |i, s, cx, _| {
            let mut aa = al;
            if v == 0 && w == "gone" {
                aa *= 1.0 - prog(ln.now, ln.e(j) + hash(i as u32, 9) * 0.8, 0.5);
            }
            let jt = (ln.now * 14.0) as u32;
            let (jx, jy) = ((hash(i as u32 + wi as u32 * 7, jt) - 0.5) * 6.0 * trem, (hash(i as u32 + wi as u32 * 7, jt + 99) - 0.5) * 6.0 * trem);
            glyph(s, x0 + cx + jx, y0 + jy, size * sc, 0.0, col, aa * 0.92, font, Fin::Shadow);
        });
    }
}

/// "Won't the waves crash on?": the line rides a wave; "crash" tumbles, "on?" lands.
fn crash(ln: &Ln) {
    let a = ln.a;
    let ps = flow(ln, 900.0, 268.0, 1500.0, 80.0, 0.0, &|_| (66.0, BUNGEE));
    let ci = (0..ln.n).position(|j| word(ln.wi(j)) == "crash").unwrap_or(3);
    let mut gi = 0;
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        let k = ease_back(ln.k(j, 0.3));
        let crash_k = prog(ln.now, ln.t(ci), 0.7);
        each(wi, BUNGEE, p.s, 0.0, |i, s, cx, _| {
            let x = p.x + cx;
            let crest = -46.0 * sin(clamp01((x - 300.0) / 1100.0) * PI) * (1.0 - crash_k * 0.6);
            let roll = 10.0 * sin(ln.now * 3.0 - gi as f32 * 0.5);
            let mut y = p.y + crest + roll - 30.0 * (1.0 - k);
            let mut r = 0.06 * cos(ln.now * 3.0 - gi as f32 * 0.5);
            if j >= ci {
                let h = hash(i as u32, wi as u32);
                let d = ease_out(prog(ln.now, ln.t(j) + i as f32 * 0.03, 0.5));
                y += 70.0 * d;
                r += (h - 0.5) * 0.9 * d;
            }
            let col = if j >= ci { AQUA.bright(0.4) } else { CREAM };
            glyph(s, x, y, p.s * k.max(0.0), r, col, a * clamp01(k * 2.0), BUNGEE, Fin::Outline);
            gi += 1;
        });
    }
    // Spray when it crashes.
    let d = prog(ln.now, ln.t(ci), 1.0);
    if d > 0.0 && d < 1.0 {
        let p = ps[ci];
        for i in 0..18u32 {
            let an = -PI * (0.1 + 0.8 * hash(i, 1));
            let sp = 200.0 + 260.0 * hash(i, 2);
            let x = p.x + p.w * 0.5 + cos(an) * sp * d;
            let y = p.y + 40.0 + sin(an) * sp * d + 400.0 * d * d;
            circle(x, y, 7.0 * (1.0 - d) + 2.0, WHITE.a(a * (1.0 - d)));
        }
    }
}

/// "happy": the letters skip on the beat; hearts float off "happy".
fn hop(ln: &Ln) {
    let a = ln.a;
    let last = ln.last();
    let ps = flow(ln, 960.0, 250.0, 1300.0, 90.0, 0.0, &|j| if j == last { (100.0, CUTE) } else { (58.0, CUTE) });
    let b = beat() as f32;
    let mut gi = 0;
    for j in 0..ln.n {
        let p = ps[j];
        let k = ease_back(ln.k(j, 0.3));
        let col = if j == last { HOT.bright(0.25) } else { PINK.bright(0.35) };
        each(ln.wi(j), CUTE, p.s, 0.0, |_, s, cx, _| {
            let hopy = -16.0 * sin(PI * fract(b + gi as f32 * 0.1)).abs();
            glyph(s, p.x + cx, p.y + hopy - 30.0 * (1.0 - k), p.s * k, 0.0, col, a * clamp01(k * 2.0), CUTE, Fin::Outline);
            gi += 1;
        });
    }
    let p = ps[last];
    for i in 0..5u32 {
        let d = prog(ln.now, ln.t(last) + i as f32 * 0.15, 1.6);
        if d > 0.0 && d < 1.0 {
            let x = p.x + p.w * (0.1 + 0.2 * i as f32) + 20.0 * sin(ln.now * 4.0 + i as f32);
            heart(x, p.y - 60.0 - 130.0 * d, 12.0 + 6.0 * hash(i, 1), HOT.a(a * (1.0 - d)));
        }
    }
}

/// "As we pass the setting sun?": warm sunset type by the horizon; "setting sun" sets.
fn sunset(ln: &Ln) {
    let a = ln.a;
    let hy = horizon();
    let ps = flow(ln, 820.0, hy - 120.0, 1300.0, 80.0, 0.0, &|j| if j >= ln.n - 2 { (82.0, CUTE) } else { (58.0, RIGHT) });
    let cols = [GOLD, PEACH, PINK, HOT];
    let mut gi = 0;
    let total: usize = (0..ln.n).map(|j| word(ln.wi(j)).len()).sum();
    for j in 0..ln.n {
        let p = ps[j];
        let k = ease_out(ln.k(j, 0.35));
        each(ln.wi(j), p.f, p.s, 0.0, |i, s, cx, _| {
            let f = gi as f32 / total as f32 * 3.0;
            let col = cols[(f as usize).min(2)].mix(cols[(f as usize + 1).min(3)], fract(f)).bright(0.2);
            let mut y = p.y + 20.0 * (1.0 - k);
            let mut al = a * k;
            if j >= ln.n - 2 {
                let d = ease_in(prog(ln.now, ln.e(ln.last()) - 0.4 + (gi % 12) as f32 * 0.05 + i as f32 * 0.0, 1.4));
                y += 150.0 * d;
                al *= 1.0 - d;
            }
            glyph(s, p.x + cx, y, p.s, 0.0, col, al, p.f, Fin::Outline);
            gi += 1;
        });
    }
}

/// The overcast lines: grey type and a cloud ("overcast"), rain ("cry"), and a hush ("grieving").
fn rainy(ln: &Ln, v: usize) {
    let a = ln.a;
    let last = ln.last();
    let ps = flow(ln, 960.0, 262.0, 1300.0, 90.0, 0.0, &|j| match v {
        0 if j == last => (96.0, DRIP),
        1 if j == last => (104.0, DRIP),
        2 => (42.0, THIN),
        _ => (58.0, RIGHT),
    });
    let grey = c(0xd8deef);
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        let k = ln.k(j, if v == 2 { 0.7 } else { 0.35 });
        let col = if j == last && v < 2 { c(0x9fc0ff).mix(grey, 0.4) } else { grey };
        each(wi, p.f, p.s, 0.0, |i, s, cx, lw| {
            let (x, mut y) = (p.x + cx, p.y);
            let mut al = a * clamp01(k * 1.6);
            if v == 1 {
                // Letters fall in like drops.
                let kd = prog(ln.now, ln.t(j) - 0.25 + i as f32 * 0.04, 0.35);
                y -= 280.0 * (1.0 - ease_in(kd)) * (kd < 1.0) as i32 as f32;
                al = a * clamp01(kd * 3.0);
            }
            if v == 2 {
                y -= 10.0 * ease_out(k);
            }
            glyph(s, x, y, p.s, 0.0, col, al * if v == 2 { 0.85 } else { 1.0 }, p.f, if v == 2 { Fin::Shadow } else { Fin::Outline });
            if v == 1 && j == last && ln.now > ln.t(j) {
                for d in 0..2u32 {
                    let f = fract(ln.now * 0.7 + hash(i as u32, d));
                    circle(x + (hash(i as u32, d + 5) - 0.5) * lw * 0.6, y + p.s * 0.45 + 80.0 * f, 5.0 * (1.0 - f * 0.5), c(0x9fc0ff).a(a * (1.0 - f)));
                }
            }
        });
        if v == 0 && j == last {
            // A little cloud drifts over the word.
            let d = ease_io(prog(ln.now, ln.t(j), 1.6));
            let (x, y) = (p.x - 60.0 + (p.w + 60.0) * d, p.y - 54.0);
            ellipse(x, y + 6.0, 70.0, 22.0, c(0x8a90a8).a(0.9 * a * k));
            ellipse(x - 26.0, y - 6.0, 34.0, 26.0, c(0xa8aec4).a(0.95 * a * k));
            ellipse(x + 18.0, y - 12.0, 40.0, 32.0, c(0xb8bed4).a(0.95 * a * k));
        }
    }
}

/// Two halves of the line come in from either side and meet; a heart where they meet.
fn sides(ln: &Ln, v: usize) {
    let a = ln.a;
    let split = if v == 0 { 2 } else { 3 };
    let stay = (0..ln.n).position(|j| word(ln.wi(j)) == "stayed").unwrap_or(99);
    let ps = flow(ln, 960.0, 262.0, 1600.0, 80.0, 0.0, &|j| if j == stay { (80.0, CUTE) } else { (62.0, CUTE) });
    let gap = 70.0;
    for j in 0..ln.n {
        let p = ps[j];
        let left = j < split;
        let first = if left { 0 } else { split };
        let k = ease_out(prog(ln.now, ln.t(first) - 0.35, 0.6));
        let dx = if left { -gap - 900.0 * (1.0 - k) } else { gap + 900.0 * (1.0 - k) };
        let wk = ln.k(j, 0.3);
        let col = if j == stay { GOLD.bright(0.2) } else { CREAM };
        each(ln.wi(j), p.f, p.s, 0.0, |i, s, cx, _| {
            let wob = if j == stay { 0.12 * sin(ln.now * 6.0 + i as f32) * (1.0 - prog(ln.now, ln.e(j), 1.0)) } else { 0.0 };
            glyph(s, p.x + cx + dx, p.y, p.s, wob, col, a * k * clamp01(wk * 3.0 + 0.3), p.f, Fin::Outline);
        });
    }
    let side = ln.last();
    let hk = ease_back(prog(ln.now, ln.t(side), 0.4));
    let x = ps[split].x - gap * 0.0 - 0.0;
    let mx = (ps[split - 1].x + ps[split - 1].w + ps[split].x) * 0.5;
    let _ = x;
    if hk > 0.0 {
        additive(true);
        glow(mx, 262.0, 120.0 * hk, HOT.a(0.4 * a));
        additive(false);
        if v == 0 {
            heart(mx, 250.0, 26.0 * hk, HOT.a(a));
        } else {
            let m = ease_io(prog(ln.now, ln.t(side), 0.8));
            heart(mx - 36.0 * (1.0 - m), 250.0, 20.0 * hk, PINK.a(a));
            heart(mx + 36.0 * (1.0 - m), 250.0, 20.0 * hk, HOT.a(a));
        }
    }
}

/// A small cue ("I said:") that flies past the camera into the chorus.
fn cue(ln: &Ln) {
    let ps = flow(ln, 960.0, 300.0, 1200.0, 60.0, 0.0, &|_| (46.0, HAND));
    let fly = ease_in(prog(ln.now, ln.e(ln.last()) - 0.1, 0.45));
    for j in 0..ln.n {
        let p = ps[j];
        let k = ease_out(ln.k(j, 0.25));
        each(ln.wi(j), HAND, p.s, 0.0, |_, s, cx, _| {
            let x = 960.0 + (p.x + cx - 960.0) * (1.0 + 2.5 * fly);
            glyph(s, x, p.y + 60.0 * fly, p.s * (1.0 + 2.5 * fly), 0.0, CREAM, ln.a * k * (1.0 - fly), HAND, Fin::Shadow);
        });
    }
}

/// Chorus 2: the words fly up out of the tunnel to their places, with trails.
fn tunnel(ln: &Ln) {
    let a = ln.a;
    let hy = horizon();
    let story = (0..ln.n).position(|j| word(ln.wi(j)).starts_with("story")).unwrap_or(99);
    let ps = flow(ln, 960.0, 240.0, 1200.0, 86.0, 0.0, &|j| if j == story { (86.0, TALE) } else { (56.0, BOWLBY) });
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        for ghost in (0..3).rev() {
            let k = ease_out(prog(ln.now, ln.t(j) - 0.32 - ghost as f32 * 0.05, 0.36));
            if k <= 0.0 {
                continue;
            }
            let sc = 0.12 + 0.88 * k;
            let (ox, oy) = (lerp(960.0, p.x + p.w * 0.5, k), lerp(hy, p.y, k));
            let col = if j == story { GOLD } else { CREAM };
            let (al, fin) = if ghost == 0 { (a, Fin::Outline) } else { (a * 0.25 * (1.0 - k * 0.5), Fin::Plain) };
            let tint = if ghost == 0 { col } else { PINK };
            each(wi, p.f, p.s * sc, 0.0, |_, s, cx, _| {
                glyph(s, ox - p.w * sc * 0.5 + cx, oy, p.s * sc, 0.0, tint, al, p.f, fin);
            });
        }
    }
}

/// "All the vines that keep you tethered in your room": the line grows along a vine.
fn vine_line(ln: &Ln) {
    let a = ln.a;
    let (p0, p1, p2, p3) = ((230.0, 340.0), (620.0, 120.0), (1260.0, 430.0), (1690.0, 200.0));
    // Arc length table.
    let mut acc = [0.0f32; 33];
    let mut prev = p0;
    for i in 1..=32 {
        let q = bez3(p0, p1, p2, p3, i as f32 / 32.0);
        acc[i] = acc[i - 1] + ((q.0 - prev.0) * (q.0 - prev.0) + (q.1 - prev.1) * (q.1 - prev.1)).sqrt();
        prev = q;
    }
    let total_len = acc[32];
    let at = |d: f32| {
        let d = d.clamp(0.0, total_len);
        let mut i = 1;
        while i < 32 && acc[i] < d {
            i += 1;
        }
        let f = (i as f32 - 1.0 + (d - acc[i - 1]) / (acc[i] - acc[i - 1]).max(0.01)) / 32.0;
        let q = bez3(p0, p1, p2, p3, f);
        let q2 = bez3(p0, p1, p2, p3, (f + 0.01).min(1.0));
        (q, atan2(q2.1 - q.1, q2.0 - q.0), f)
    };
    // Lay the words along it.
    let size = 50.0;
    let space = size * 0.32;
    let mut widths = [0.0f32; 16];
    let mut total = 0.0;
    for j in 0..ln.n {
        widths[j] = wwidth(ln.wi(j), if j == ln.last() { CUTE } else { RIGHT }, if j == ln.last() { 64.0 } else { size }, 0.0);
        total += widths[j] + if j > 0 { space } else { 0.0 };
    }
    let start = (total_len - total) * 0.5;
    // The vine grows to the word being sung.
    let mut grow = 0.0f32;
    let mut d = start;
    for j in 0..ln.n {
        if ln.now >= ln.t(j) - 0.1 {
            grow = (d + widths[j] * ln.sung(j)) / total_len;
        }
        d += widths[j] + space;
    }
    let grow = grow.max(ease_out(prog(ln.now, ln.t0 - 0.6, 0.6)) * start / total_len);
    vine([p0, p1, p2, p3], grow * a.max(0.001).min(1.0) + (1.0 - a) * grow, 14.0, 9);
    let mut d = start;
    for j in 0..ln.n {
        let wi = ln.wi(j);
        let is_room = j == ln.last();
        let (font, sz) = if is_room { (CUTE, 64.0) } else { (RIGHT, size) };
        let k = ease_back(ln.k(j, 0.3));
        let tether = word(wi) == "tethered";
        let mut prev_pt: Option<(f32, f32)> = None;
        each(wi, font, sz, 0.0, |i, s, cx, _| {
            let ((x, y), r, _) = at(d + cx);
            let (nx, ny) = rot(0.0, -40.0, r);
            let (px, py) = (x + nx, y + ny);
            let col = if is_room { PINK.bright(0.3) } else { CREAM };
            glyph(s, px, py - 12.0 * (1.0 - k), sz * k, r, col, a * clamp01(k * 2.0), font, Fin::Shadow);
            if tether && k > 0.5 {
                if let Some((qx, qy)) = prev_pt {
                    line(qx, qy + 22.0, px, py + 22.0, 1.5, GOLD.a(a * 0.8));
                }
                circle(px, py + 22.0, 2.5, GOLD.a(a));
            }
            prev_pt = Some((px, py));
            let _ = i;
        });
        if is_room && k > 0.0 {
            // A little house drawn around "room".
            let ((x, y), r, _) = at(d + widths[j] * 0.5);
            let (nx, ny) = rot(0.0, -40.0, r);
            let (cx, cy) = (x + nx, y + ny);
            let hw = widths[j] * 0.5 + 22.0;
            let dk = ease_out(prog(ln.now, ln.t(j), 0.6));
            let pts = [(cx - hw, cy + 44.0), (cx - hw, cy - 34.0), (cx, cy - 34.0 - hw * 0.55), (cx + hw, cy - 34.0), (cx + hw, cy + 44.0), (cx - hw, cy + 44.0)];
            for s in 0..5 {
                let f = clamp01(dk * 5.0 - s as f32);
                if f <= 0.0 {
                    break;
                }
                let (u, v) = (pts[s], pts[s + 1]);
                line(u.0, u.1, lerp(u.0, v.0, f), lerp(u.1, v.1, f), 3.0, PINK.bright(0.4).a(a));
            }
        }
        d += widths[j] + space;
    }
}

/// "meet me in the daylight": the words rise out of the sea; "daylight" with sunbeams.
fn sunrise(ln: &Ln) {
    let a = ln.a;
    let hy = horizon();
    let last = ln.last();
    let ps = flow(ln, 960.0, 262.0, 1350.0, 90.0, 0.0, &|j| if j == last { (100.0, CUTE) } else { (58.0, RIGHT) });
    let p = ps[last];
    let rk = ease_out(prog(ln.now, ln.t(last) - 0.1, 0.8));
    if rk > 0.0 {
        additive(true);
        let (cx, cy) = (p.x + p.w * 0.5, p.y);
        for i in 0..14 {
            let an = ln.now * 0.25 + i as f32 * TAU / 14.0;
            let r = 420.0 * rk;
            let (w1, w2) = (an - 0.06, an + 0.06);
            quad_grad([(cx, cy), (cx + cos(w1) * r, cy + sin(w1) * r), (cx + cos(w2) * r, cy + sin(w2) * r), (cx, cy)], [GOLD.a(0.3 * a), GOLD.a(0.0), GOLD.a(0.0), GOLD.a(0.3 * a)]);
        }
        glow(cx, cy, 260.0 * rk, c(0xfff0c0).a(0.4 * a));
        additive(false);
    }
    for j in 0..ln.n {
        let p = ps[j];
        let k = ease_out(ln.k(j, 0.5));
        let col = if j == last { GOLD.bright(0.3) } else { CREAM };
        each(ln.wi(j), p.f, p.s, 0.0, |_, s, cx, _| {
            let y = lerp(hy + 40.0, p.y, k);
            glyph(s, p.x + cx, y, p.s, 0.0, col, a * clamp01(k * 1.5), p.f, Fin::Outline);
        });
    }
}

/// "Like we did before?": a polaroid drops in, the line handwritten on its margin.
fn polaroid(ln: &Ln) {
    let k0 = ease_back(prog(ln.now, ln.t0 - 0.4, 0.5));
    let a = ln.a * clamp01(k0 * 2.0);
    let (px, py, rr) = (300.0, 276.0 - 260.0 * (1.0 - k0), -0.07 - 0.5 * (1.0 - k0));
    let at = |x: f32, y: f32| {
        let (dx, dy) = rot(x, y, rr);
        (px + dx, py + dy)
    };
    plate(px + 10.0, py + 14.0, 340.0, 380.0, rr, 4.0, INK.a(0.3 * a));
    plate(px, py, 340.0, 380.0, rr, 4.0, c(0xfffdf8).a(a));
    // The picture: a little sky over the sea with a sun, and two hearts.
    let corners = [at(-150.0, -170.0), at(150.0, -170.0), at(150.0, 80.0), at(-150.0, 80.0)];
    quad_grad(corners, [c(0x8fc8ff).a(a), c(0xffb3d1).a(a), c(0xffd8a0).a(a), c(0x9fd0ff).a(a)]);
    let s0 = at(60.0, -40.0);
    circle(s0.0, s0.1, 34.0, c(0xfff4d6).a(a));
    let sea = [at(-150.0, 20.0), at(150.0, 20.0), at(150.0, 80.0), at(-150.0, 80.0)];
    quad(sea, c(0x5aa0e8).a(a));
    let h1 = at(-60.0, -10.0);
    let h2 = at(-20.0, -16.0);
    heart_r(h1.0, h1.1, 14.0, rr, HOT.a(a));
    heart_r(h2.0, h2.1, 11.0, rr, PINK.a(a));
    let ps = flow(ln, 0.0, 0.0, 300.0, 46.0, 0.0, &|_| (40.0, HAND));
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        let n = word(wi).len();
        each(wi, HAND, p.s, 0.0, |i, s, cx, _| {
            let k = prog(ln.now, letter_t(ln, j, i, n, 0.8), 0.15);
            let (x, y) = at(p.x + cx, p.y + 128.0);
            glyph(s, x, y, p.s, rr, INK, a * k, HAND, Fin::Plain);
        });
    }
}

/// "on my shoulder" leans in; "suffering ... anymore" shakes, then calms and warms.
fn lean(ln: &Ln, v: usize) {
    let a = ln.a;
    let last = ln.last();
    let suf = (0..ln.n).position(|j| word(ln.wi(j)) == "suffering").unwrap_or(99);
    let ps = flow(ln, 960.0, 262.0, 1300.0, 86.0, 0.0, &|j| if j == last { (88.0, CUTE) } else { (58.0, RIGHT) });
    let calm_t = ln.t(last);
    let warm = ease_io(prog(ln.now, calm_t, 1.0));
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        let k = ease_out(ln.k(j, 0.35));
        let lean_r = if v == 0 { 0.16 * ease_io(prog(ln.now, ln.t(j), 0.8)) * (j as f32 / ln.n as f32 + 0.3) } else { 0.0 };
        let float = if v == 1 { -26.0 * warm } else { 0.0 };
        let col = if v == 0 {
            if j == last { PINK.bright(0.3) } else { CREAM }
        } else if j == suf {
            c(0x9aa0b8).mix(GOLD, warm)
        } else if j == last {
            GOLD.bright(0.3)
        } else {
            CREAM
        };
        each(wi, p.f, p.s, 0.0, |i, s, cx, _| {
            let shake = if v == 1 && j == suf { (1.0 - warm) * 5.0 } else { 0.0 };
            let jt = (ln.now * 16.0) as u32;
            let jx = (hash(i as u32, jt) - 0.5) * shake;
            let (dx, dy) = rot(cx - p.w * 0.5, 0.0, lean_r);
            glyph(s, p.x + p.w * 0.5 + dx + jx, p.y + dy + float + 14.0 * (1.0 - k), p.s, lean_r, col, a * k, p.f, Fin::Outline);
        });
    }
    let p = ps[last];
    let hk = ease_back(prog(ln.now, ln.t(last) + 0.2, 0.4));
    if v == 0 && hk > 0.0 {
        heart_r(p.x + p.w + 30.0, p.y - 40.0, 18.0 * hk, 0.3, HOT.a(a));
    }
    if v == 1 && warm > 0.0 {
        additive(true);
        for i in 0..10u32 {
            let d = fract(ln.now * 0.5 + hash(i, 1));
            sparkle(p.x - 400.0 + 900.0 * hash(i, 2), p.y + 40.0 - 160.0 * d, 9.0 * (1.0 - d), GOLD.a(a * warm * (1.0 - d)));
        }
        additive(false);
    }
}

/// Speech bubbles: hers on the left (white), his answer on the right (pink).
fn bubble(ln: &Ln, v: usize) {
    let k0 = ease_back(prog(ln.now, ln.t0 - 0.3, 0.4));
    let a = ln.a * clamp01(k0 * 2.0);
    let (cx, cy) = if v == 0 { (620.0, 230.0) } else { (1290.0, 290.0) };
    let ps = flow(ln, cx, cy, 520.0, 62.0, 0.0, &|j| if v == 1 && j == ln.last() { (60.0, CUTE) } else { (46.0, RIGHT) });
    let b = unsafe { BOX };
    let (w, h) = ((b.2 - b.0 + 70.0) * k0, (b.3 - b.1 + 50.0) * k0);
    let fill = if v == 0 { c(0xfffdf8) } else { c(0xffb3cc) };
    let tail = if v == 0 { [(cx - w * 0.3, cy + h * 0.4), (cx - w * 0.12, cy + h * 0.4), (cx - w * 0.42, cy + h * 0.5 + 40.0), (cx - w * 0.42, cy + h * 0.5 + 40.0)] } else { [(cx + w * 0.12, cy + h * 0.4), (cx + w * 0.3, cy + h * 0.4), (cx + w * 0.42, cy + h * 0.5 + 40.0), (cx + w * 0.42, cy + h * 0.5 + 40.0)] };
    plate(cx + 6.0, cy + 9.0, w, h, 0.0, 36.0, INK.a(0.25 * a));
    quad(tail, fill.a(a));
    plate(cx, cy, w, h, 0.0, 36.0, fill.a(a));
    for j in 0..ln.n {
        let p = ps[j];
        let k = ease_back(ln.k(j, 0.25));
        let col = if v == 1 && j == ln.last() { HOT.dark(0.15) } else { INK };
        each(ln.wi(j), p.f, p.s, 0.0, |_, s, lx, _| glyph(s, p.x + lx, p.y - 8.0 * (1.0 - k), p.s * k, 0.0, col, a * clamp01(k * 2.0), p.f, Fin::Plain));
    }
    if v == 1 {
        let hk = ease_back(prog(ln.now, ln.e(ln.last()), 0.4));
        heart(b.2 + 30.0, b.1 - 4.0, 14.0 * hk, HOT.a(a));
    }
}

/// "I told you to forget me": handwritten, and "forget me" is rubbed out right behind the pen.
fn erase(ln: &Ln) {
    let a = ln.a;
    let ps = flow(ln, 960.0, 262.0, 1300.0, 80.0, 0.0, &|_| (62.0, HAND));
    let fi = (0..ln.n).position(|j| word(ln.wi(j)) == "forget").unwrap_or(99);
    let b = unsafe { BOX };
    shade(b.0, b.2, 262.0, 40.0, a);
    // The eraser follows the singing over "forget me", a beat behind.
    let ex = if fi < ln.n {
        let t0 = ln.t(fi) + 0.45;
        let t1 = ln.e(ln.last()) + 0.5;
        let k = prog(ln.now, t0, t1 - t0);
        let x0 = ps[fi].x - 10.0;
        let x1 = ps[ln.last()].x + ps[ln.last()].w + 10.0;
        if k > 0.0 { lerp(x0, x1, k) } else { -1e9 }
    } else {
        -1e9
    };
    for j in 0..ln.n {
        let p = ps[j];
        let wi = ln.wi(j);
        let n = word(wi).len();
        each(wi, HAND, p.s, 0.0, |i, s, cx, _| {
            let k = prog(ln.now, letter_t(ln, j, i, n, 0.8), 0.15);
            let x = p.x + cx;
            let rubbed = j >= fi && x < ex;
            glyph(s, x, p.y, p.s, (hash(wi as u32, i as u32) - 0.5) * 0.1, CREAM, if rubbed { 0.0 } else { a * k }, HAND, Fin::Shadow);
        });
    }
    if ex > -1e8 && ln.now < ln.e(ln.last()) + 0.6 {
        plate(ex, 268.0, 70.0, 40.0, -0.3, 8.0, c(0xff9fb8).a(a));
        plate(ex + 12.0, 264.0, 34.0, 42.0, -0.3, 6.0, c(0x7fb0ff).a(a));
        for i in 0..4u32 {
            circle(ex - 20.0 - 18.0 * hash(i, (ln.now * 10.0) as u32), 290.0 + 14.0 * hash(i, 3), 3.0, CREAM.a(0.6 * a));
        }
    }
}

/// Chorus 3: neon signs flickering on in the golden dusk; "darling" in pink with a heart.
fn neon(ln: &Ln) {
    let a = ln.a;
    let last = ln.last();
    let short = Ln { n: last, ..*ln };
    let ps = flow(&short, 960.0, 196.0, 1350.0, 84.0, 0.0, &|_| (56.0, NEON));
    let flick = |t0: f32, seed: u32| {
        let d = ln.now - t0;
        if d < 0.0 {
            0.0
        } else if d > 0.3 {
            1.0
        } else {
            (hash(seed, (ln.now * 40.0) as u32) > 0.45) as i32 as f32
        }
    };
    let b = unsafe { BOX };
    let board = ease_out(prog(ln.now, ln.t0 - 0.3, 0.3)) * a;
    plate((b.0 + b.2) * 0.5, (b.1 + b.3) * 0.5, b.2 - b.0 + 70.0, b.3 - b.1 + 44.0, 0.0, 18.0, c(0x1a1030).a(0.82 * board));
    plate((b.0 + b.2) * 0.5, (b.1 + b.3) * 0.5, b.2 - b.0 + 58.0, b.3 - b.1 + 32.0, 0.0, 14.0, c(0x2a1a48).a(0.9 * board));
    for j in 0..last {
        let p = ps[j];
        let f = flick(ln.t(j) - 0.04, ln.wi(j) as u32);
        each(ln.wi(j), NEON, p.s, 0.0, |_, s, cx, _| glyph(s, p.x + cx, p.y, p.s, 0.0, GOLD.bright(0.4), a * f, NEON, Fin::Neon(GOLD)));
    }
    let wi = ln.wi(last);
    let f = flick(ln.t(last) - 0.04, 999);
    let size = 108.0;
    let w = wwidth(wi, NEON, size, 0.0);
    let (cx, cy) = (960.0, 352.0);
    let db = ease_out(prog(ln.now, ln.t(last) - 0.3, 0.3)) * a;
    plate(cx, cy, w + 80.0, size * 1.1, 0.0, 22.0, c(0x1a1030).a(0.82 * db));
    plate(cx, cy, w + 66.0, size * 1.1 - 14.0, 0.0, 18.0, c(0x2a1a48).a(0.9 * db));
    if f > 0.0 {
        additive(true);
        heart_r(cx + w * 0.5 + 60.0, cy - 30.0, 26.0, 0.2, HOT.a(0.7 * a * f));
        glow(cx, cy, w * 0.7, HOT.a(0.2 * a * f));
        additive(false);
    }
    each(wi, NEON, size, 0.0, |_, s, lx, _| glyph(s, cx - w * 0.5 + lx, cy, size, 0.0, PINK.bright(0.45), a * f, NEON, Fin::Neon(HOT)));
}

/// Chorus 3: a typographic stack down the left, word by word.
fn stack(ln: &Ln) {
    let a = ln.a;
    // Rows: "Don't look for me" / "I'm just a" / "story" / "you've been told".
    let rows: [(usize, usize, f32, i32, f32); 4] = [(0, 4, 52.0, KRONA, 0.0), (4, 3, 46.0, RIGHT, 0.0), (7, 1, 112.0, TALE, 0.0), (8, 3, 52.0, KRONA, 0.0)];
    let x0 = 210.0;
    let mut y = 182.0;
    for i in 0..5 {
        blot(380.0 + 90.0 * (i % 2) as f32, 170.0 + 70.0 * i as f32, 230.0, INK.a(0.22 * a));
    }
    for &(j0, n, size, font, _) in rows.iter() {
        let mut x = x0;
        for j in j0..(j0 + n).min(ln.n) {
            let wi = ln.wi(j);
            let k = ease_out(ln.k(j, 0.3));
            let col = if font == TALE { GOLD.bright(0.2) } else { CREAM };
            let ww = wwidth(wi, font, size, 0.0);
            each(wi, font, size, 0.0, |_, s, cx, _| glyph(s, x + cx - 90.0 * (1.0 - k), y, size, 0.0, col, a * k, font, Fin::Outline));
            x += ww + size * 0.45;
        }
        y += size * 0.62 + 46.0;
    }
}

// ------------------------------------------------------------------ the director

fn style(ln: &Ln) {
    match ln.li {
        0 => constellation(ln),
        1 => storybook(ln),
        2 => stretch(ln, 0),
        3 => gone(ln, 0),
        4 => everything(ln, 0),
        5 => window_line(ln),
        6 => afloat(ln, 0),
        7 => stickers(ln, 0),
        8 => note(ln),
        9 => ghost(ln, 0),
        10 => crash(ln),
        11 => hop(ln),
        12 => sunset(ln),
        13 => rainy(ln, 0),
        14 => rainy(ln, 1),
        15 => rainy(ln, 2),
        16 => sides(ln, 0),
        17 => cue(ln),
        18 => stickers(ln, 1),
        19 => tunnel(ln),
        20 => stretch(ln, 1),
        21 => gone(ln, 1),
        22 => everything(ln, 1),
        23 => ghost(ln, 1),
        24 => vine_line(ln),
        25 => ghost(ln, 2),
        26 => afloat(ln, 1),
        27 => sunrise(ln),
        28 => polaroid(ln),
        29 => lean(ln, 0),
        30 => lean(ln, 1),
        31 => bubble(ln, 0),
        32 => bubble(ln, 1),
        33 => erase(ln),
        34 => sides(ln, 1),
        35 => cue(ln),
        36 => neon(ln),
        37 => stack(ln),
        38 => stretch(ln, 2),
        39 => gone(ln, 2),
        _ => everything(ln, 2),
    }
}

pub fn draw() {
    let now = time() as f32;
    for (li, &(i0, n, t0, _t1, out)) in LINES.iter().enumerate() {
        if now < t0 - 0.7 || now > out {
            continue;
        }
        let mut ln = Ln { li, i0, n, t0, out, now, a: 1.0 };
        ln.a = 1.0 - ln.gone();
        style(&ln);
    }
    additive(false);
}
