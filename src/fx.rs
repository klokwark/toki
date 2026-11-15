//! Particles, shockwave rings, floating judgement text and screen shake.

use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::util::*;
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq)]
pub enum PKind {
    Spark,
    Dot,
    Shard,
    Star,
}

#[derive(Clone)]
pub struct Particle {
    pub pos: Vec2,
    pub vel: Vec2,
    pub life: f32,
    pub max: f32,
    pub size: f32,
    pub color: Color,
    pub kind: PKind,
    pub drag: f32,
    pub grav: f32,
    pub rot: f32,
    pub spin: f32,
}

pub struct Ring {
    pub pos: Vec2,
    pub r0: f32,
    pub r1: f32,
    pub life: f32,
    pub max: f32,
    pub color: Color,
    pub thick: f32,
    pub squash: f32,
}

pub struct FloatText {
    pub text: String,
    pub pos: Vec2,
    pub life: f32,
    pub max: f32,
    pub color: Color,
    pub size: f32,
}

pub struct Fx {
    pub parts: Vec<Particle>,
    pub rings: Vec<Ring>,
    pub texts: Vec<FloatText>,
    trauma: f32,
    pub shake_scale: f32,
    pub quality: u8,
    rng: Rng,
}

impl Fx {
    pub fn new() -> Fx {
        Fx {
            parts: Vec::with_capacity(1024),
            rings: Vec::new(),
            texts: Vec::new(),
            trauma: 0.0,
            shake_scale: 1.0,
            quality: 2,
            rng: Rng::new(0xF00D),
        }
    }

    pub fn clear(&mut self) {
        self.parts.clear();
        self.rings.clear();
        self.texts.clear();
        self.trauma = 0.0;
    }

    fn budget(&self) -> usize {
        match self.quality {
            0 => 250,
            1 => 700,
            _ => 1600,
        }
    }

    fn qn(&self, n: usize) -> usize {
        match self.quality {
            0 => n / 3,
            1 => n * 2 / 3,
            _ => n,
        }
        .max(1)
    }

    /// Radial burst of sparks.
    pub fn burst(&mut self, pos: Vec2, n: usize, color: Color, speed: f32, life: f32, size: f32) {
        let n = self.qn(n);
        for _ in 0..n {
            if self.parts.len() >= self.budget() {
                break;
            }
            let a = self.rng.range(0.0, std::f32::consts::TAU);
            let s = speed * self.rng.range(0.35, 1.0);
            self.parts.push(Particle {
                pos,
                vel: vec2(a.cos(), a.sin()) * s,
                life: life * self.rng.range(0.6, 1.0),
                max: life,
                size: size * self.rng.range(0.6, 1.2),
                color,
                kind: PKind::Spark,
                drag: 3.2,
                grav: 0.0,
                rot: 0.0,
                spin: 0.0,
            });
        }
    }

    /// Directional cone of sparks (angle in radians, spread half-angle).
    #[allow(clippy::too_many_arguments)]
    pub fn cone(&mut self, pos: Vec2, n: usize, color: Color, angle: f32, spread: f32, speed: f32, life: f32, size: f32) {
        let n = self.qn(n);
        for _ in 0..n {
            if self.parts.len() >= self.budget() {
                break;
            }
            let a = angle + self.rng.range(-spread, spread);
            let s = speed * self.rng.range(0.4, 1.0);
            self.parts.push(Particle {
                pos,
                vel: vec2(a.cos(), a.sin()) * s,
                life: life * self.rng.range(0.6, 1.0),
                max: life,
                size: size * self.rng.range(0.6, 1.2),
                color,
                kind: PKind::Spark,
                drag: 2.5,
                grav: 900.0,
                rot: 0.0,
                spin: 0.0,
            });
        }
    }

    /// Soft glowing dots drifting upward.
    pub fn motes(&mut self, pos: Vec2, n: usize, color: Color, spread: f32, life: f32) {
        let n = self.qn(n);
        for _ in 0..n {
            if self.parts.len() >= self.budget() {
                break;
            }
            self.parts.push(Particle {
                pos: pos + vec2(self.rng.range(-spread, spread), self.rng.range(-spread * 0.3, spread * 0.3)),
                vel: vec2(self.rng.range(-40.0, 40.0), self.rng.range(-180.0, -60.0)),
                life: life * self.rng.range(0.5, 1.0),
                max: life,
                size: self.rng.range(6.0, 16.0),
                color,
                kind: PKind::Dot,
                drag: 1.0,
                grav: -40.0,
                rot: 0.0,
                spin: 0.0,
            });
        }
    }

    /// Glass-like shards (misses).
    pub fn shards(&mut self, pos: Vec2, n: usize, color: Color, speed: f32) {
        let n = self.qn(n);
        for _ in 0..n {
            if self.parts.len() >= self.budget() {
                break;
            }
            let a = self.rng.range(-std::f32::consts::PI, 0.0);
            let s = speed * self.rng.range(0.3, 1.0);
            self.parts.push(Particle {
                pos,
                vel: vec2(a.cos(), a.sin()) * s,
                life: self.rng.range(0.4, 0.8),
                max: 0.8,
                size: self.rng.range(5.0, 12.0),
                color,
                kind: PKind::Shard,
                drag: 1.5,
                grav: 1400.0,
                rot: self.rng.range(0.0, 6.0),
                spin: self.rng.range(-14.0, 14.0),
            });
        }
    }

    /// Shattering glass: pale splinters flying out in every direction, with glints.
    pub fn glass(&mut self, pos: Vec2, n: usize, speed: f32) {
        let n = self.qn(n);
        for i in 0..n {
            if self.parts.len() >= self.budget() {
                break;
            }
            let a = self.rng.range(0.0, std::f32::consts::TAU);
            let s = speed * self.rng.range(0.35, 1.0);
            let color = if i % 3 == 0 { Color::new(0.75, 0.92, 1.0, 1.0) } else { WHITE };
            self.parts.push(Particle {
                pos,
                vel: vec2(a.cos(), a.sin() * 0.8) * s,
                life: self.rng.range(0.45, 0.9),
                max: 0.9,
                size: self.rng.range(6.0, 16.0),
                color,
                kind: PKind::Shard,
                drag: 2.2,
                grav: 900.0,
                rot: self.rng.range(0.0, 6.0),
                spin: self.rng.range(-18.0, 18.0),
            });
        }
        self.stars(pos, n / 3, WHITE, speed * 0.8);
    }

    /// Confetti shower falling from `top` across `width`.
    pub fn confetti(&mut self, x0: f32, width: f32, top: f32, n: usize, colors: &[Color]) {
        let n = self.qn(n);
        for i in 0..n {
            if self.parts.len() >= self.budget() {
                break;
            }
            let c = colors[i % colors.len().max(1)];
            self.parts.push(Particle {
                pos: vec2(x0 + self.rng.range(0.0, width), top + self.rng.range(-80.0, 20.0)),
                vel: vec2(self.rng.range(-120.0, 120.0), self.rng.range(-200.0, 60.0)),
                life: self.rng.range(1.4, 2.4),
                max: 2.4,
                size: self.rng.range(6.0, 12.0),
                color: c,
                kind: PKind::Shard,
                drag: 1.6,
                grav: 520.0,
                rot: self.rng.range(0.0, 6.0),
                spin: self.rng.range(-10.0, 10.0),
            });
        }
    }

    /// Twinkling four-point stars (perfect hits).
    pub fn stars(&mut self, pos: Vec2, n: usize, color: Color, speed: f32) {
        let n = self.qn(n);
        for _ in 0..n {
            if self.parts.len() >= self.budget() {
                break;
            }
            let a = self.rng.range(-std::f32::consts::PI, 0.0);
            let s = speed * self.rng.range(0.3, 1.0);
            self.parts.push(Particle {
                pos,
                vel: vec2(a.cos(), a.sin()) * s,
                life: self.rng.range(0.35, 0.6),
                max: 0.6,
                size: self.rng.range(7.0, 15.0),
                color,
                kind: PKind::Star,
                drag: 4.5,
                grav: 300.0,
                rot: self.rng.range(0.0, 1.0),
                spin: self.rng.range(-6.0, 6.0),
            });
        }
    }

    pub fn ring(&mut self, pos: Vec2, r0: f32, r1: f32, life: f32, color: Color, thick: f32) {
        self.rings.push(Ring { pos, r0, r1, life, max: life, color, thick, squash: 1.0 });
    }

    /// Flattened ring (on the floor in perspective).
    #[allow(clippy::too_many_arguments)]
    pub fn floor_ring(&mut self, pos: Vec2, r0: f32, r1: f32, life: f32, color: Color, thick: f32, squash: f32) {
        self.rings.push(Ring { pos, r0, r1, life, max: life, color, thick, squash });
    }

    pub fn text(&mut self, s: &str, pos: Vec2, color: Color, size: f32, life: f32) {
        self.texts.push(FloatText { text: s.to_string(), pos, life, max: life, color, size });
        if self.texts.len() > 12 {
            self.texts.remove(0);
        }
    }

    pub fn shake(&mut self, amount: f32) {
        self.trauma = (self.trauma + amount).min(1.0);
    }

    pub fn shake_offset(&self, time: f32) -> Vec2 {
        let t = self.trauma * self.trauma * self.shake_scale;
        if t <= 0.0001 {
            return Vec2::ZERO;
        }
        let x = (time * 61.0).sin() * 0.6 + (time * 97.0 + 1.3).sin() * 0.4;
        let y = (time * 71.0 + 2.1).sin() * 0.6 + (time * 113.0).sin() * 0.4;
        vec2(x, y) * 22.0 * t
    }

    pub fn update(&mut self, dt: f32) {
        self.trauma = (self.trauma - dt * 1.6).max(0.0);
        for p in self.parts.iter_mut() {
            p.life -= dt;
            p.vel *= (-p.drag * dt).exp();
            p.vel.y += p.grav * dt;
            p.pos += p.vel * dt;
            p.rot += p.spin * dt;
        }
        self.parts.retain(|p| p.life > 0.0);
        for r in self.rings.iter_mut() {
            r.life -= dt;
        }
        self.rings.retain(|r| r.life > 0.0);
        for t in self.texts.iter_mut() {
            t.life -= dt;
        }
        self.texts.retain(|t| t.life > 0.0);
    }

    pub fn draw(&self, g: &Gfx) {
        g.additive(true);
        for p in &self.parts {
            let k = (p.life / p.max).clamp(0.0, 1.0);
            match p.kind {
                PKind::Spark => {
                    let tail = p.vel * 0.035 * (0.4 + k);
                    let c = alpha(p.color, k);
                    draw_line(p.pos.x, p.pos.y, p.pos.x - tail.x, p.pos.y - tail.y, p.size * (0.4 + 0.6 * k), c);
                    draw::glow_raw(g, p.pos, p.size * 3.0, alpha(p.color, k * 0.35));
                }
                PKind::Dot => {
                    let a = (k * (1.0 - k) * 4.0).min(1.0);
                    draw::glow_raw(g, p.pos, p.size * 2.0, alpha(p.color, a * 0.6));
                }
                PKind::Star => {
                    let pop = if k > 0.8 { ease_out_back((1.0 - k) / 0.2) } else { 1.0 };
                    draw::sparkle(p.pos, p.size * pop * (0.5 + 0.5 * k), p.rot, alpha(p.color, k.min(1.0)));
                    draw::glow_raw(g, p.pos, p.size * 2.2, alpha(p.color, 0.3 * k));
                }
                PKind::Shard => {
                    let c = alpha(p.color, k);
                    let (s, co) = p.rot.sin_cos();
                    let d1 = vec2(co, s) * p.size;
                    let d2 = vec2(-s, co) * p.size * 0.35;
                    draw::poly(&[p.pos + d1, p.pos + d2, p.pos - d1, p.pos - d2], c);
                }
            }
        }
        for r in &self.rings {
            let k = 1.0 - (r.life / r.max).clamp(0.0, 1.0);
            let rad = lerp(r.r0, r.r1, ease_out_cubic(k));
            let c = alpha(r.color, (1.0 - k).powf(1.5));
            if (r.squash - 1.0).abs() < 0.01 {
                draw::ring(r.pos, rad, r.thick * (1.0 - k * 0.6), c, 48);
            } else {
                // Ellipse via polyline.
                let n = 40;
                let pts: Vec<Vec2> = (0..n)
                    .map(|i| {
                        let a = i as f32 / n as f32 * std::f32::consts::TAU;
                        r.pos + vec2(a.cos() * rad, a.sin() * rad * r.squash)
                    })
                    .collect();
                draw::outline(&pts, r.thick * (1.0 - k * 0.6), c, true);
            }
        }
        g.additive(false);
        for t in &self.texts {
            let k = 1.0 - (t.life / t.max).clamp(0.0, 1.0);
            let pop = if k < 0.15 { ease_out_back(k / 0.15) } else { 1.0 };
            let a = if k > 0.6 { 1.0 - (k - 0.6) / 0.4 } else { 1.0 };
            let y = t.pos.y - ease_out_cubic(k) * 40.0;
            let size = t.size * (0.6 + 0.4 * pop);
            draw::text_fancy(g, F::Hero, &t.text, t.pos.x, y, size, 0.0, alpha(WHITE, a), alpha(t.color, a), alpha(scale_rgb(t.color, 0.3), a * 0.9), 0.0, Align::Center);
        }
    }
}
