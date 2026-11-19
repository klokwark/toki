//! Building blocks for the phone screens (the phone build: mobile.rs). Screens with a touch
//! layout (`Scene::mobile_ui`) draw on the phone canvas: its short side is `SHORT` units, about
//! 1.5 screen pixels each on a typical phone, in either orientation. Everything here is sized
//! for thumbs: tap targets 80+ units, text 24+.

use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

/// Short side of the phone canvas (virtual units).
pub const SHORT: f32 = 720.0;
/// Side margin.
pub const PAD: f32 = 28.0;

/// A tap inside `r` this frame (takes the click).
pub fn tap(ctx: &mut Ctx, key: &str, r: Rect) -> bool {
    let ui = &mut ctx.ui;
    let over = r.contains(ui.mouse);
    if over {
        ui.hot = crate::ui::id(key);
    }
    if over && ui.pressed && !ui.consumed {
        ui.consumed = true;
        return true;
    }
    false
}

/// Back button and the screen's title along the top. True when back was tapped.
pub fn top_bar(ctx: &mut Ctx, title: &str, sub: &str) -> bool {
    let acc = ctx.stage.accent;
    let r = Rect::new(PAD - 6.0, 22.0, 84.0, 84.0);
    let back = tap(ctx, "m_back", r);
    if back {
        ctx.ui.sounds.push(Sfx::UiBack);
    }
    let g = &ctx.gfx;
    draw::chamfer(r, 14.0, alpha(BG1, 0.9));
    draw::chamfer_line(r, 14.0, 2.0, alpha(mix(LINE, acc, 0.4), 1.0));
    crate::icons::draw(crate::icons::Icon::Left, r.center(), 38.0, TEXT);
    let x = r.x + r.w + 26.0;
    if sub.is_empty() {
        draw::text_t(g, F::Hero, title, x, r.center().y + 2.0, 50.0, 0.02, WHITE, Align::Left);
    } else {
        draw::text_t(g, F::Hero, title, x, r.center().y - 10.0, 46.0, 0.02, WHITE, Align::Left);
        draw::text_t(g, F::UiBold, sub, x + 2.0, r.center().y + 30.0, 17.0, 0.24, acc, Align::Left);
    }
    back
}

/// Big button: filled with the accent (`primary`) or outlined.
pub fn button(ctx: &mut Ctx, key: &str, r: Rect, label: &str, primary: bool) -> bool {
    button_col(ctx, key, r, label, primary, ctx.stage.accent)
}

pub fn button_col(ctx: &mut Ctx, key: &str, r: Rect, label: &str, primary: bool, col: Color) -> bool {
    let hit = tap(ctx, key, r);
    if hit {
        ctx.ui.sounds.push(Sfx::UiSelect);
    }
    let g = &ctx.gfx;
    let size = (r.h * 0.4).min(44.0);
    if primary {
        g.additive(true);
        draw::glow_ellipse_raw(g, r.center(), r.w * 0.7, r.h * 1.4, alpha(col, 0.18));
        g.additive(false);
        draw::chamfer(r, 18.0, col);
    } else {
        draw::chamfer(r, 18.0, alpha(BG1, 0.88));
        draw::chamfer_line(r, 18.0, 2.0, alpha(mix(LINE, col, 0.55), 1.0));
    }
    let tc = if primary { BG0 } else { TEXT };
    self::label(ctx, F::Hero, label, r.center().x, r.center().y + 2.0, size, r.w - 28.0, tc, Align::Center);
    hit
}

/// A dark card behind a group of things.
pub fn card(r: Rect) {
    draw::chamfer(r, 20.0, alpha(hex(0x0d0a1e), 0.86));
    draw::chamfer_line(r, 20.0, 1.5, alpha(LINE, 0.9));
}

/// Small caps caption above a group.
pub fn caption(ctx: &Ctx, text: &str, x: f32, y: f32) {
    draw::text_t(&ctx.gfx, F::UiBold, text, x, y, 18.0, 0.28, TEXT_DIM, Align::Left);
}

/// Text that fits `max_w` (shrinks, then cuts with "…").
pub fn label(ctx: &Ctx, f: F, text: &str, x: f32, y: f32, size: f32, max_w: f32, col: Color, align: Align) {
    let g = &ctx.gfx;
    let mut s = size;
    while s > size * 0.7 && draw::measure(g, f, text, s, 0.02) > max_w {
        s -= 1.0;
    }
    let t = draw::fit(g, f, text, s, 0.02, max_w);
    draw::text_t(g, f, &t, x, y, s, 0.02, col, align);
}

/// Panel covering the top or bottom of the screen, so a list scrolling under it disappears
/// cleanly (the menus have no clipping).
pub fn mask(ctx: &Ctx, r: Rect) {
    let _ = ctx;
    draw_rectangle(r.x, r.y, r.w, r.h, alpha(BG0, 0.97));
}

/// Vertical scrolling for a list: a finger drag (mouse wheel on desktop) moves it 1:1, and it
/// keeps gliding a little after the finger lets go.
#[derive(Default)]
pub struct Scroll {
    pub y: f32,
    vel: f32,
}

impl Scroll {
    /// `area`: the visible part; `content_h`: the whole list.
    pub fn update(&mut self, ctx: &Ctx, area: Rect, content_h: f32) {
        let max = (content_h - area.h).max(0.0);
        let dt = ctx.dt.max(0.001);
        if ctx.ui.wheel != 0.0 && area.contains(ctx.ui.mouse) {
            let d = -ctx.ui.wheel * 40.0;
            self.y += d;
            self.vel = damp(self.vel, d / dt, 30.0, dt);
        } else if ctx.ui.down || ctx.ui.pressed {
            self.vel = 0.0;
        } else {
            self.y += self.vel * dt;
            self.vel *= (1.0 - 5.0 * dt).max(0.0);
            if self.vel.abs() < 5.0 {
                self.vel = 0.0;
            }
        }
        if self.y < 0.0 || self.y > max {
            self.y = self.y.clamp(0.0, max);
            self.vel = 0.0;
        }
    }

    /// Scroll so the part `top..bottom` (content coordinates) is in view.
    pub fn reveal(&mut self, top: f32, bottom: f32, view_h: f32) {
        if top < self.y {
            self.y = top;
        } else if bottom > self.y + view_h {
            self.y = bottom - view_h;
        }
    }
}

/// Difficulty colour for chips (dimmed when the song doesn't have it).
pub fn diff_chip(ctx: &mut Ctx, key: &str, r: Rect, name: &str, col: Color, on: bool, has: bool) -> bool {
    let hit = has && tap(ctx, key, r);
    if hit {
        ctx.ui.sounds.push(Sfx::UiToggle);
    }
    let fill = if on { col } else { alpha(BG1, 0.9) };
    draw::chamfer(r, 12.0, fill);
    draw::chamfer_line(r, 12.0, 2.0, alpha(if has { col } else { LINE }, if on { 1.0 } else { 0.7 }));
    let tc = if on { BG0 } else if has { mix(col, WHITE, 0.25) } else { TEXT_FAINT };
    let size = (r.h * 0.36).min(26.0);
    label(ctx, F::Hero, name, r.center().x, r.center().y + 2.0, size, r.w - 12.0, tc, Align::Center);
    hit
}

/// Two-choice switch ("LEFT | RIGHT"). Returns the new index when tapped.
pub fn segmented(ctx: &mut Ctx, key: &str, r: Rect, opts: &[&str], sel: usize) -> Option<usize> {
    let acc = ctx.stage.accent;
    let n = opts.len().max(1) as f32;
    let w = r.w / n;
    let mut out = None;
    for (i, o) in opts.iter().enumerate() {
        let c = Rect::new(r.x + i as f32 * w, r.y, w, r.h);
        if tap(ctx, &format!("{key}{i}"), c) && i != sel {
            ctx.ui.sounds.push(Sfx::UiToggle);
            out = Some(i);
        }
        let on = i == sel;
        let g = &ctx.gfx;
        draw::chamfer(Rect::new(c.x + 3.0, c.y, c.w - 6.0, c.h), 12.0, if on { acc } else { alpha(BG1, 0.9) });
        draw::text_t(g, F::Hero, o, c.center().x, c.center().y + 2.0, (r.h * 0.36).min(26.0), 0.02, if on { BG0 } else { TEXT_DIM }, Align::Center);
    }
    out
}
