//! "Controller connected: play the controller tutorial?" — offered once, on a menu, the first
//! time a controller shows up (plugged in, or already there at launch). The answer is saved
//! (`settings.pad_tutorial_asked`); the tutorial stays in Settings → CONTROLS.
//!
//! Runs from the main loop over whatever menu is open: it reads its keys and clicks first, then
//! the scene underneath gets no input that frame.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::prompts::{self, Glyph};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

use crate::input::is_key_pressed;

pub struct PadPrompt {
    t: f32,
    name: Option<String>,
    /// Where the mouse really is (widgets underneath see it parked far away).
    mouse: Vec2,
}

pub enum Answer {
    Open,
    Yes,
    No,
}

fn panel(vw: f32, vh: f32) -> Rect {
    Rect::new(vw / 2.0 - 400.0, vh / 2.0 - 190.0, 800.0, 380.0)
}

fn buttons(vw: f32, vh: f32) -> (Rect, Rect) {
    let p = panel(vw, vh);
    (Rect::new(p.x + 60.0, p.y + p.h - 124.0, 380.0, 64.0), Rect::new(p.x + p.w - 60.0 - 260.0, p.y + p.h - 124.0, 260.0, 64.0))
}

impl PadPrompt {
    pub fn new() -> PadPrompt {
        PadPrompt { t: 0.0, name: crate::input::pad_name(), mouse: Vec2::ZERO }
    }

    /// Keys and clicks; call before the scene updates (which then gets no input).
    pub fn update(&mut self, ctx: &mut Ctx) -> Answer {
        self.t += ctx.dt;
        self.mouse = ctx.ui.mouse;
        if self.t < 0.25 {
            return Answer::Open;
        }
        let (yes, no) = buttons(ctx.gfx.vw, ctx.gfx.vh);
        let click_yes = ctx.ui.pressed && yes.contains(self.mouse);
        let click_no = ctx.ui.pressed && no.contains(self.mouse);
        if click_yes || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Space) {
            ctx.play(Sfx::UiSelect);
            return Answer::Yes;
        }
        if click_no || is_key_pressed(KeyCode::Escape) {
            ctx.play(Sfx::UiBack);
            return Answer::No;
        }
        Answer::Open
    }

    pub fn draw(&self, ctx: &Ctx) {
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        let (vw, vh) = (g.vw, g.vh);
        let k = ease_out_cubic(clamp01(self.t / 0.3));
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.72 * k));
        let mut p = panel(vw, vh);
        p.y += (1.0 - k) * 30.0;
        draw::chamfer(p, 24.0, alpha(hex(0x0d0a1e), 0.98 * k));
        draw::chamfer_line(p, 24.0, 1.5, alpha(acc, 0.85 * k));
        let x = p.x + 60.0;
        draw::text_t(g, F::UiBold, t!("core.pad.connected"), x, p.y + 58.0, 15.0, 0.4, alpha(acc, k), Align::Left);
        let name = crate::i18n::upper(&self.name.clone().unwrap_or_else(|| t!("core.pad.your_controller").into()));
        let name = draw::fit(g, F::Hero, &name, 38.0, 0.02, p.w - 120.0);
        draw::text_t(g, F::Hero, &name, x, p.y + 104.0, 38.0, 0.02, alpha(WHITE, k), Align::Left);
        let q = draw::fit(g, F::UiSemi, t!("core.pad.question"), 20.0, 0.02, p.w - 120.0);
        draw::text_t(g, F::UiSemi, &q, x, p.y + 152.0, 20.0, 0.02, alpha(TEXT, k), Align::Left);
        for (i, l) in crate::ui::wrap_text(g, F::Ui, t!("core.pad.hint"), 16.0, 0.02, p.w - 120.0).iter().take(2).enumerate() {
            draw::text_t(g, F::Ui, l, x, p.y + 184.0 + i as f32 * 22.0, 16.0, 0.02, alpha(TEXT_DIM, k), Align::Left);
        }
        let (yes, no) = buttons(vw, vh);
        let pad = prompts::active();
        for (r, label, glyph, key, primary) in [(yes, t!("core.pad.play_tutorial"), Glyph::A, "ENTER", true), (no, t!("core.pad.not_now"), Glyph::B, "ESC", false)] {
            let r = Rect::new(r.x, r.y + (1.0 - k) * 30.0, r.w, r.h);
            let over = r.contains(self.mouse);
            let sk = r.h * 0.28;
            if primary {
                draw::skew_grad(r, sk, alpha(acc, (0.85 + if over { 0.15 } else { 0.0 }) * k), alpha(mix(acc, FUCHSIA, 0.5), 0.9 * k));
            } else {
                draw::skew(r, sk, alpha(mix(BG1, acc, if over { 0.15 } else { 0.0 }), 0.9 * k));
                draw::skew_line(r, sk, 1.5, alpha(mix(LINE, acc, if over { 1.0 } else { 0.3 }), k));
            }
            let col = if primary { BG0 } else { TEXT };
            let gw = if pad { prompts::width(glyph, 18.0) } else { draw::measure(g, F::UiBold, key, 13.0, 0.1) + 18.0 };
            // A long label gets smaller type rather than spilling out of the button.
            let room = r.w - sk - gw - 14.0 - 36.0;
            let size = (22.0 * room / draw::measure(g, F::UiBold, label, 22.0, 0.12).max(1.0)).clamp(15.0, 22.0);
            let label = &draw::fit(g, F::UiBold, label, size, 0.12, room);
            let tw = draw::measure(g, F::UiBold, label, size, 0.12);
            let x0 = r.x + r.w / 2.0 + sk / 2.0 - (tw + gw + 14.0) / 2.0;
            let cy = r.y + r.h / 2.0;
            if pad {
                prompts::draw(g, glyph, x0, cy, 18.0, k);
            } else {
                draw::keycap(g, x0, cy, key, 13.0, alpha(col, k));
            }
            draw::text_t(g, F::UiBold, label, x0 + gw + 14.0, cy, size, 0.12, alpha(col, k), Align::Left);
        }
    }
}

/// Answer the prompt: save that it was asked; YES starts the controller tutorial.
pub fn answer(ctx: &mut Ctx, yes: bool) -> Option<Box<dyn Scene>> {
    ctx.settings.pad_tutorial_asked = true;
    ctx.settings.save();
    if !yes {
        return None;
    }
    let s = super::title::start_pad_tutorial(ctx);
    if s.is_none() {
        ctx.online.toast(t!("core.pad.no_song"), false);
    }
    s
}
