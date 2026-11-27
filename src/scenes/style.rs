//! The 0.4.1 look for the screens around the menus (results, the pause menu, friends, login,
//! calibration, the boot and intro screens, the loading card, the report dialogs), in the
//! main menu's language (home.rs, shell.rs): flat near-black plates leaning on a slant with a
//! solid colour line underneath, big thin titles, small caps labels behind a diamond.
//!
//! Every element comes in one after the other (`enter`, `Ticks`: a soft rising tick as each
//! lands), leans out on hover, and a chosen one is outlined in white with a diamond on its left.

use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

pub use super::shell::{slant, PLATE};

/// Body text and quiet labels: neutral greys (the theme's dim text leans violet).
pub const DIM: Color = hex(0xa9adba);
pub const FAINT: Color = hex(0x6a6e7c);
/// The main menu's colour lines.
pub const TEAL: Color = hex(0x43c9b8);
pub const BLUE: Color = hex(0x5b8cff);
pub const ORANGE: Color = hex(0xf0a640);
pub const SLATE: Color = hex(0x8f9bb3);
pub const GREEN: Color = hex(0x3fbf8f);

/// Delay between elements coming in, and how long each takes.
pub const STAGGER: f32 = 0.055;
pub const IN: f32 = 0.42;

/// How far element `i` (in order of appearance) is in at time `t` on its screen (0..1, not
/// eased: `ease_out_back` it for the snap).
pub fn enter(t: f32, i: usize) -> f32 {
    clamp01((t - 0.06 - i as f32 * STAGGER) / IN)
}

/// The sideways offset of an element at entrance `k`: in from the left, with the overshoot.
pub fn slide(k: f32, dist: f32) -> f32 {
    -(1.0 - ease_out_back(k)) * dist
}

/// The rising ticks as elements land (`hover_sfx` up the scale, one per element).
#[derive(Default, Clone, Copy)]
pub struct Ticks(pub usize);

impl Ticks {
    /// Play the ticks of the elements (of `n`) that landed by time `t`.
    pub fn run(&mut self, ctx: &Ctx, t: f32, n: usize) {
        while self.0 < n && t >= 0.06 + self.0 as f32 * STAGGER + IN * 0.5 {
            ctx.hover_sfx(self.0);
            self.0 += 1;
        }
    }
}

/// The largest size up to `size` at which `s` fits `max_w` (not below half).
pub fn fit_size(g: &Gfx, f: F, s: &str, size: f32, tracking: f32, max_w: f32) -> f32 {
    let w = draw::measure(g, f, s, size, tracking);
    if w <= max_w || w <= 0.0 {
        size
    } else {
        (size * max_w / w).max(size * 0.5)
    }
}

/// ◆ LABEL: small caps with wide tracking behind a little diamond, left at `x`, centred on `y`.
/// Shrinks (then cuts) to `max_w`. Returns the width it took.
#[allow(clippy::too_many_arguments)]
pub fn kicker(g: &Gfx, text: &str, x: f32, y: f32, size: f32, max_w: f32, col: Color, a: f32) -> f32 {
    if a <= 0.0 {
        return 0.0;
    }
    let tr = 0.34;
    let d = size * 0.34;
    let room = (max_w - d * 2.0 - size * 0.8).max(10.0);
    let sz = fit_size(g, F::UiBold, text, size, tr, room).max(size * 0.75);
    let s = draw::fit(g, F::UiBold, text, sz, tr, room);
    draw::diamond(vec2(x + d, y), d, alpha(col, a));
    let tx = x + d * 2.0 + size * 0.8;
    draw::text_t(g, F::UiBold, &s, tx, y, sz, tr, alpha(col, a), Align::Left);
    tx - x + draw::measure(g, F::UiBold, &s, sz, tr)
}

/// A centred small caps label with a diamond on each side.
pub fn kicker_c(g: &Gfx, text: &str, cx: f32, y: f32, size: f32, max_w: f32, col: Color, a: f32) {
    if a <= 0.0 {
        return;
    }
    let tr = 0.38;
    let sz = fit_size(g, F::UiBold, text, size, tr, max_w - 60.0).max(size * 0.75);
    let s = draw::fit(g, F::UiBold, text, sz, tr, max_w - 60.0);
    let w = draw::measure(g, F::UiBold, &s, sz, tr);
    draw::diamond(vec2(cx - w / 2.0 - 18.0, y), size * 0.27, alpha(col, a));
    draw::diamond(vec2(cx + w / 2.0 + 18.0, y), size * 0.27, alpha(col, a));
    draw::text_t(g, F::UiBold, &s, cx, y, sz, tr, alpha(col, a), Align::Center);
}

/// A big thin title (Exo 2 Light), shrunk to fit `max_w`.
#[allow(clippy::too_many_arguments)]
pub fn title(g: &Gfx, text: &str, x: f32, y: f32, size: f32, max_w: f32, col: Color, align: Align) {
    let sz = fit_size(g, F::Light, text, size, 0.0, max_w);
    let s = draw::fit(g, F::Light, text, sz, 0.0, max_w);
    draw::text_t(g, F::Light, &s, x, y, sz, 0.0, col, align);
}

/// Wrapped body text (F::Ui), at most `max_lines`; returns the lines drawn.
#[allow(clippy::too_many_arguments)]
pub fn body(g: &Gfx, text: &str, x: f32, y: f32, size: f32, w: f32, max_lines: usize, col: Color, align: Align) -> usize {
    let lines = crate::ui::wrap_text(g, F::Ui, text, size, 0.01, w);
    let lh = size * 1.48;
    for (i, l) in lines.iter().take(max_lines).enumerate() {
        draw::text_t(g, F::Ui, l, x, y + i as f32 * lh, size, 0.01, col, align);
    }
    lines.len().min(max_lines)
}

/// A slanted plate: soft shadow, the flat near-black body (warmed toward `tint` by `hot`), a
/// faint sheen along the top. Returns its corners.
pub fn plate(r: Rect, sk: f32, a: f32, hot: f32, tint: Color) -> [Vec2; 4] {
    let pts = slant(r, sk);
    if a <= 0.0 {
        return pts;
    }
    draw::poly(&pts.map(|q| q + vec2(5.0, 11.0)), alpha(BLACK, 0.3 * a));
    draw::poly(&pts, alpha(mix(PLATE, mix(PLATE, tint, 0.16), hot), PLATE.a * a));
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    draw::poly(&[pts[0], pts[1], vec2(x + w - sk * 0.15, y + h * 0.15), vec2(x + sk * 0.85, y + h * 0.15)], alpha(WHITE, (0.03 + 0.04 * hot) * a));
    pts
}

/// A plate filled with a colour (the primary action: the song's accent).
pub fn plate_fill(r: Rect, sk: f32, a: f32, hot: f32, col: Color) -> [Vec2; 4] {
    let pts = slant(r, sk);
    if a <= 0.0 {
        return pts;
    }
    draw::poly(&pts.map(|q| q + vec2(5.0, 11.0)), alpha(BLACK, 0.3 * a));
    draw::poly(&pts, alpha(mix(col, WHITE, 0.12 * hot), a));
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    draw::poly(&[pts[0], pts[1], vec2(x + w - sk * 0.2, y + h * 0.2), vec2(x + sk * 0.8, y + h * 0.2)], alpha(WHITE, (0.12 + 0.08 * hot) * a));
    pts
}

/// The solid colour line under a plate.
pub fn edge(r: Rect, sk: f32, col: Color, a: f32) {
    if a <= 0.0 {
        return;
    }
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    let t = (h * 0.06).clamp(3.0, 5.0);
    draw::poly(&[vec2(x + 12.0, y + h + 5.0), vec2(x + w - sk - 8.0, y + h + 5.0), vec2(x + w - sk - 8.0 - t * 0.4, y + h + 5.0 + t), vec2(x + 12.0 - t * 0.4, y + h + 5.0 + t)], alpha(col, a));
}

/// The selection: a white outline and a glowing diamond on the plate's left.
pub fn selected(g: &Gfx, pts: &[Vec2; 4], r: Rect, k: f32, a: f32) {
    if k <= 0.01 || a <= 0.0 {
        return;
    }
    draw::outline(pts, 2.0, alpha(WHITE, 0.6 * k * a), true);
    let c = vec2(r.x - 22.0, r.y + r.h / 2.0);
    g.additive(true);
    draw::glow_raw(g, c, 26.0, alpha(WHITE, 0.35 * k * a));
    g.additive(false);
    draw::diamond(c, 7.0 * k, alpha(WHITE, a));
}

/// A dark island for a group of things (a card, a dialog): flat near-black, two corners cut,
/// a hairline rim and a solid colour line along its left edge.
pub fn panel(r: Rect, a: f32, line: Color) {
    if a <= 0.0 {
        return;
    }
    let c = 18.0f32.min(r.w / 4.0).min(r.h / 4.0);
    let pts = [vec2(r.x + c, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h - c), vec2(r.x + r.w - c, r.y + r.h), vec2(r.x, r.y + r.h), vec2(r.x, r.y + c)];
    draw::poly(&pts.map(|p| p + vec2(0.0, 12.0)), alpha(BLACK, 0.25 * a));
    draw::poly(&pts, alpha(Color::new(0.065, 0.06, 0.095, 1.0), 0.94 * a));
    draw::outline(&pts, 1.0, alpha(WHITE, 0.08 * a), true);
    if line.a > 0.0 {
        draw::poly(&[vec2(r.x, r.y + c + 6.0), vec2(r.x + 3.0, r.y + c + 9.0), vec2(r.x + 3.0, r.y + r.h - 6.0), vec2(r.x, r.y + r.h - 6.0)], alpha(line, line.a * a));
    }
}

/// A thin progress line (track + fill), `p` 0..1.
pub fn bar(x: f32, y: f32, w: f32, p: f32, col: Color, a: f32) {
    draw_rectangle(x, y, w, 3.0, alpha(WHITE, 0.1 * a));
    draw_rectangle(x, y, w * clamp01(p), 3.0, alpha(col, a));
}

/// Three diamonds chasing each other round a little circle (busy).
pub fn spinner(c: Vec2, t: f32, col: Color, a: f32) {
    for i in 0..3 {
        let ph = (t * 2.2 - i as f32 * 0.22).rem_euclid(1.0);
        let off = Vec2::from_angle(ph * std::f32::consts::TAU) * 14.0;
        draw::diamond(c + off, 5.5 - i as f32 * 1.3, alpha(mix(col, WHITE, 0.3), a * (1.0 - i as f32 * 0.25)));
    }
}

// ------------------------------------------------------------------ buttons

/// A slanted plate button's look.
#[derive(Clone, Copy)]
pub struct Btn<'a> {
    pub label: &'a str,
    /// The colour line underneath (and the hover tint).
    pub edge: Color,
    /// Filled with this colour (the primary action) instead of the dark plate.
    pub fill: Option<Color>,
    /// Keyboard / controller focus.
    pub sel: bool,
    pub enabled: bool,
    /// Entrance, 0..1 (`enter`).
    pub k: f32,
    /// Its place in the screen's order: the hover tick climbs the scale with it.
    pub index: usize,
    /// A key drawn on its left (R, C…).
    pub key: Option<&'a str>,
    /// The label's face: big thin (`F::Light`, natural case) or small caps (`F::UiBold`).
    pub font: F,
    pub size: f32,
    /// What a click plays (`None`: the caller does).
    pub sound: Option<Sfx>,
    /// A small caps line under a big thin label.
    pub sub: &'a str,
}

impl<'a> Btn<'a> {
    /// A small caps action plate.
    pub fn new(label: &'a str, edge: Color) -> Btn<'a> {
        Btn { label, edge, fill: None, sel: false, enabled: true, k: 1.0, index: 0, key: None, font: F::UiBold, size: 18.0, sound: Some(Sfx::UiSelect), sub: "" }
    }
    /// A big thin choice plate (the pause menu's).
    pub fn big(label: &'a str, edge: Color, size: f32) -> Btn<'a> {
        Btn { font: F::Light, size, ..Btn::new(label, edge) }
    }
    pub fn fill(mut self, c: Color) -> Self {
        self.fill = Some(c);
        self
    }
    pub fn sel(mut self, on: bool) -> Self {
        self.sel = on;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn k(mut self, k: f32) -> Self {
        self.k = k;
        self
    }
    pub fn index(mut self, i: usize) -> Self {
        self.index = i;
        self
    }
    pub fn key(mut self, key: &'a str) -> Self {
        self.key = Some(key);
        self
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }
    pub fn sound(mut self, s: Option<Sfx>) -> Self {
        self.sound = s;
        self
    }
    pub fn sub(mut self, s: &'a str) -> Self {
        self.sub = s;
        self
    }
}

/// Ink that reads on a filled plate of colour `c`.
pub fn ink_on(c: Color) -> Color {
    if c.r * 0.3 + c.g * 0.59 + c.b * 0.11 > 0.62 {
        BG0
    } else {
        WHITE
    }
}

/// A slanted plate button at `r` (`id`: its widget key). In from the left with `b.k`, leans
/// out on hover, outlined with a diamond when it has the keyboard focus. True when clicked.
pub fn button(ctx: &mut Ctx, id: &str, r: Rect, b: Btn) -> bool {
    let wid = crate::ui::id(id);
    let live = b.enabled && b.k > 0.9;
    let over = live && r.contains(ctx.ui.mouse);
    if over {
        ctx.ui.hot_at(wid, b.index);
    }
    let h = ctx.ui.anim(wid, over || (b.sel && b.enabled), 16.0);
    let clicked = over && ctx.ui.pressed && !ctx.ui.consumed;
    if clicked {
        ctx.ui.consumed = true;
        if let Some(s) = b.sound {
            ctx.ui.sounds.push(s);
        }
    }
    draw_button(&ctx.gfx, r, &b, h, if b.sel { 1.0 } else { h });
    clicked
}

/// Draw a plate button: `h` how far it leans out (hover), `mark` the selection outline.
pub fn draw_button(g: &Gfx, r: Rect, b: &Btn, h: f32, mark: f32) {
    if b.k <= 0.01 {
        return;
    }
    let e = ease_out_back(b.k);
    let al = clamp01(b.k * 2.0) * if b.enabled { 1.0 } else { 0.5 };
    let sk = 40.0f32.min(r.h * 0.38);
    let rr = Rect::new(r.x - (1.0 - e) * 70.0 + 10.0 * ease_out_cubic(h), r.y, r.w, r.h);
    let pts = match b.fill {
        Some(c) if b.enabled => plate_fill(rr, sk, al, h, c),
        _ => plate(rr, sk, al, h, b.edge),
    };
    if b.fill.is_none() || !b.enabled {
        edge(rr, sk, b.edge, (0.7 + 0.3 * h) * al);
    }
    selected(g, &pts, rr, mark * if b.enabled { 1.0 } else { 0.0 }, al);
    let ink = match b.fill {
        Some(c) if b.enabled => ink_on(c),
        _ if b.font == F::Light => WHITE,
        _ => mix(DIM, WHITE, h),
    };
    let mut x0 = rr.x + sk * 0.6 + 18.0;
    if let Some(key) = b.key {
        let ks = (r.h * 0.24).min(15.0);
        x0 += draw::keycap(g, x0, rr.y + rr.h / 2.0, key, ks, alpha(ink, al * 0.85)) + 12.0;
    }
    let room = rr.x + rr.w - sk * 0.6 - 14.0 - x0;
    let tr = if b.font == F::Light { 0.0 } else { 0.22 };
    let sz = fit_size(g, b.font, b.label, b.size, tr, room);
    let s = draw::fit(g, b.font, b.label, sz, tr, room);
    let cy = rr.y + rr.h / 2.0;
    if b.font == F::Light {
        let ty = if b.sub.is_empty() { cy } else { rr.y + rr.h * 0.42 };
        draw::text_t(g, b.font, &s, x0 + 4.0, ty, sz, tr, alpha(ink, al), Align::Left);
        if !b.sub.is_empty() {
            let small = rr.h < 90.0;
            let (ss, str_) = if small { (11.0, 0.2) } else { (13.0, 0.26) };
            let sy = rr.y + rr.h - if small { 15.0 } else { 22.0 };
            draw::diamond(vec2(x0 + 9.0, sy), if small { 3.0 } else { 3.5 }, alpha(ink, 0.6 * al));
            let sub = draw::fit(g, F::UiBold, b.sub, ss, str_, room - 20.0);
            draw::text_t(g, F::UiBold, &sub, x0 + 20.0, sy, ss, str_, alpha(ink, 0.62 * al), Align::Left);
        }
    } else {
        let cx = (x0 + rr.x + rr.w - sk * 0.6 - 14.0) / 2.0;
        draw::text_t(g, b.font, &s, cx, cy, sz, tr, alpha(ink, al), Align::Center);
    }
}

/// A frame for a text field (`r`: the field itself): a dark slanted plate around it with the
/// colour line underneath, the label above it in small caps. `focus` lights it.
pub fn field_frame(g: &Gfx, r: Rect, label: &str, focus: f32, col: Color, a: f32) {
    if a <= 0.0 {
        return;
    }
    let fr = Rect::new(r.x - 14.0, r.y - 10.0, r.w + 28.0, r.h + 20.0);
    let sk = 18.0;
    let pts = plate(fr, sk, a, focus, col);
    edge(fr, sk, mix(alpha(SLATE, 0.6), col, focus), a);
    if focus > 0.01 {
        draw::outline(&pts, 1.5, alpha(WHITE, 0.45 * focus * a), true);
    }
    if !label.is_empty() {
        kicker(g, label, fr.x + 4.0, fr.y - 18.0, 13.0, fr.w, mix(DIM, WHITE, focus), a);
    }
}
