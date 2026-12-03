//! What every start opens with, before the loading screen: black, the photosensitivity warning,
//! "best played with a mouse", "best with headphones", then the boot / loading screen. 25 s in
//! all, silent (the music starts with the loading screen). The warning always plays in full;
//! after it, SPACE (or ENTER / ESC / a click / the controller's A) skips to the loading screen.
//!
//! The library, song download and account check keep loading behind it. On the first start
//! (`Settings::onboarded`) it leads into the setup (onboarding.rs) instead of the boot screen.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

/// (start, end) of each card in seconds; black in between.
const WARNING: (f32, f32) = (1.0, 12.0);
const MOUSE: (f32, f32) = (13.0, 18.0);
const HEADPHONES: (f32, f32) = (19.0, 24.0);
const TOTAL: f32 = 25.0;
const FADE: f32 = 0.7;
/// The photosensitivity warning can't be skipped: only the cards after it can.
const SKIP_AFTER: f32 = WARNING.1;
const SKIP_FADE: f32 = 0.35;

/// The warning's paragraphs, in the current language.
fn warning_text() -> [&'static str; 3] {
    [t!("core.intro.warning_1"), t!("core.intro.warning_2"), t!("core.intro.warning_3")]
}

pub struct Intro {
    t: f32,
    /// Skipping: the time it started (a quick fade to black, then the loading screen).
    skip_t: Option<f32>,
    done: bool,
}

impl Intro {
    pub fn new(ctx: &mut Ctx) -> Intro {
        // The session check can run while the cards are up.
        ctx.account.start_check();
        Intro { t: 0.0, skip_t: None, done: false }
    }

    /// 0..1 visibility of a card spanning `(a, b)`.
    fn card(&self, (a, b): (f32, f32)) -> f32 {
        let k = smooth01((self.t - a) / FADE) * smooth01((b - self.t) / FADE);
        let skip = self.skip_t.map(|s| 1.0 - clamp01((self.t - s) / SKIP_FADE)).unwrap_or(1.0);
        k * skip
    }
}

fn smooth01(x: f32) -> f32 {
    let x = clamp01(x);
    x * x * (3.0 - 2.0 * x)
}

impl Scene for Intro {
    fn mobile_ui(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "intro"
    }

    fn show_cursor(&self) -> bool {
        false
    }

    /// For timed QA screenshots (`--shot intro` with TOKI_SHOT_AT).
    fn song_time(&self) -> Option<f64> {
        Some(self.t as f64)
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        let skip = is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Escape) || is_mouse_button_pressed(MouseButton::Left);
        if skip && self.skip_t.is_none() && self.t >= SKIP_AFTER {
            self.skip_t = Some(self.t);
        }
        let over = self.t >= TOTAL || self.skip_t.is_some_and(|s| self.t - s >= SKIP_FADE);
        if over && !self.done {
            self.done = true;
            // First start (or after an update to 0.4.1, or `--onboarding`): the setup, while the
            // songs download behind it; it ends in the main menu. Otherwise the boot screen.
            if super::onboarding::wanted(ctx) {
                return Some(Box::new(super::onboarding::Onboarding::new(ctx)));
            }
            return Some(Box::new(super::boot::Boot::new(ctx)));
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let g = &ctx.gfx;
        draw_rectangle(-10.0, -10.0, g.vw + 20.0, g.vh + 20.0, BLACK);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        draw_rectangle(-10.0, -10.0, vw + 20.0, vh + 20.0, BLACK);
        let acc = ctx.stage.accent;

        // ---- photosensitivity warning
        let a = self.card(WARNING);
        // Phones (phone canvas): full width, bigger type.
        let phone = g.mobile_ui;
        if a > 0.0 {
            let w = if phone { vw - 56.0 } else { 1180.0f32.min(vw - 160.0) };
            let x0 = vw / 2.0 - w / 2.0;
            let size = if phone { if vh > vw { 25.0 } else { 21.0 } } else { 24.0 };
            let lh = size * 1.48;
            let mut lines: Vec<(String, bool)> = Vec::new();
            for (i, p) in warning_text().iter().enumerate() {
                if i > 0 {
                    lines.push((String::new(), false));
                }
                for l in crate::ui::wrap_text(g, F::UiSemi, p, size, 0.0, w) {
                    lines.push((l, false));
                }
            }
            lines.push((String::new(), false));
            for l in crate::ui::wrap_text(g, F::UiBold, t!("core.intro.reduce_flashing"), size, 0.0, w) {
                lines.push((l, true));
            }
            let block = 64.0 + 60.0 + lines.len() as f32 * lh;
            let mut y = vh / 2.0 - block / 2.0;
            // warning sign
            let c = vec2(vw / 2.0, y + 24.0);
            let tri = [c + vec2(0.0, -30.0), c + vec2(32.0, 26.0), c + vec2(-32.0, 26.0)];
            draw::outline(&tri, 4.0, alpha(AMBER, a), true);
            draw_rectangle(c.x - 2.5, c.y - 12.0, 5.0, 22.0, alpha(AMBER, a));
            draw::disc(c + vec2(0.0, 17.0), 3.2, alpha(AMBER, a), 12);
            y += 64.0;
            let tsize = if phone { 44.0 } else { 40.0 };
            let title = draw::fit(g, F::Hero, t!("core.intro.warning_title"), tsize, 0.06, w);
            draw::text_t(g, F::Hero, &title, vw / 2.0, y + 30.0, tsize, 0.06, alpha(WHITE, a), Align::Center);
            y += 60.0 + lh;
            for (l, hi) in &lines {
                if !l.is_empty() {
                    let col = if *hi { alpha(acc, a) } else { alpha(TEXT, a * 0.92) };
                    draw::text_t(g, if *hi { F::UiBold } else { F::UiSemi }, l, x0, y, size, 0.0, col, Align::Left);
                }
                y += lh;
            }
        }

        // ---- best played with a mouse
        let a = self.card(MOUSE);
        if a > 0.0 {
            let k = self.t - MOUSE.0;
            let sway = (k * 1.6).sin() * 70.0;
            let c = vec2(vw / 2.0 + sway, vh * 0.40);
            if !phone {
                mouse_icon(c, 1.0, a, acc);
            }
            // the paddle it moves, mirrored under it
            let py = vh * 0.40 + 150.0;
            draw::skew(Rect::new(vw / 2.0 - 260.0, py + 8.0, 520.0, 3.0), 3.0, alpha(WHITE, 0.10 * a));
            draw::skew(Rect::new(c.x - 70.0, py, 140.0, 16.0), 6.0, alpha(acc, a));
            draw::glow(g, vec2(c.x, py + 8.0), 90.0, alpha(acc, 0.25 * a));
            let (head, sub) = if phone {
                (t!("core.intro.thumbs"), t!("core.intro.thumbs_sub"))
            } else {
                (t!("core.intro.mouse"), t!("core.intro.mouse_sub"))
            };
            let hs = draw::fit(g, F::Hero, head, 48.0, 0.05, vw - 56.0);
            draw::text_t(g, F::Hero, &hs, vw / 2.0, vh * 0.40 + 250.0, 48.0, 0.05, alpha(WHITE, a), Align::Center);
            sub_lines(g, sub, vw / 2.0, vh * 0.40 + 300.0, vw - 56.0, alpha(TEXT_DIM, a));
        }

        // ---- best with headphones
        let a = self.card(HEADPHONES);
        if a > 0.0 {
            let k = self.t - HEADPHONES.0;
            let c = vec2(vw / 2.0, vh * 0.40);
            headphones_icon(c, a, acc, k);
            let hs = draw::fit(g, F::Hero, t!("core.intro.headphones"), 48.0, 0.05, vw - 56.0);
            draw::text_t(g, F::Hero, &hs, vw / 2.0, vh * 0.40 + 250.0, 48.0, 0.05, alpha(WHITE, a), Align::Center);
            sub_lines(g, t!("core.intro.headphones_sub"), vw / 2.0, vh * 0.40 + 300.0, vw - 56.0, alpha(TEXT_DIM, a));
        }

        // ---- skip hint
        if self.skip_t.is_none() && self.t >= SKIP_AFTER {
            let ha = clamp01((self.t - SKIP_AFTER) / 0.5) * 0.7 * (1.0 - clamp01((self.t - (TOTAL - 1.0)) / 0.6));
            if phone {
                draw::text_t(g, F::UiBold, t!("core.intro.tap_to_skip"), vw / 2.0, vh - 60.0, 22.0, 0.2, alpha(TEXT_DIM, ha), Align::Center);
                return;
            }
            let label = t!("core.intro.skip");
            let lw = draw::measure(g, F::UiBold, label, 20.0, 0.16);
            let kw = draw::keycap_width(g, "SPACE", 20.0);
            let x = vw - 56.0 - lw - 14.0 - kw;
            draw::keycap(g, x, vh - 60.0, "SPACE", 20.0, alpha(WHITE, ha));
            draw::text_t(g, F::UiBold, label, x + kw + 14.0, vh - 69.0, 20.0, 0.16, alpha(TEXT_DIM, ha), Align::Left);
        }
    }
}

/// A card's line under its heading, centred on (x, y), on two lines on a narrow screen.
fn sub_lines(g: &crate::gfx::Gfx, s: &str, x: f32, y: f32, w: f32, col: Color) {
    for (i, l) in crate::ui::wrap_text(g, F::UiSemi, s, 22.0, 0.0, w).iter().take(2).enumerate() {
        draw::text_t(g, F::UiSemi, l, x, y + i as f32 * 32.0, 22.0, 0.0, col, Align::Center);
    }
}

/// A computer mouse, outlined, left button lit.
fn mouse_icon(c: Vec2, s: f32, a: f32, acc: Color) {
    let (w, h, r) = (96.0 * s, 150.0 * s, 48.0 * s);
    // rounded-rectangle outline: top and bottom arcs joined by straight sides
    let mut pts = Vec::new();
    let top = c.y - h / 2.0 + r;
    let bot = c.y + h / 2.0 - r;
    for i in 0..=16 {
        let ang = std::f32::consts::PI + std::f32::consts::PI * i as f32 / 16.0;
        pts.push(vec2(c.x + ang.cos() * w / 2.0, top + ang.sin() * r));
    }
    for i in 0..=16 {
        let ang = std::f32::consts::PI * i as f32 / 16.0;
        pts.push(vec2(c.x + ang.cos() * w / 2.0, bot + ang.sin() * r));
    }
    // lit left button (quarter of the top dome)
    let mut btn = vec![vec2(c.x, top - r + 2.0 * s)];
    for i in 0..=8 {
        let ang = std::f32::consts::PI * 1.5 - std::f32::consts::PI * 0.5 * i as f32 / 8.0;
        btn.push(vec2(c.x + ang.cos() * (w / 2.0 - 5.0 * s), top + ang.sin() * (r - 5.0 * s)));
    }
    btn.push(vec2(c.x - w / 2.0 + 5.0 * s, top + 6.0 * s));
    btn.push(vec2(c.x, top + 6.0 * s));
    draw::poly(&btn, alpha(acc, 0.85 * a));
    draw::outline(&pts, 4.0 * s, alpha(WHITE, a), true);
    draw_line(c.x, top - r, c.x, top + 6.0 * s, 3.0 * s, alpha(WHITE, a));
    draw_line(c.x - w / 2.0, top + 6.0 * s, c.x + w / 2.0, top + 6.0 * s, 3.0 * s, alpha(WHITE, a));
    // scroll wheel
    draw_rectangle(c.x - 5.0 * s, top - 26.0 * s, 10.0 * s, 24.0 * s, alpha(WHITE, a));
}

/// Headphones with sound rings pulsing out of the ear cups.
fn headphones_icon(c: Vec2, a: f32, acc: Color, t: f32) {
    let r = 92.0;
    // headband: the upper half circle
    draw::arc(c + vec2(0.0, 20.0), r, 10.0, std::f32::consts::PI, std::f32::consts::TAU, alpha(WHITE, a), 40);
    for side in [-1.0f32, 1.0] {
        let cup = Rect::new(c.x + side * r - 26.0, c.y + 20.0, 52.0, 86.0);
        draw::chamfer(cup, 14.0, alpha(WHITE, a));
        draw::chamfer(Rect::new(cup.x + 8.0, cup.y + 8.0, cup.w - 16.0, cup.h - 16.0), 9.0, alpha(acc, 0.9 * a));
        // sound rings
        for i in 0..3 {
            let ph = ((t * 0.9 + i as f32 / 3.0) % 1.0).max(0.0);
            let rr = 70.0 + ph * 90.0;
            let ca = (1.0 - ph) * 0.55 * a;
            let mid = if side < 0.0 { std::f32::consts::PI } else { 0.0 };
            draw::arc(vec2(cup.center().x, cup.center().y), rr, 4.0, mid - 0.55, mid + 0.55, alpha(acc, ca), 18);
        }
    }
}
