//! The Toki logo, drawn procedurally (same geometry as website/assets/logo.svg)
//! so it can assemble on the beat and breathe with the music.
//! Variant 0 = wordmark, 1 = mark (ball + paddle) for small spots.

use crate::gfx::draw;
use crate::gfx::Gfx;
use crate::util::*;
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

const FUCHSIA: Color = Color { r: 1.0, g: 0.31, b: 0.85, a: 1.0 };
const VIOLET: Color = Color { r: 0.49, g: 0.30, b: 1.0, a: 1.0 };
const INK_TOP: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
const INK_BOT: Color = Color { r: 0.85, g: 0.81, b: 1.0, a: 1.0 };
const SHADOW: Color = Color { r: 0.14, g: 0.06, b: 0.25, a: 1.0 };
/// tan(12°): the italic slant of the lettering.
const SLANT: f32 = 0.2126;

fn appear(k: f32, delay: f32, dur: f32) -> f32 {
    clamp01((k - delay) / dur)
}

/// Maps logo design space (0..1064 x 0..372, y down) to the screen.
struct Xf {
    c: Vec2,
    s: f32,
}

impl Xf {
    fn p(&self, x: f32, y: f32) -> Vec2 {
        let sx = x - SLANT * y;
        self.c + vec2(sx - 500.0, y - 186.0) * self.s
    }
}

fn vtx(p: Vec2, c: Color) -> Vertex {
    Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, c)
}

/// Convex polygon in design space, vertical ink gradient.
fn shape(xf: &Xf, pts: &[(f32, f32)], off: Vec2, fill: Option<Color>, a: f32) {
    let verts: Vec<Vertex> = pts
        .iter()
        .map(|(x, y)| {
            let col = fill.unwrap_or_else(|| mix(INK_TOP, INK_BOT, (y / 300.0).clamp(0.0, 1.0)));
            vtx(xf.p(x + off.x, y + off.y), alpha(col, a))
        })
        .collect();
    let mut idx = Vec::new();
    for i in 1..pts.len() as u16 - 1 {
        idx.extend_from_slice(&[0, i, i + 1]);
    }
    draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
}

fn rect(xf: &Xf, x: f32, y: f32, w: f32, h: f32, off: Vec2, fill: Option<Color>, a: f32) {
    shape(xf, &[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], off, fill, a);
}

/// Ring (the ball-O) in design space with a diagonal gradient.
#[allow(clippy::too_many_arguments)]
fn ring(xf: &Xf, cx: f32, cy: f32, r0: f32, r1: f32, scale: f32, rot: f32, off: Vec2, fill: Option<Color>, a: f32) {
    let n = 56;
    let mut verts = Vec::with_capacity((n + 1) * 2);
    let mut idx = Vec::with_capacity(n * 6);
    for i in 0..=n {
        let ang = rot + i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(ang.cos(), ang.sin());
        for r in [r0, r1] {
            let p = vec2(cx, cy) + d * r * scale;
            let col = fill.unwrap_or_else(|| {
                let g = ((p.x - (cx - 150.0)) + (p.y - (cy - 150.0))) / 600.0;
                mix(FUCHSIA, VIOLET, g.clamp(0.0, 1.0))
            });
            verts.push(vtx(xf.p(p.x + off.x, p.y + off.y), alpha(col, a)));
        }
        if i < n {
            let k = (i * 2) as u16;
            idx.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }
    draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
}

fn disc(xf: &Xf, cx: f32, cy: f32, r: f32, col: Color) {
    let n = 32;
    let mut verts = vec![vtx(xf.p(cx, cy), col)];
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        verts.push(vtx(xf.p(cx + a.cos() * r, cy + a.sin() * r), col));
    }
    let mut idx = Vec::new();
    for i in 0..n as u16 {
        idx.extend_from_slice(&[0, 1 + i, 2 + i]);
    }
    draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
}

#[allow(clippy::too_many_arguments)]
pub fn draw_logo(g: &Gfx, variant: usize, c: Vec2, s: f32, k: f32, time: f32, pulse: f32, acc: Color, _acc2: Color) {
    if variant % 2 == 1 {
        mark(g, c, s, k, time, pulse, acc);
        return;
    }
    let xf = Xf { c, s: s * 0.78 };
    let sh = vec2(9.0, 11.0);

    // Per-piece reveal.
    let t_a = ease_out_back(appear(k, 0.0, 0.3));
    let o_a = appear(k, 0.12, 0.35);
    let k_a = ease_out_back(appear(k, 0.26, 0.3));
    let i_a = ease_out_back(appear(k, 0.36, 0.3));
    let pad_a = ease_out_expo(appear(k, 0.5, 0.35));
    let sp_a = ease_out_back(appear(k, 0.75, 0.25));

    let drop = |a: f32| vec2(0.0, (1.0 - a) * -140.0);

    // Glow behind the ball-O.
    g.additive(true);
    let oc = xf.p(430.0, 150.0);
    draw::glow_raw(g, oc, 260.0 * xf.s * (1.0 + pulse * 0.15), alpha(mix(FUCHSIA, acc, 0.3), 0.32 * o_a));
    g.additive(false);

    // Shadows first, then fills.
    for pass in 0..2 {
        let (off, fill) = if pass == 0 { (sh, Some(SHADOW)) } else { (Vec2::ZERO, None) };
        if t_a > 0.0 {
            let d = drop(t_a) + off;
            let a = clamp01(t_a * 1.5);
            rect(&xf, 0.0, 0.0, 262.0, 84.0, d, fill, a);
            rect(&xf, 89.0, 0.0, 84.0, 300.0, d, fill, a);
        }
        if k_a > 0.0 {
            let d = drop(k_a) + off;
            let a = clamp01(k_a * 1.5);
            rect(&xf, 618.0, 0.0, 84.0, 300.0, d, fill, a);
            shape(&xf, &[(702.0, 108.0), (818.0, 0.0), (934.0, 0.0), (702.0, 218.0)], d, fill, a);
            shape(&xf, &[(756.0, 166.0), (836.0, 104.0), (948.0, 300.0), (832.0, 300.0)], d, fill, a);
        }
        if i_a > 0.0 {
            let d = drop(i_a) + off;
            rect(&xf, 980.0, 0.0, 84.0, 300.0, d, fill, clamp01(i_a * 1.5));
        }
        if o_a > 0.0 {
            let sc = ease_out_back(o_a) * (1.0 + pulse * 0.05);
            let spin = (1.0 - ease_out_cubic(o_a)) * -3.0;
            ring(&xf, 430.0, 150.0, 66.0, 150.0, sc, spin, off, fill, clamp01(o_a * 2.0));
        }
        if pad_a > 0.0 {
            let w = 600.0 * pad_a;
            let fill_p = fill;
            if let Some(f) = fill_p {
                rect(&xf, 0.0, 342.0, w, 30.0, off, Some(f), 1.0);
            } else {
                // Gradient paddle: fuchsia -> white.
                let pts = [(0.0, 342.0), (w, 342.0), (w, 372.0), (0.0, 372.0)];
                let cols = [FUCHSIA, mix(FUCHSIA, WHITE, (w / 330.0).min(1.0)), mix(FUCHSIA, WHITE, (w / 330.0).min(1.0)), FUCHSIA];
                let verts: Vec<Vertex> = pts.iter().zip(cols.iter()).map(|((x, y), c)| vtx(xf.p(*x, *y), *c)).collect();
                draw_mesh(&Mesh { vertices: verts, indices: vec![0, 1, 2, 0, 2, 3], texture: None });
            }
        }
    }
    // The ball inside the O.
    if o_a > 0.0 {
        let r = 38.0 * ease_out_back(appear(k, 0.25, 0.25)) * (1.0 + pulse * 0.2);
        disc(&xf, 430.0, 150.0, r, WHITE);
        disc(&xf, 418.0, 138.0, r * 0.34, Color::new(1.0, 0.85, 0.96, 1.0));
    }
    if sp_a > 0.0 {
        let p = xf.p(1150.0, 4.0);
        draw::sparkle(p, (34.0 + pulse * 10.0) * xf.s * sp_a, time * 0.5, WHITE);
    }
}

/// Compact mark: ball-O over a slanted paddle.
fn mark(g: &Gfx, c: Vec2, s: f32, k: f32, time: f32, pulse: f32, acc: Color) {
    let a = ease_out_back(appear(k, 0.0, 0.4));
    let r = 60.0 * s * a * (1.0 + pulse * 0.05);
    g.additive(true);
    draw::glow_raw(g, c, r * 2.6, alpha(mix(FUCHSIA, acc, 0.3), 0.35 * a));
    g.additive(false);
    let n = 48;
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    for i in 0..=n {
        let ang = time * 0.3 + i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(ang.cos(), ang.sin());
        for (rr, w) in [(r * 0.44, 0.0f32), (r, 1.0)] {
            let p = c + d * rr;
            let g2 = ((d.x + d.y) * 0.25 + 0.5).clamp(0.0, 1.0);
            let _ = w;
            verts.push(vtx(p, mix(FUCHSIA, VIOLET, g2)));
        }
        if i < n {
            let k2 = (i * 2) as u16;
            idx.extend_from_slice(&[k2, k2 + 1, k2 + 3, k2, k2 + 3, k2 + 2]);
        }
    }
    draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
    draw::disc(c, r * 0.27, WHITE, 24);
    let pa = ease_out_expo(appear(k, 0.3, 0.4));
    if pa > 0.0 {
        let w = r * 2.0 * pa;
        draw::skew(Rect::new(c.x - w / 2.0, c.y + r * 1.35, w, r * 0.22), r * 0.12, WHITE);
    }
}
