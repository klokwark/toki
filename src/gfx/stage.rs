//! Concert-stage backdrop: tinted darkness, sweeping spotlight beams,
//! big translucent diamonds and floating sparkle dust. Re-tinted per song.

use super::draw;
use super::Gfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

struct Dust {
    p: Vec2,
    v: Vec2,
    size: f32,
    phase: f32,
    star: bool,
}

struct Shape {
    c: Vec2,
    size: f32,
    drift: Vec2,
    filled: bool,
}

pub struct Stage {
    dust: Vec<Dust>,
    shapes: Vec<Shape>,
    pub accent: Color,
    pub accent2: Color,
    target_accent: Color,
    target_accent2: Color,
}

#[derive(Clone, Copy)]
pub struct StageLook {
    /// 0..1 beat pulse (1 right on the beat).
    pub beat: f32,
    /// 0..1 music energy.
    pub energy: f32,
    /// Overall light intensity.
    pub lights: f32,
    /// Spotlight count (0 disables).
    pub beams: usize,
    /// Optional floor line where beams land.
    pub floor_y: Option<f32>,
    /// Beam sweep speed multiplier.
    pub sway: f32,
    /// 0 = accent coloured beams, 1 = secondary colour.
    pub tint: f32,
    /// Opacity of the coloured backdrop (lowered when a video plays behind the stage).
    pub backdrop: f32,
}

impl Default for StageLook {
    fn default() -> Self {
        StageLook { beat: 0.0, energy: 0.5, lights: 1.0, beams: 4, floor_y: None, sway: 1.0, tint: 0.0, backdrop: 1.0 }
    }
}

impl Stage {
    pub fn new() -> Stage {
        let mut rng = Rng::new(77);
        let dust = (0..110)
            .map(|_| Dust {
                p: vec2(rng.f32(), rng.f32()),
                v: vec2(rng.range(-0.004, 0.012), rng.range(-0.02, -0.004)),
                size: rng.range(1.0, 3.2),
                phase: rng.range(0.0, 6.28),
                star: rng.chance(0.14),
            })
            .collect();
        let shapes = vec![
            Shape { c: vec2(0.78, 0.30), size: 0.42, drift: vec2(0.004, 0.003), filled: true },
            Shape { c: vec2(0.62, 0.74), size: 0.30, drift: vec2(-0.003, 0.002), filled: false },
            Shape { c: vec2(0.18, 0.62), size: 0.36, drift: vec2(0.002, -0.003), filled: true },
            Shape { c: vec2(0.93, 0.80), size: 0.22, drift: vec2(-0.002, -0.002), filled: false },
            Shape { c: vec2(0.40, 0.12), size: 0.18, drift: vec2(0.003, 0.0), filled: false },
        ];
        Stage {
            dust,
            shapes,
            accent: IRIS,
            accent2: FUCHSIA,
            target_accent: IRIS,
            target_accent2: FUCHSIA,
        }
    }

    pub fn set_colors(&mut self, a: Color, b: Color) {
        self.target_accent = a;
        self.target_accent2 = b;
    }

    pub fn snap_colors(&mut self, a: Color, b: Color) {
        self.set_colors(a, b);
        self.accent = a;
        self.accent2 = b;
    }

    pub fn update(&mut self, dt: f32, energy: f32) {
        let k = 1.0 - (-4.0 * dt).exp();
        self.accent = mix(self.accent, self.target_accent, k);
        self.accent2 = mix(self.accent2, self.target_accent2, k);
        let speed = 1.0 + energy * 1.5;
        for d in self.dust.iter_mut() {
            d.p += d.v * dt * speed;
            d.phase += dt * (1.5 + d.size);
            if d.p.y < -0.02 {
                d.p.y = 1.02;
            }
            if d.p.x > 1.02 {
                d.p.x = -0.02;
            }
            if d.p.x < -0.02 {
                d.p.x = 1.02;
            }
        }
    }

    pub fn draw(&self, g: &Gfx, look: &StageLook) {
        let (w, h) = (g.vw, g.vh);
        let a = self.accent;
        let t = g.time;

        // Base: coloured darkness.
        let top = mix(BG0, a, 0.20);
        let mid = mix(BG0, a, 0.07);
        let bot = mix(BG0, self.accent2, 0.05);
        let bd = look.backdrop;
        if bd > 0.0 {
            draw::grad_v(Rect::new(0.0, 0.0, w, h * 0.55), alpha(scale_rgb(top, 0.75), bd), alpha(mid, bd));
            draw::grad_v(Rect::new(0.0, h * 0.55 - 1.0, w, h * 0.45 + 1.0), alpha(mid, bd), alpha(bot, bd));
        }

        // Big translucent diamonds.
        for s in &self.shapes {
            let c = vec2(
                (s.c.x + (t * s.drift.x).sin() * 0.03) * w,
                (s.c.y + (t * s.drift.y * 1.3).cos() * 0.03) * h,
            );
            let r = s.size * h;
            if s.filled {
                draw::diamond(c, r, alpha(brighten(a, 0.4), 0.035));
            } else {
                draw::diamond_line(c, r, 2.0, alpha(brighten(a, 0.5), 0.06));
            }
        }

        g.additive(true);
        // Ambient glows.
        draw::glow_ellipse_raw(g, vec2(w * 0.5, h * 1.05), w * 0.55, h * 0.45, alpha(a, 0.20 + 0.10 * look.energy));
        draw::glow_ellipse_raw(g, vec2(w * 0.5, -h * 0.1), w * 0.5, h * 0.35, alpha(self.accent2, 0.12));

        // Spotlight beams.
        let n = look.beams;
        let beam_col = mix(brighten(a, 0.45), brighten(self.accent2, 0.45), look.tint);
        for i in 0..n {
            let fx = (i as f32 + 0.5) / n as f32;
            let side = if fx < 0.5 { 1.0 } else { -1.0 };
            let src = vec2(w * (0.08 + fx * 0.84), -60.0);
            let sway = (t * (0.35 + i as f32 * 0.07) * look.sway + i as f32 * 1.9).sin() * (0.16 + 0.06 * (look.sway - 1.0).max(0.0));
            let ang = std::f32::consts::FRAC_PI_2 - side * (0.22 + 0.12 * (1.0 - (fx - 0.5).abs() * 2.0)) + sway;
            let len = h * 1.25;
            let dir = vec2(ang.cos(), ang.sin());
            let nrm = vec2(-dir.y, dir.x);
            let end = src + dir * len;
            let inten = look.lights * (0.55 + 0.45 * look.beat) * (0.7 + 0.3 * look.energy);
            for (k, (wd, al)) in [(0.55f32, 0.10f32), (1.0, 0.055), (1.6, 0.03)].iter().enumerate() {
                let w0 = 10.0 + k as f32 * 8.0;
                let w1 = 150.0 * wd;
                let c0 = alpha(beam_col, al * inten * 1.6);
                let c1 = alpha(beam_col, 0.0);
                draw::quad([src - nrm * w0, src + nrm * w0, end + nrm * w1, end - nrm * w1], [c0, c0, c1, c1]);
            }
            if let Some(fy) = look.floor_y {
                // Light pool where the beam meets the floor.
                let tt = (fy - src.y) / dir.y.max(0.1);
                let hit = src + dir * tt;
                if hit.x > -200.0 && hit.x < w + 200.0 {
                    draw::glow_ellipse_raw(g, hit, 210.0, 46.0, alpha(beam_col, 0.10 * inten));
                }
            }
            draw::glow_raw(g, src + dir * 70.0, 70.0, alpha(WHITE, 0.25 * inten));
        }

        // Dust and sparkles.
        for d in &self.dust {
            let tw = 0.5 + 0.5 * d.phase.sin();
            let p = vec2(d.p.x * w, d.p.y * h);
            let c = alpha(brighten(a, 0.6), (0.25 + 0.5 * tw) * look.lights);
            if d.star {
                draw::sparkle(p, d.size * 3.4 * (0.7 + 0.5 * tw), d.phase * 0.2, c);
                draw::glow_raw(g, p, d.size * 8.0, alpha(a, 0.15 * tw));
            } else {
                draw::glow_raw(g, p, d.size * 3.0, c);
            }
        }
        g.additive(false);
    }
}
