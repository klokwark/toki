//! Paddle and trail styles, unlocked by S-ranks (an S or SS on a song + difficulty, from local
//! bests and the online bests together). Everything is drawn by the game itself — no new art.

use std::collections::HashSet;

use crate::app::Ctx;
use crate::gfx::draw;
use crate::gfx::Gfx;
use crate::util::*;
use macroquad::prelude::*;

pub struct Style {
    pub id: &'static str,
    /// English; `label` gives it in the current language.
    pub name: &'static str,
    /// S-ranks needed.
    pub need: u32,
}

impl Style {
    /// The style's name as the settings show it, in the current language.
    #[allow(dead_code)] // for the settings pickers as the menus move to t!
    pub fn label(&self) -> &'static str {
        match self.name {
            "CLASSIC" => t!("core.style.classic"),
            "NEON" => t!("core.style.neon"),
            "GOLD" => t!("core.style.gold"),
            "PRISM" => t!("core.style.prism"),
            "VOID" => t!("core.style.void"),
            "NONE" => t!("core.style.none"),
            "RIBBON" => t!("core.style.ribbon"),
            "SPARKS" => t!("core.style.sparks"),
            n => n,
        }
    }
}

pub const PADDLES: [Style; 5] = [
    Style { id: "classic", name: "CLASSIC", need: 0 },
    Style { id: "neon", name: "NEON", need: 3 },
    Style { id: "gold", name: "GOLD", need: 10 },
    Style { id: "prism", name: "PRISM", need: 25 },
    Style { id: "void", name: "VOID", need: 50 },
];

pub const TRAILS: [Style; 4] = [
    Style { id: "classic", name: "CLASSIC", need: 0 },
    Style { id: "none", name: "NONE", need: 0 },
    Style { id: "ribbon", name: "RIBBON", need: 5 },
    Style { id: "sparks", name: "SPARKS", need: 15 },
];

fn is_s(grade: &str) -> bool {
    grade.starts_with('S')
}

/// S-ranks across local bests ("song|diff|fingerprint") and online bests (song, "hard"…).
pub fn s_ranks(ctx: &Ctx) -> u32 {
    let mut set: HashSet<(String, usize)> = HashSet::new();
    for (k, r) in &ctx.scores.records {
        if !is_s(&r.grade) {
            continue;
        }
        let mut parts = k.split('|');
        if let (Some(song), Some(d)) = (parts.next(), parts.next().and_then(|d| d.parse::<usize>().ok())) {
            set.insert((song.to_string(), d));
        }
    }
    for (song, diff, grade) in ctx.online.best_grades() {
        if is_s(&grade) {
            let d = ["easy", "normal", "hard", "expert", "ultra"].iter().position(|x| *x == diff).unwrap_or(9);
            set.insert((song, d));
        }
    }
    set.len() as u32
}

/// What unlocking checks against: the S-rank count, or everything with the dev console's `unlock`.
pub fn unlocked(ctx: &Ctx) -> u32 {
    if ctx.dev.unlock_styles {
        u32::MAX
    } else {
        s_ranks(ctx)
    }
}

/// The chosen style if it's unlocked, else the default.
pub fn active<'a>(list: &'a [Style], chosen: &str, have: u32) -> &'a Style {
    list.iter().find(|s| s.id == chosen && s.need <= have).unwrap_or(&list[0])
}

/// Paddle colours (top edge, bottom edge) for a style; `acc` is the stage colour.
pub fn paddle_colors(id: &str, acc: Color, time: f32, x: f32) -> (Color, Color) {
    match id {
        "neon" => (mix(hex(0x3df2ff), WHITE, 0.55), hex(0x3df2ff)),
        "gold" => (mix(hex(0xffcf3d), WHITE, 0.6), hex(0xffa81e)),
        "prism" => {
            let h = (time * 0.25 + x * 0.35).fract();
            let c = hsv(h, 0.75, 1.0);
            (mix(c, WHITE, 0.5), c)
        }
        "void" => (hex(0x1a1430), hex(0x07060f)),
        _ => (mix(acc, WHITE, 0.6), acc),
    }
}

/// Glow / trail colour for a style.
pub fn glow_color(id: &str, acc: Color, time: f32) -> Color {
    match id {
        "neon" => hex(0x3df2ff),
        "gold" => hex(0xffcf3d),
        "prism" => hsv((time * 0.25).fract(), 0.7, 1.0),
        "void" => mix(acc, WHITE, 0.5),
        _ => acc,
    }
}

/// How a paddle is painted.
pub struct Look {
    pub top: Color,
    pub bottom: Color,
    pub glow: Color,
}

pub fn look(id: &str, acc: Color, time: f32, x: f32) -> Look {
    let (top, bottom) = paddle_colors(id, acc, time, x);
    Look { top, bottom, glow: glow_color(id, acc, time) }
}

/// The paddle body: `pc` is the middle of its bottom edge, `w` its half-width.
pub fn draw_paddle(g: &Gfx, l: &Look, pc: Vec2, w: f32, thick: f32, flash: f32) {
    g.additive(true);
    draw::glow_ellipse_raw(g, pc + vec2(0.0, -thick / 2.0), w * 1.5, 70.0, alpha(l.glow, 0.35 + 0.4 * flash));
    draw::glow_ellipse_raw(g, pc + vec2(0.0, 6.0), w * 1.2, 22.0, alpha(l.glow, 0.3));
    g.additive(false);
    let top_l = pc + vec2(-w, -thick);
    let top_r = pc + vec2(w, -thick);
    let bot_l = pc + vec2(-w, 0.0);
    let bot_r = pc + vec2(w, 0.0);
    draw::quad([top_l, top_r, bot_r, bot_l], [l.top, l.top, l.bottom, l.bottom]);
    draw::quad([bot_l, bot_r, bot_r + vec2(0.0, 7.0), bot_l + vec2(0.0, 7.0)], [scale_rgb(l.bottom, 0.55), scale_rgb(l.bottom, 0.55), scale_rgb(l.bottom, 0.3), scale_rgb(l.bottom, 0.3)]);
    draw_line(top_l.x + 6.0, top_l.y + 3.0, top_r.x - 6.0, top_r.y + 3.0, 3.0, alpha(WHITE, 0.85 + 0.15 * flash));
}

/// Afterimages behind the paddle (additive blending is the caller's). `pts`: newest first,
/// (bottom-centre, half-width, strength 0..~0.45) — strength follows the paddle's speed.
pub fn draw_trail(g: &Gfx, id: &str, pts: &[(Vec2, f32, f32)], thick: f32, col: Color, time: f32) {
    let _ = g;
    match id {
        "none" => {}
        "ribbon" => {
            // One thin band through the paddle's recent path, fading toward the tail.
            let n = pts.len().max(1) as f32;
            for (i, w) in pts.windows(2).enumerate() {
                let (a, b) = (w[0], w[1]);
                let k = (1.0 - i as f32 / n) * (a.2 * 2.0).min(1.0);
                if k < 0.02 {
                    continue;
                }
                let h = thick * 0.45;
                let (x0, x1) = (a.0.x.min(b.0.x) - a.1 * 0.9, a.0.x.max(b.0.x) + a.1 * 0.9);
                let y = a.0.y - thick * 0.55;
                let c = mix(col, WHITE, 0.25);
                draw::quad([vec2(x0, y - h / 2.0), vec2(x1, y - h / 2.0), vec2(x1, y + h / 2.0), vec2(x0, y + h / 2.0)], [alpha(c, 0.0), alpha(c, 0.6 * k), alpha(c, 0.6 * k), alpha(c, 0.0)]);
            }
        }
        "sparks" => {
            for (i, (c, w, a)) in pts.iter().enumerate() {
                if *a < 0.02 {
                    continue;
                }
                for j in 0..3 {
                    let seed = (i * 3 + j) as f32;
                    let ox = ((time * 9.0 + seed * 2.3).sin() * 0.8) * w;
                    let oy = -thick - 6.0 - ((time * 13.0 + seed * 1.7).sin() * 0.5 + 0.5) * 22.0 * (i as f32 + 1.0) / 4.0;
                    draw::diamond(*c + vec2(ox, oy), 3.5, alpha(mix(col, WHITE, 0.5), (a * 2.2).min(1.0)));
                }
            }
        }
        _ => {
            for (c, w, a) in pts {
                if *a > 0.02 {
                    draw::quad([*c + vec2(-w, -thick), *c + vec2(*w, -thick), *c + vec2(*w, 0.0), *c + vec2(-w, 0.0)], [alpha(col, *a), alpha(col, *a), alpha(col, a * 0.3), alpha(col, a * 0.3)]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_styles_fall_back() {
        assert_eq!(active(&PADDLES, "gold", 3).id, "classic");
        assert_eq!(active(&PADDLES, "gold", 10).id, "gold");
        assert_eq!(active(&TRAILS, "none", 0).id, "none");
        assert_eq!(active(&TRAILS, "bogus", 99).id, "classic");
    }
}
