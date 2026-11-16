//! Controller button prompts for hint bars and buttons, shown while the controller is the
//! device in use (`input::last_device`). Keyboard hints are translated ("ENTER" -> A, "ESC" ->
//! B, "Q E" -> LB RB …); hints with no controller equivalent are left out.
//!
//! Drawn in code for now (Xbox layout and colours).

use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    LT,
    RT,
    View,
    Menu,
    DUpDown,
    DLeftRight,
    DPad,
    LS,
    RS,
}

/// Controller glyphs for a hint's key string (empty = no controller equivalent).
pub fn for_keys(keys: &str) -> Vec<Glyph> {
    let k = keys.trim();
    match k {
        "↑ ↓" | "↑↓" => return vec![Glyph::DUpDown],
        "← →" | "←→" => return vec![Glyph::DLeftRight],
        "↑ ↓ ← →" | "← → ↑ ↓" => return vec![Glyph::DPad],
        _ => {}
    }
    // Modifier combos (Shift+↑ to reorder …) have no controller equivalent.
    if k.split_whitespace().any(|t| matches!(t, "SHIFT" | "CTRL" | "CMD" | "ALT" | "⇧")) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for t in k.split_whitespace() {
        let g = match t {
            "ENTER" | "↵" => Some(Glyph::A),
            "ESC" => Some(Glyph::B),
            "TAB" => Some(Glyph::View),
            "Q" => Some(Glyph::LB),
            "E" => Some(Glyph::RB),
            "F" => Some(Glyph::X),
            "P" => Some(Glyph::Y),
            "O" => Some(Glyph::LS),
            "G" => Some(Glyph::RS),
            "PGUP" => Some(Glyph::LT),
            "PGDN" => Some(Glyph::RT),
            "↑" | "↓" => Some(Glyph::DUpDown),
            "←" | "→" => Some(Glyph::DLeftRight),
            _ => None,
        };
        if let Some(g) = g {
            if !out.contains(&g) {
                out.push(g);
            }
        }
    }
    out
}

/// Width of a glyph drawn at text size `size` (its height is about 1.75 × size).
pub fn width(g: Glyph, size: f32) -> f32 {
    let h = size * 1.75;
    match g {
        Glyph::LB | Glyph::RB | Glyph::LT | Glyph::RT => h * 1.6,
        _ => h,
    }
}

/// Draw `g` with its left edge at `x`, centred on `y`. Returns its width.
pub fn draw(gfx: &Gfx, g: Glyph, x: f32, y: f32, size: f32, a: f32) -> f32 {
    let h = size * 1.75;
    let w = width(g, size);
    let c = vec2(x + w / 2.0, y);
    let ink = alpha(WHITE, a);
    let face = |col: Color, letter: &str| {
        draw::disc(c, h / 2.0, alpha(mix(col, BLACK, 0.15), a), 28);
        draw::ring(c, h / 2.0 - 1.0, 1.6, alpha(mix(col, WHITE, 0.35), a), 28);
        draw::text_t(gfx, F::HeroB, letter, c.x, c.y + 1.0, size * 1.05, 0.0, ink, Align::Center);
    };
    match g {
        Glyph::A => face(hex(0x4fb52a), "A"),
        Glyph::B => face(hex(0xd8343a), "B"),
        Glyph::X => face(hex(0x2f7ed8), "X"),
        Glyph::Y => face(hex(0xe8b511), "Y"),
        Glyph::LB | Glyph::RB => {
            let r = Rect::new(x, y - h * 0.38, w, h * 0.76);
            draw::chamfer(r, h * 0.22, alpha(hex(0x2a2740), a));
            draw::chamfer_line(r, h * 0.22, 1.4, alpha(TEXT, 0.8 * a));
            draw::text_t(gfx, F::UiBold, if g == Glyph::LB { "LB" } else { "RB" }, c.x, y, size * 0.9, 0.06, ink, Align::Center);
        }
        Glyph::LT | Glyph::RT => {
            let pts = [vec2(x + w * 0.18, y - h / 2.0), vec2(x + w * 0.82, y - h / 2.0), vec2(x + w, y + h / 2.0), vec2(x, y + h / 2.0)];
            draw::poly(&pts, alpha(hex(0x2a2740), a));
            draw::outline(&pts, 1.4, alpha(TEXT, 0.8 * a), true);
            draw::text_t(gfx, F::UiBold, if g == Glyph::LT { "LT" } else { "RT" }, c.x, y + 1.0, size * 0.9, 0.06, ink, Align::Center);
        }
        Glyph::View | Glyph::Menu => {
            draw::disc(c, h / 2.0, alpha(hex(0x2a2740), a), 28);
            draw::ring(c, h / 2.0 - 1.0, 1.4, alpha(TEXT, 0.8 * a), 28);
            let s = h * 0.22;
            if g == Glyph::View {
                // Two overlapping windows.
                draw_rectangle_lines(c.x - s * 1.1, c.y - s * 0.9, s * 1.4, s * 1.2, 1.6, ink);
                draw_rectangle(c.x - s * 0.3, c.y - s * 0.3, s * 1.4, s * 1.2, ink);
            } else {
                for i in -1..=1 {
                    draw_rectangle(c.x - s, c.y + i as f32 * s * 0.7 - 1.0, s * 2.0, 2.0, ink);
                }
            }
        }
        Glyph::DUpDown | Glyph::DLeftRight | Glyph::DPad => {
            let arm = h * 0.3;
            let full = h * 0.92;
            let base = alpha(hex(0x2a2740), a);
            draw_rectangle(c.x - arm / 2.0, c.y - full / 2.0, arm, full, base);
            draw_rectangle(c.x - full / 2.0, c.y - arm / 2.0, full, arm, base);
            let lit = alpha(WHITE, 0.95 * a);
            let dim = alpha(TEXT, 0.35 * a);
            let (v, hz) = match g {
                Glyph::DUpDown => (lit, dim),
                Glyph::DLeftRight => (dim, lit),
                _ => (lit, lit),
            };
            let t = arm * 0.42;
            for s in [-1.0f32, 1.0] {
                let p = vec2(c.x, c.y + s * full * 0.3);
                draw::poly(&[vec2(p.x - t, p.y - s * t * 0.5), vec2(p.x + t, p.y - s * t * 0.5), vec2(p.x, p.y + s * t * 0.8)], v);
                let q = vec2(c.x + s * full * 0.3, c.y);
                draw::poly(&[vec2(q.x - s * t * 0.5, q.y - t), vec2(q.x - s * t * 0.5, q.y + t), vec2(q.x + s * t * 0.8, q.y)], hz);
            }
        }
        Glyph::LS | Glyph::RS => {
            draw::disc(c, h / 2.0, alpha(hex(0x2a2740), a), 28);
            draw::ring(c, h / 2.0 - 1.0, 1.4, alpha(TEXT, 0.8 * a), 28);
            draw::ring(c, h * 0.3, 1.2, alpha(TEXT, 0.5 * a), 24);
            draw::text_t(gfx, F::UiBold, if g == Glyph::LS { "L" } else { "R" }, c.x, c.y + 1.0, size * 0.9, 0.0, ink, Align::Center);
        }
    }
    w
}

/// Several glyphs side by side; returns the total width.
pub fn draw_all(gfx: &Gfx, gs: &[Glyph], x: f32, y: f32, size: f32, a: f32) -> f32 {
    let mut cx = x;
    for (i, g) in gs.iter().enumerate() {
        if i > 0 {
            cx += 5.0;
        }
        cx += draw(gfx, *g, cx, y, size, a);
    }
    cx - x
}

pub fn width_all(gs: &[Glyph], size: f32) -> f32 {
    gs.iter().map(|g| width(*g, size)).sum::<f32>() + 5.0 * gs.len().saturating_sub(1) as f32
}

/// Controller prompts are wanted right now.
pub fn active() -> bool {
    crate::input::last_device() == crate::input::Device::Pad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_hints_translate() {
        assert_eq!(for_keys("ENTER"), vec![Glyph::A]);
        assert_eq!(for_keys("Q E"), vec![Glyph::LB, Glyph::RB]);
        assert_eq!(for_keys("↑ ↓"), vec![Glyph::DUpDown]);
        assert_eq!(for_keys("G M"), vec![Glyph::RS]);
        assert!(for_keys("/").is_empty());
        assert!(for_keys("SHIFT ↑ ↓").is_empty());
    }
}
