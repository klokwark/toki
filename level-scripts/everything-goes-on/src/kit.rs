//! Maths, colours and the shapes everything is drawn from.
use toki_script::*;

pub const TAU: f32 = core::f32::consts::TAU;
pub const PI: f32 = core::f32::consts::PI;
pub const OFF: f32 = 0.4478;
pub const BAR: f32 = 60.0 / 157.0 * 4.0;
/// Where balls launch (lane units).
pub const LEN: f32 = 3.3;

pub const fn bar(b: f32) -> f32 {
    OFF + b * BAR
}
/// Bars since the first beat.
pub fn bars(t: f32) -> f32 {
    (t - OFF) / BAR
}

pub fn fract(x: f32) -> f32 {
    x - x.floor()
}
pub fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
pub fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}
pub fn sstep(a: f32, b: f32, x: f32) -> f32 {
    let k = clamp01((x - a) / (b - a));
    k * k * (3.0 - 2.0 * k)
}
/// 1 inside [a, b], easing in over `fi` and out over `fo` seconds.
pub fn window(t: f32, a: f32, b: f32, fi: f32, fo: f32) -> f32 {
    sstep(a - fi, a, t) * (1.0 - sstep(b - fo, b, t))
}
/// 0..1 over `dur` seconds from `t0`.
pub fn prog(t: f32, t0: f32, dur: f32) -> f32 {
    clamp01((t - t0) / dur)
}
pub fn ease_out(k: f32) -> f32 {
    let k = clamp01(k);
    1.0 - (1.0 - k) * (1.0 - k) * (1.0 - k)
}
pub fn ease_in(k: f32) -> f32 {
    let k = clamp01(k);
    k * k * k
}
pub fn ease_io(k: f32) -> f32 {
    sstep(0.0, 1.0, k)
}
/// Overshoots a little, then settles (a pop).
pub fn ease_back(k: f32) -> f32 {
    let k = clamp01(k);
    let s = 2.2;
    let k1 = k - 1.0;
    1.0 + (s + 1.0) * k1 * k1 * k1 + s * k1 * k1
}

pub fn hash(i: u32, k: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9E37_79B1) ^ k.wrapping_mul(0x85EB_CA77) ^ 0x2545_F491;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0x00FF_FFFF) as f32 / 16_777_216.0
}

pub fn quiet() -> f32 {
    if calm() {
        0.45
    } else {
        1.0
    }
}

// ------------------------------------------------------------------ colour

#[derive(Clone, Copy)]
pub struct C {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

pub const fn c(hex: u32) -> C {
    C { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0 }
}

impl C {
    pub fn mix(self, o: C, k: f32) -> C {
        C { r: self.r + (o.r - self.r) * k, g: self.g + (o.g - self.g) * k, b: self.b + (o.b - self.b) * k }
    }
    pub fn bright(self, k: f32) -> C {
        self.mix(c(0xffffff), k)
    }
    pub fn dark(self, k: f32) -> C {
        self.mix(c(0x000000), k)
    }
    pub fn lum(self) -> f32 {
        0.3 * self.r + 0.59 * self.g + 0.11 * self.b
    }
    pub fn a(self, a: f32) -> u32 {
        let q = |v: f32| (clamp01(v) * 255.0) as u32;
        (q(self.r) << 24) | (q(self.g) << 16) | (q(self.b) << 8) | q(a)
    }
}

pub fn unpack(v: i32) -> C {
    let v = v as u32;
    C { r: ((v >> 24) & 255) as f32 / 255.0, g: ((v >> 16) & 255) as f32 / 255.0, b: ((v >> 8) & 255) as f32 / 255.0 }
}

pub const WHITE: C = c(0xffffff);
pub const CREAM: C = c(0xfff6ee);
pub const INK: C = c(0x1d1846);
pub const PINK: C = c(0xff8fb8);
pub const HOT: C = c(0xff5c93);
pub const LILAC: C = c(0xc9b6ff);
pub const AQUA: C = c(0x8fe8ff);
pub const GOLD: C = c(0xffd36b);
pub const PEACH: C = c(0xffb38a);

// ------------------------------------------------------------------ shapes

pub fn rot(x: f32, y: f32, a: f32) -> (f32, f32) {
    let (s, co) = (sin(a), cos(a));
    (x * co - y * s, x * s + y * co)
}

/// A filled ellipse, turned by `r` radians.
pub fn ellipse_r(x: f32, y: f32, rx: f32, ry: f32, r: f32, col: u32) {
    let n = if rx.max(ry) > 60.0 { 24 } else if rx.max(ry) > 14.0 { 16 } else { 10 };
    let (sr, cr) = (sin(r), cos(r));
    let pt = |i: usize| {
        let a = i as f32 / n as f32 * TAU;
        let (ex, ey) = (cos(a) * rx, sin(a) * ry);
        (x + ex * cr - ey * sr, y + ex * sr + ey * cr)
    };
    let mut i = 0;
    while i < n {
        quad([(x, y), pt(i), pt(i + 1), pt(i + 2)], col);
        i += 2;
    }
}
pub fn ellipse(x: f32, y: f32, rx: f32, ry: f32, col: u32) {
    ellipse_r(x, y, rx, ry, 0.0, col);
}

/// A polygon, filled as a fan from its first point (fine for the shapes here: each is
/// star-shaped around its first point).
pub fn poly(p: &[(f32, f32)], col: u32) {
    let mut i = 1;
    while i + 1 < p.len() {
        let d = if i + 2 < p.len() { p[i + 2] } else { p[i + 1] };
        quad([p[0], p[i], p[i + 1], d], col);
        i += 2;
    }
}

/// A gradient band from y0 (colour a) to y1 (colour b), full width.
pub fn vgrad(x0: f32, x1: f32, y0: f32, y1: f32, a: u32, b: u32) {
    quad_grad([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], [a, a, b, b]);
}

/// The cover's four-point sparkle.
pub fn sparkle(x: f32, y: f32, s: f32, col: u32) {
    let w = s * 0.17;
    quad([(x, y - s), (x + w, y), (x, y + s), (x - w, y)], col);
    quad([(x - s, y), (x, y - w), (x + s, y), (x, y + w)], col);
}

pub fn heart(x: f32, y: f32, s: f32, col: u32) {
    heart_r(x, y, s, 0.0, col);
}
pub fn heart_r(x: f32, y: f32, s: f32, r: f32, col: u32) {
    let p = |dx: f32, dy: f32| {
        let (a, b) = rot(dx * s, dy * s, r);
        (x + a, y + b)
    };
    let (l, rr) = (p(-0.5, -0.25), p(0.5, -0.25));
    circle(l.0, l.1, s * 0.56, col);
    circle(rr.0, rr.1, s * 0.56, col);
    quad([p(-1.04, -0.1), p(1.04, -0.1), p(0.0, 1.05), p(0.0, 1.05)], col);
}

pub fn star5(x: f32, y: f32, r: f32, inner: f32, a0: f32, col: u32) {
    circle(x, y, r * inner * 1.02, col);
    for k in 0..5 {
        let a = a0 + k as f32 * TAU / 5.0 - PI / 2.0;
        let (b1, b2) = (a - TAU / 10.0, a + TAU / 10.0);
        quad([(x + cos(a) * r, y + sin(a) * r), (x + cos(b1) * r * inner, y + sin(b1) * r * inner), (x, y), (x + cos(b2) * r * inner, y + sin(b2) * r * inner)], col);
    }
}

/// A star's outline (Star Guardian's sigil), in lines.
pub fn star_line(x: f32, y: f32, r: f32, a0: f32, w: f32, col: u32) {
    let pt = |k: i32| {
        let a = a0 + k as f32 * TAU / 5.0 - PI / 2.0;
        (x + cos(a) * r, y + sin(a) * r)
    };
    for k in 0..5 {
        let (p, q) = (pt(k), pt(k + 2));
        line(p.0, p.1, q.0, q.1, w, col);
    }
}

/// A rounded rectangle centred on (x, y), turned by `r`.
pub fn plate(x: f32, y: f32, w: f32, h: f32, r: f32, rad: f32, col: u32) {
    let rad = rad.min(w * 0.5).min(h * 0.5);
    let p = |dx: f32, dy: f32| {
        let (a, b) = rot(dx, dy, r);
        (x + a, y + b)
    };
    let (hw, hh) = (w * 0.5, h * 0.5);
    quad([p(-hw + rad, -hh), p(hw - rad, -hh), p(hw - rad, hh), p(-hw + rad, hh)], col);
    quad([p(-hw, -hh + rad), p(-hw + rad, -hh + rad), p(-hw + rad, hh - rad), p(-hw, hh - rad)], col);
    quad([p(hw - rad, -hh + rad), p(hw, -hh + rad), p(hw, hh - rad), p(hw - rad, hh - rad)], col);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let q = p(sx * (hw - rad), sy * (hh - rad));
        circle(q.0, q.1, rad, col);
    }
}

/// A non-additive soft blot (shade, haze behind type).
pub fn blot(x: f32, y: f32, r: f32, col: u32) {
    glow(x, y, r, col);
}

/// A cubic Bézier point.
pub fn bez3(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), k: f32) -> (f32, f32) {
    let u = 1.0 - k;
    let (a, b, cc, d) = (u * u * u, 3.0 * u * u * k, 3.0 * u * k * k, k * k * k);
    (a * p0.0 + b * p1.0 + cc * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + cc * p2.1 + d * p3.1)
}

/// A leaf: a pointed ellipse turned along `a`.
pub fn leaf(x: f32, y: f32, s: f32, a: f32, col: u32) {
    let tip = rot(s, 0.0, a);
    let side = rot(s * 0.45, s * 0.28, a);
    let side2 = rot(s * 0.45, -s * 0.28, a);
    quad([(x, y), (x + side.0, y + side.1), (x + tip.0, y + tip.1), (x + side2.0, y + side2.1)], col);
}

/// A little five-petal flower.
pub fn flower(x: f32, y: f32, s: f32, spin: f32, petal: u32, mid: u32) {
    for k in 0..5 {
        let a = spin + k as f32 * TAU / 5.0;
        circle(x + cos(a) * s * 0.55, y + sin(a) * s * 0.55, s * 0.45, petal);
    }
    circle(x, y, s * 0.32, mid);
}
