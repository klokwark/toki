//! Immediate-mode UI kit with the Toki look: skewed neon buttons,
//! bracketed focus, settings rows (slider, switch, picker, button) and text fields.

use std::collections::HashMap;

use crate::gfx::draw::{self, Align, F};
use crate::gfx::icons::{self, Icon};
use crate::gfx::Gfx;
use crate::sfx::Sfx;
use crate::util::*;
use macroquad::miniquad;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_down, is_key_pressed};

pub mod theme {
    use crate::util::hex;
    use macroquad::prelude::Color;
    pub const BG0: Color = hex(0x07060f);
    pub const BG1: Color = hex(0x0f0c22);
    pub const BG2: Color = hex(0x18143a);
    pub const LINE: Color = hex(0x2c2660);
    pub const CYAN: Color = hex(0x3df2ff);
    pub const FUCHSIA: Color = hex(0xff3dd0);
    pub const IRIS: Color = hex(0x8b5cff);
    pub const AMBER: Color = hex(0xffcf3d);
    pub const CORAL: Color = hex(0xff3d5a);
    pub const MINT: Color = hex(0xa6ff3d);
    pub const TEXT: Color = hex(0xf2f0ff);
    pub const TEXT_DIM: Color = hex(0x8f88c2);
    pub const TEXT_FAINT: Color = hex(0x534c86);
}
use theme::*;

pub struct Ui {
    pub mouse: Vec2,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub rpressed: bool,
    pub wheel: f32,
    pub hot: u64,
    last_hot: u64,
    /// Hover sounds: the hot widget's place in this frame's drawing order (or what `hot_at`
    /// said), so the hover tick climbs a scale down a list. `hover_n` counts the widgets so far.
    hot_index: (u64, usize),
    hover_n: (u64, usize),
    /// The hover tick to play at the end of the frame (`Ctx::end_frame_sounds`): the new hot
    /// widget's index.
    pub hover_sound: Option<usize>,
    /// The slider / scroll tick to play at the end of the frame: the value (0..1).
    pub tick_sound: Option<f32>,
    pub active: u64,
    pub focus: u64,
    anim: HashMap<u64, f32>,
    pub dt: f32,
    pub time: f32,
    pub mouse_moved: bool,
    last_mouse: Vec2,
    pub sounds: Vec<Sfx>,
    pub chars: Vec<char>,
    pub accent: Color,
    /// Widgets on neutral, matte-black surfaces (the Song Builder) instead of the menus' indigo.
    pub neutral: bool,
    /// Set by widgets this frame when they consumed the click.
    pub consumed: bool,
    caret_t: f32,
    /// Backspace auto-repeat timer.
    bs_t: f32,
    /// Keyboard / controller focus for scenes that opt in (Settings): the widgets drawn this
    /// frame are numbered in order and `knav_focus` is the one under the cursor. The scene sets
    /// `knav` (this frame's keys) during update; without `knav.on` nothing changes.
    pub knav_focus: Option<usize>,
    pub knav: KNav,
    /// Where this frame's focusable widgets are, in keyboard order (scrolling lists keep the
    /// focused one in view with it).
    pub knav_rects: Vec<Rect>,
    /// The same for the previous frame.
    pub knav_prev: Vec<Rect>,
    /// Phones: the finger as menu input (tap, scroll, drag), see mobile.rs.
    touch: crate::mobile::TouchMenu,
    /// Phones: is the on-screen keyboard up (a text field has focus)?
    keyboard_up: bool,
}

/// This frame's navigation keys for focused widgets.
#[derive(Clone, Copy, Default)]
pub struct KNav {
    pub on: bool,
    pub left: bool,
    pub right: bool,
    pub activate: bool,
}

/// Options for [`Ui::text_field_ex`].
pub struct FieldOpts<'a> {
    pub numeric: bool,
    /// Draw diamonds instead of the characters (passwords).
    pub masked: bool,
    pub max_chars: usize,
    /// Faint text shown while empty and unfocused.
    pub placeholder: &'a str,
    pub enabled: bool,
    /// Tab / Enter / Esc and clicks elsewhere don't unfocus: the scene handles them.
    pub scene_keys: bool,
}

impl Default for FieldOpts<'_> {
    fn default() -> Self {
        FieldOpts { numeric: false, masked: false, max_chars: 80, placeholder: "", enabled: true, scene_keys: false }
    }
}

/// Typed / pasted characters a text field takes: no control characters, no macOS private-use
/// key codes (arrow keys arrive as U+F700..), digits only for numeric fields.
fn accept_char(c: char, numeric: bool) -> bool {
    if c.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&c) {
        return false;
    }
    !numeric || c.is_ascii_digit() || c == '.' || c == '-'
}

pub fn id(s: &str) -> u64 {
    hash_str(s)
}

impl Ui {
    pub fn new() -> Ui {
        Ui {
            mouse: Vec2::ZERO,
            down: false,
            pressed: false,
            released: false,
            rpressed: false,
            wheel: 0.0,
            hot: 0,
            last_hot: 0,
            hot_index: (0, 0),
            hover_n: (0, 0),
            hover_sound: None,
            tick_sound: None,
            active: 0,
            focus: 0,
            anim: HashMap::new(),
            dt: 0.016,
            time: 0.0,
            mouse_moved: false,
            last_mouse: Vec2::ZERO,
            sounds: Vec::new(),
            chars: Vec::new(),
            accent: CYAN,
            neutral: false,
            consumed: false,
            caret_t: 0.0,
            bs_t: 0.0,
            knav_focus: None,
            knav: KNav::default(),
            touch: Default::default(),
            keyboard_up: false,
            knav_rects: Vec::new(),
            knav_prev: Vec::new(),
        }
    }

    /// The next widget in keyboard order (drawn at `r`): is it the focused one?
    fn knext(&mut self, r: Rect) -> bool {
        let i = self.knav_rects.len();
        self.knav_rects.push(r);
        self.knav.on && self.knav_focus == Some(i)
    }

    /// Will the next widget in keyboard order be the focused one? (Without counting it.)
    fn knext_peek(&self) -> bool {
        self.knav.on && self.knav_focus == Some(self.knav_rects.len())
    }

    /// Outline the focused widget.
    fn kmark(&self, r: Rect) {
        draw::chamfer_line(Rect::new(r.x - 5.0, r.y - 5.0, r.w + 10.0, r.h + 10.0), 10.0, 2.0, alpha(WHITE, 0.8));
    }

    /// Scenes that opt in: move the focus with ↑ / ↓ (keyboard, D-pad, stick); the mouse
    /// moving hides it again.
    pub fn knav_update(&mut self, up: bool, down: bool, left: bool, right: bool, activate: bool) -> bool {
        let n = self.knav_prev.len();
        let before = self.knav_focus;
        if self.mouse_moved && !(up || down || left || right || activate) {
            self.knav_focus = None;
        }
        if n > 0 && (up || down) {
            self.knav_focus = Some(match self.knav_focus {
                None => 0,
                Some(i) if down => (i + 1).min(n - 1),
                Some(i) => i.saturating_sub(1),
            });
        }
        if n > 0 && self.knav_focus.is_none() && (left || right || activate) {
            self.knav_focus = Some(0);
            self.knav = KNav { on: true, ..KNav::default() };
            return before != self.knav_focus;
        }
        if let Some(i) = self.knav_focus {
            self.knav_focus = Some(i.min(n.saturating_sub(1)));
        }
        self.knav = KNav { on: true, left, right, activate };
        before != self.knav_focus && self.knav_focus.is_some()
    }

    /// Take this frame's clicks, wheel and typing out (give them back with `put_input`).
    pub fn take_input(&mut self) -> (bool, bool, bool, f32, Vec<char>) {
        let s = (self.pressed, self.released, self.rpressed, self.wheel, std::mem::take(&mut self.chars));
        self.block_input();
        s
    }

    pub fn put_input(&mut self, s: (bool, bool, bool, f32, Vec<char>)) {
        (self.pressed, self.released, self.rpressed, self.wheel, self.chars) = s;
    }

    /// Withhold this frame's clicks, wheel and typing (see `input::block_frame`).
    pub fn block_input(&mut self) {
        self.pressed = false;
        self.released = false;
        self.rpressed = false;
        self.wheel = 0.0;
        self.chars.clear();
    }

    pub fn begin(&mut self, g: &Gfx, dt: f32, time: f32) {
        self.dt = dt;
        self.time = time;
        self.mouse = g.mouse();
        self.mouse_moved = (self.mouse - self.last_mouse).length() > 0.5;
        self.last_mouse = self.mouse;
        self.down = is_mouse_button_down(MouseButton::Left);
        self.pressed = is_mouse_button_pressed(MouseButton::Left);
        self.released = is_mouse_button_released(MouseButton::Left);
        self.rpressed = is_mouse_button_pressed(MouseButton::Right);
        let (_, wy) = mouse_wheel();
        self.wheel = wy;
        if crate::mobile::active() {
            // A tap clicks, a vertical drag scrolls, a sideways drag moves sliders.
            let p = self.touch.filter(self.mouse, self.down, self.pressed, self.released);
            self.down = p.down;
            self.pressed = p.pressed;
            self.released = p.released;
            self.wheel += p.wheel;
            // The on-screen keyboard follows text field focus.
            if self.typing() != self.keyboard_up {
                self.keyboard_up = self.typing();
                #[cfg(target_os = "android")]
                macroquad::miniquad::window::show_keyboard(self.keyboard_up);
            }
        }
        self.chars.clear();
        while let Some(c) = get_char_pressed() {
            self.chars.push(c);
        }
        if self.hot != 0 && self.hot != self.last_hot {
            // Widgets that set `hot` by hand without `hot_at` play the first step.
            self.hover_sound = Some(if self.hot_index.0 == self.hot { self.hot_index.1 } else { 0 });
        }
        self.last_hot = self.hot;
        self.hot = 0;
        self.hover_n = (0, 0);
        self.consumed = false;
        self.neutral = false;
        if !self.down {
            self.active = 0;
        }
        self.caret_t += dt;
        self.knav_prev = std::mem::take(&mut self.knav_rects);
        self.knav = KNav::default();
    }

    pub fn hover(&self, r: Rect) -> bool {
        r.contains(self.mouse)
    }

    /// Make `id` the hot (hovered) widget as item `index` of a list: its hover tick sits that
    /// many steps up the scale. For custom widgets; the ones here number themselves.
    pub fn hot_at(&mut self, id: u64, index: usize) {
        self.hot = id;
        self.hot_index = (id, index);
    }

    /// Count `id` as the next widget in drawing order (once, however many of its parts ask)
    /// and make it hot when `over`.
    fn mark_hot(&mut self, id: u64, over: bool) {
        if self.hover_n.0 != id {
            self.hover_n = (id, self.hover_n.1 + 1);
        }
        if over {
            self.hot_at(id, self.hover_n.1 - 1);
        }
    }

    /// Queue a slider / scroll tick for this frame at `value01` (0..1).
    pub fn tick(&mut self, value01: f32) {
        self.tick_sound = Some(value01);
    }

    /// Animated 0..1 value tracking `on`.
    pub fn anim(&mut self, id: u64, on: bool, rate: f32) -> f32 {
        let v = self.anim.entry(id).or_insert(0.0);
        *v = damp(*v, if on { 1.0 } else { 0.0 }, rate, self.dt);
        *v
    }

    fn interact(&mut self, id: u64, r: Rect) -> (bool, bool) {
        let over = self.hover(r);
        self.mark_hot(id, over);
        let clicked = over && self.pressed && !self.consumed;
        if clicked {
            self.consumed = true;
            self.active = id;
        }
        (over, clicked)
    }

    // ------------------------------------------------------------ widgets

    /// Skewed neon button. `primary` fills with the accent color.
    fn bg1(&self) -> Color {
        if self.neutral { hex(0x2b3035) } else { BG1 }
    }
    fn bg2(&self) -> Color {
        if self.neutral { hex(0x343a40) } else { BG2 }
    }
    fn line(&self) -> Color {
        if self.neutral { hex(0x495057) } else { LINE }
    }

    pub fn button(&mut self, g: &Gfx, key: &str, r: Rect, label: &str, primary: bool) -> bool {
        self.button_ex(g, key, r, label, primary, true)
    }

    pub fn button_ex(&mut self, g: &Gfx, key: &str, r: Rect, label: &str, primary: bool, enabled: bool) -> bool {
        let id = id(key);
        let kf = self.knext(r);
        let (over, mut clicked) = if enabled { self.interact(id, r) } else { (false, false) };
        if kf {
            self.kmark(r);
            clicked |= enabled && self.knav.activate;
        }
        let over = over || kf;
        let h = self.anim(id, over, 14.0);
        let acc = self.accent;
        let sk = r.h * 0.28;
        let lift = h * 3.0;
        let rr = Rect::new(r.x, r.y - lift, r.w, r.h);
        // Translations run long: the label shrinks a little, then is cut, rather than spill out.
        let room = r.w - sk - 20.0;
        if !enabled {
            draw::skew(rr, sk, alpha(self.bg2(), 0.6));
            draw::skew_line(rr, sk, 1.5, alpha(self.line(), 0.8));
            let (label, size) = fit_label(g, F::UiSemi, label, r.h * 0.38, 0.12, room);
            draw::text_t(g, F::UiSemi, &label, rr.x + rr.w / 2.0 + sk / 2.0, rr.y + rr.h / 2.0, size, 0.12, TEXT_FAINT, Align::Center);
            return false;
        }
        if primary {
            draw::skew_grad(rr, sk, alpha(acc, 0.85 + 0.15 * h), alpha(mix(acc, FUCHSIA, 0.5), 0.85 + 0.15 * h));
            g.additive(true);
            draw::glow_ellipse_raw(g, vec2(rr.x + rr.w / 2.0, rr.y + rr.h / 2.0), rr.w * 0.7, rr.h * 1.4, alpha(acc, 0.12 + 0.2 * h));
            g.additive(false);
            let (label, size) = fit_label(g, F::UiBold, label, r.h * 0.4, 0.14, room);
            draw::text_t(g, F::UiBold, &label, rr.x + rr.w / 2.0 + sk / 2.0, rr.y + rr.h / 2.0, size, 0.14, BG0, Align::Center);
        } else {
            draw::skew(rr, sk, alpha(mix(self.bg1(), acc, 0.12 * h), 0.85));
            draw::skew_line(rr, sk, 1.5 + h, alpha(mix(self.line(), acc, h), 1.0));
            // sweeping highlight
            if h > 0.01 {
                let w = rr.w * h;
                draw::skew(Rect::new(rr.x, rr.y + rr.h - 3.0, w, 3.0), 0.0, alpha(acc, h));
            }
            let (label, size) = fit_label(g, F::UiSemi, label, r.h * 0.38, 0.12, room);
            draw::text_t(g, F::UiSemi, &label, rr.x + rr.w / 2.0 + sk / 2.0, rr.y + rr.h / 2.0, size, 0.12, mix(TEXT_DIM, TEXT, h), Align::Center);
        }
        if clicked {
            self.sounds.push(Sfx::UiSelect);
        }
        clicked
    }

    /// Small square icon-ish button with a text glyph.
    pub fn chip(&mut self, g: &Gfx, key: &str, r: Rect, label: &str, selected: bool, color: Color) -> bool {
        let id = id(key);
        let kf = self.knext(r);
        let (over, mut clicked) = self.interact(id, r);
        if kf {
            self.kmark(r);
            clicked |= self.knav.activate;
        }
        let over = over || kf;
        let h = self.anim(id, over || selected, 16.0);
        draw::chamfer(r, 6.0, alpha(mix(self.bg1(), color, 0.18 * h + if selected { 0.25 } else { 0.0 }), 0.92));
        draw::chamfer_line(r, 6.0, 1.5, alpha(mix(self.line(), color, h), 1.0));
        let (label, size) = fit_label(g, F::UiBold, label, r.h * 0.42, 0.08, r.w - 12.0);
        draw::text_t(g, F::UiBold, &label, r.x + r.w / 2.0, r.y + r.h / 2.0, size, 0.08, if selected { color } else { mix(TEXT_DIM, TEXT, h) }, Align::Center);
        if clicked {
            self.sounds.push(Sfx::UiToggle);
        }
        clicked
    }

    /// `chip` in the 0.4.1 look (song select's filters and mods): a small slanted plate that
    /// takes `color` when selected and gets a white rim on hover. Same keys, focus and sound.
    pub fn plate_chip(&mut self, g: &Gfx, key: &str, r: Rect, label: &str, selected: bool, color: Color) -> bool {
        let id = id(key);
        let kf = self.knext(r);
        let (over, mut clicked) = self.interact(id, r);
        if kf {
            self.kmark(r);
            clicked |= self.knav.activate;
        }
        let over = over || kf;
        let h = self.anim(id, over, 18.0);
        let sk = (r.h * 0.32).min(14.0);
        let pts = crate::scenes::shell::slant(r, sk);
        let plate = crate::scenes::shell::PLATE;
        draw::poly(&pts.map(|p| p + vec2(3.0, 6.0)), alpha(BLACK, 0.25));
        draw::poly(&pts, if selected { mix(plate, color, 0.85) } else { mix(plate, WHITE, 0.05 * h) });
        if h > 0.01 {
            draw::outline(&pts, 1.5, alpha(WHITE, 0.55 * h), true);
        }
        let ink = if selected { if color.r * 0.3 + color.g * 0.59 + color.b * 0.11 > 0.6 { BG0 } else { WHITE } } else { mix(TEXT_DIM, TEXT, h) };
        let (label, size) = fit_label(g, F::UiBold, label, r.h * 0.38, 0.12, r.w - sk * 2.0 - 8.0);
        draw::text_t(g, F::UiBold, &label, r.x + r.w / 2.0, r.y + r.h / 2.0, size, 0.12, ink, Align::Center);
        if clicked {
            self.sounds.push(Sfx::UiToggle);
        }
        clicked
    }

    // ------------------------------------------------------------ settings rows
    //
    // A settings row: an icon, the label and a dim description on the left, the control on the
    // right (`row_ctl`; on narrow rows a wide control goes under the text). Hovering anywhere on
    // the row lights it up; the keyboard focus outlines it.

    /// The text side of a settings row: hover fill and accent tick, icon, label, description.
    /// `h` is how lit it is (hover / focus, 0..1).
    pub fn row_text(&self, g: &Gfx, r: Rect, t: &RowText, h: f32) {
        let k = row_k(g);
        let acc = self.accent;
        if h > 0.01 {
            draw::chamfer(r, 10.0 * k, alpha(mix(self.bg1(), acc, 0.12), 0.9 * h));
            draw::poly(&[vec2(r.x, r.y + 10.0 * k), vec2(r.x + 4.0, r.y + 14.0 * k), vec2(r.x + 4.0, r.y + r.h - 6.0), vec2(r.x, r.y + r.h - 2.0)], alpha(acc, h));
        }
        let (tx, tw) = row_text_col(g, r, t.ctl);
        let text_h = if stacked(g, r.w, t.ctl) { r.h - BAND * k } else { r.h };
        let ly = if t.desc.is_empty() { r.y + text_h / 2.0 } else { r.y + 25.0 * k };
        if let Some(i) = t.icon {
            icons::draw(i, vec2(r.x + 31.0 * k, ly), 26.0 * k, mix(TEXT_DIM, acc, h));
        }
        let label = draw::fit(g, F::UiSemi, t.label, 21.0 * k, 0.06, tw);
        draw::text_t(g, F::UiSemi, &label, tx, ly, 21.0 * k, 0.06, mix(TEXT, WHITE, h), Align::Left);
        for (i, l) in t.desc.iter().enumerate() {
            draw::text_t(g, F::Ui, l, tx, r.y + (48.0 + 22.0 * i as f32) * k, 16.0 * k, 0.02, mix(TEXT_DIM, TEXT, 0.25 * h), Align::Left);
        }
    }

    /// Hover / focus amount of a row: lit while the mouse is over it, it's focused or dragged.
    fn row_lit(&mut self, id: u64, r: Rect, focused: bool) -> f32 {
        let over = self.hover(r);
        self.mark_hot(id, over);
        self.anim(id ^ 0x2f2f, over || focused || self.active == id, 14.0)
    }

    /// Slider row (drag or click on the track; ← → step with the keyboard). Returns true while
    /// the value changes.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, g: &Gfx, key: &str, r: Rect, t: &RowText, v: &mut f32, min: f32, max: f32, step: f32, fmt: &dyn Fn(f32) -> String) -> bool {
        let id = id(key);
        let k = row_k(g);
        let kf = self.knext(r);
        let ctl = row_ctl(g, r, t.ctl);
        let (_, clicked) = self.interact(id, ctl);
        let h = self.row_lit(id, r, kf);
        self.row_text(g, r, t, h);
        if kf {
            self.kmark(r);
        }
        let cy = ctl.y + ctl.h / 2.0;
        let track = Rect::new(ctl.x + 8.0 * k, cy - 3.0 * k, ctl.w - 112.0 * k, 6.0 * k);
        let old = *v;
        if kf && (self.knav.left || self.knav.right) {
            let st = if step > 0.0 { step } else { (max - min) / 20.0 };
            let d = if self.knav.right { st } else { -st };
            *v = (((*v + d) / st).round() * st).clamp(min, max);
            self.sounds.push(Sfx::UiScroll);
        }
        if clicked || (self.active == id && self.down) {
            let t = clamp01((self.mouse.x - track.x) / track.w);
            let mut nv = min + (max - min) * t;
            if step > 0.0 {
                nv = (nv / step).round() * step;
            }
            *v = nv.clamp(min, max);
        }
        let f = clamp01((*v - min) / (max - min));
        draw::skew(track, 0.0, alpha(self.bg2(), 1.0));
        draw::grad_h(Rect::new(track.x, track.y, track.w * f, track.h), alpha(self.accent, 0.5), self.accent);
        let kx = track.x + track.w * f;
        draw::diamond(vec2(kx, cy), (9.0 + 3.0 * h) * k, mix(TEXT, self.accent, 0.3));
        g.additive(true);
        draw::glow_raw(g, vec2(kx, cy), 26.0 * k, alpha(self.accent, 0.25 + 0.3 * h));
        g.additive(false);
        draw::text_t(g, F::Mono, &fmt(*v), ctl.x + ctl.w - 6.0 * k, cy, 21.0 * k, 0.0, TEXT, Align::Right);
        if (*v - old).abs() > 1e-6 {
            if clicked {
                self.sounds.push(Sfx::UiScroll);
            } else if self.active == id {
                // Dragging: a tick whose pitch follows the knob.
                self.tick(f);
            }
        }
        (*v - old).abs() > 1e-6
    }

    /// On / off switch row: a click anywhere on the row flips it.
    pub fn toggle(&mut self, g: &Gfx, key: &str, r: Rect, t: &RowText, v: &mut bool) -> bool {
        let id = id(key);
        let k = row_k(g);
        let kf = self.knext(r);
        let (_, mut clicked) = self.interact(id, r);
        let h = self.row_lit(id, r, kf);
        self.row_text(g, r, t, h);
        if kf {
            self.kmark(r);
            clicked |= self.knav.activate || (self.knav.left && *v) || (self.knav.right && !*v);
        }
        if clicked {
            *v = !*v;
            self.sounds.push(Sfx::UiToggle);
        }
        let on = self.anim(id ^ 0x55, *v, 16.0);
        let ctl = row_ctl(g, r, t.ctl);
        let cy = ctl.y + ctl.h / 2.0;
        let sw = Rect::new(ctl.x + ctl.w - 84.0 * k, cy - 14.0 * k, 80.0 * k, 28.0 * k);
        draw::skew(sw, 8.0 * k, alpha(mix(self.bg2(), self.accent, 0.25 * on), 1.0));
        draw::skew_line(sw, 8.0 * k, 1.5, alpha(mix(self.line(), self.accent, on.max(0.4 * h)), 1.0));
        let kx = lerp(sw.x + 6.0 * k, sw.x + sw.w - 34.0 * k, on);
        draw::skew(Rect::new(kx, sw.y + 4.0 * k, 30.0 * k, sw.h - 8.0 * k), 6.0 * k, mix(TEXT_FAINT, self.accent, on));
        let (word, col) = if *v { (t!("core.common.on"), self.accent) } else { (t!("core.common.off"), TEXT_FAINT) };
        draw::text_t(g, F::UiBold, word, sw.x - 16.0 * k, cy, 17.0 * k, 0.12, col, Align::Right);
        clicked
    }

    /// Picker row: ‹ value ›. The left arrow steps back, the rest of the row forward.
    pub fn cycle(&mut self, g: &Gfx, key: &str, r: Rect, t: &RowText, opts: &[&str], idx: &mut usize) -> bool {
        let id = id(key);
        let k = row_k(g);
        let kf = self.knext(r);
        let (_, clicked) = self.interact(id, r);
        let h = self.row_lit(id, r, kf);
        self.row_text(g, r, t, h);
        let old = *idx;
        if kf {
            self.kmark(r);
            if self.knav.left {
                *idx = (*idx + opts.len() - 1) % opts.len();
            } else if self.knav.right || self.knav.activate {
                *idx = (*idx + 1) % opts.len();
            }
        }
        let ctl = row_ctl(g, r, t.ctl);
        let cy = ctl.y + ctl.h / 2.0;
        let bx = Rect::new(ctl.x, cy - 21.0 * k, ctl.w, 42.0 * k);
        let back = Rect::new(bx.x, ctl.y, 56.0 * k, ctl.h);
        if clicked {
            if back.contains(self.mouse) {
                *idx = (*idx + opts.len() - 1) % opts.len();
            } else {
                *idx = (*idx + 1) % opts.len();
            }
        }
        draw::chamfer(bx, 8.0 * k, alpha(mix(self.bg2(), self.accent, 0.1 * h), 0.9));
        draw::chamfer_line(bx, 8.0 * k, 1.0, alpha(mix(self.line(), self.accent, 0.6 * h), 1.0));
        let arrow = alpha(self.accent, 0.6 + 0.4 * h);
        icons::draw(Icon::Left, vec2(bx.x + 24.0 * k, cy), 22.0 * k, arrow);
        icons::draw(Icon::Right, vec2(bx.x + bx.w - 24.0 * k, cy), 22.0 * k, arrow);
        let shown = draw::fit(g, F::UiBold, opts[*idx], 18.0 * k, 0.12, bx.w - 96.0 * k);
        draw::text_t(g, F::UiBold, &shown, bx.x + bx.w / 2.0, cy, 18.0 * k, 0.12, TEXT, Align::Center);
        if *idx != old {
            self.sounds.push(Sfx::UiToggle);
        }
        *idx != old
    }

    /// Row with a button (`label`) in the control column. True when the button is pressed.
    #[allow(clippy::too_many_arguments)]
    pub fn row_button(&mut self, g: &Gfx, key: &str, r: Rect, t: &RowText, label: &str, primary: bool, enabled: bool) -> bool {
        let k = row_k(g);
        // Lit with the row, but only the button is a target (and makes the hover sound).
        let focused = self.knext_peek();
        let h = self.anim(id(key) ^ 0x7070, self.hover(r) || focused, 14.0);
        self.row_text(g, r, t, h);
        let ctl = row_ctl(g, r, t.ctl);
        let b = Rect::new(ctl.x, ctl.y + ctl.h / 2.0 - 24.0 * k, ctl.w - 14.0 * k, 48.0 * k);
        self.button_ex(g, key, b, label, primary, enabled)
    }

    /// Text field with options: masking, length cap, placeholder, disabled state, and
    /// `scene_keys` (Tab / Enter / Esc are left to the scene, e.g. the login form).
    /// Paste with Cmd+V / Ctrl+V; hold Backspace to repeat. Returns true when committed.
    pub fn text_field_ex(&mut self, g: &Gfx, key: &str, r: Rect, label: &str, value: &mut String, o: &FieldOpts) -> bool {
        let id = id(key);
        let (over, clicked) = if o.enabled { self.interact(id, r) } else { (false, false) };
        let mut committed = false;
        if clicked {
            if self.focus != id {
                self.caret_t = 0.0;
            }
            self.focus = id;
        } else if self.pressed && !over && self.focus == id && !o.scene_keys {
            self.focus = 0;
            committed = true;
        }
        let focused = self.focus == id && o.enabled;
        let h = self.anim(id, over || focused, 14.0);
        if focused {
            self.edit_focused(value, o);
            if !o.scene_keys {
                if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Tab) {
                    self.focus = 0;
                    committed = true;
                    self.sounds.push(Sfx::UiToggle);
                }
                if is_key_pressed(KeyCode::Escape) {
                    self.focus = 0;
                    committed = true;
                }
            }
        }
        let dim = if o.enabled { 1.0 } else { 0.45 };
        draw::chamfer(r, 6.0, alpha(mix(BG0, self.accent, 0.06 * h), 0.95));
        draw::chamfer_line(r, 6.0, 1.0 + h, alpha(mix(self.line(), self.accent, h), dim));
        if !label.is_empty() {
            draw::text_t(g, F::Ui, label, r.x + 12.0, r.y - 12.0, 15.0, 0.18, alpha(if focused { TEXT } else { TEXT_DIM }, dim), Align::Left);
        }
        let size = r.h * 0.42;
        let avail = r.w - 40.0;
        let cy = r.y + r.h / 2.0;
        let caret_x;
        if value.is_empty() {
            if !o.placeholder.is_empty() && !focused {
                draw::text_t(g, F::UiSemi, o.placeholder, r.x + 14.0, cy, size, 0.0, alpha(TEXT_FAINT, dim), Align::Left);
            }
            caret_x = r.x + 16.0;
        } else if o.masked {
            // Diamonds instead of letters; the newest ones stay in view.
            let step = (size * 0.78).max(10.0);
            let n = value.chars().count();
            let fit = ((avail / step) as usize).max(1);
            let shown = n.min(fit);
            for i in 0..shown {
                draw::diamond(vec2(r.x + 14.0 + step * 0.5 + i as f32 * step, cy), size * 0.22, alpha(TEXT, dim));
            }
            caret_x = r.x + 14.0 + shown as f32 * step + 4.0;
        } else {
            // Long text: keep the end (where the caret is) visible.
            let mut shown: String = value.clone();
            if draw::measure(g, F::UiSemi, &shown, size, 0.0) > avail {
                let chars: Vec<char> = value.chars().collect();
                let mut start = 0;
                while start < chars.len() {
                    shown = format!("…{}", chars[start..].iter().collect::<String>());
                    if draw::measure(g, F::UiSemi, &shown, size, 0.0) <= avail {
                        break;
                    }
                    start += 1;
                }
            }
            draw::text_t(g, F::UiSemi, &shown, r.x + 14.0, cy, size, 0.0, alpha(TEXT, dim), Align::Left);
            caret_x = r.x + 16.0 + draw::measure(g, F::UiSemi, &shown, size, 0.0);
        }
        if focused && (self.caret_t * 2.0) as i32 % 2 == 0 {
            draw_line(caret_x, r.y + r.h * 0.22, caret_x, r.y + r.h * 0.78, 2.0, self.accent);
        }
        committed
    }

    /// Multi-line text box: typing like `text_field_ex` (Tab / Enter / Esc are left to the
    /// scene), the text word-wrapped with its end in view. Returns true when clicked.
    pub fn text_area(&mut self, g: &Gfx, key: &str, r: Rect, value: &mut String, o: &FieldOpts) -> bool {
        let id = id(key);
        let (over, clicked) = if o.enabled { self.interact(id, r) } else { (false, false) };
        if clicked {
            if self.focus != id {
                self.caret_t = 0.0;
            }
            self.focus = id;
        }
        let focused = self.focus == id && o.enabled;
        let h = self.anim(id, over || focused, 14.0);
        if focused {
            self.edit_focused(value, o);
        }
        let dim = if o.enabled { 1.0 } else { 0.45 };
        draw::chamfer(r, 6.0, alpha(mix(BG0, self.accent, 0.06 * h), 0.95));
        draw::chamfer_line(r, 6.0, 1.0 + h, alpha(mix(self.line(), self.accent, h), dim));
        let size = 18.0;
        let lh = size * 1.45;
        let (x, y0) = (r.x + 14.0, r.y + 12.0 + lh / 2.0);
        if value.is_empty() {
            if !o.placeholder.is_empty() && !focused {
                draw::text_t(g, F::UiSemi, o.placeholder, x, y0, size, 0.0, alpha(TEXT_FAINT, dim), Align::Left);
            }
            if focused && (self.caret_t * 2.0) as i32 % 2 == 0 {
                draw_line(x + 2.0, y0 - lh * 0.32, x + 2.0, y0 + lh * 0.32, 2.0, self.accent);
            }
            return clicked;
        }
        // Only the end is shown: wrap the last ~1500 characters (from a word start).
        let n = value.chars().count();
        let tail: String = if n > 1500 {
            let t: String = value.chars().skip(n - 1500).collect();
            t.split_once(' ').map(|(_, b)| b.to_string()).unwrap_or(t)
        } else {
            value.clone()
        };
        let lines = wrap_text(g, F::UiSemi, &tail, size, 0.0, r.w - 34.0);
        let fit = (((r.h - 16.0) / lh).floor() as usize).max(1);
        let first = lines.len().saturating_sub(fit);
        for (i, l) in lines[first..].iter().enumerate() {
            draw::text_t(g, F::UiSemi, l, x, y0 + i as f32 * lh, size, 0.0, alpha(TEXT, dim), Align::Left);
        }
        if focused && (self.caret_t * 2.0) as i32 % 2 == 0 {
            let last = lines.len() - first - 1;
            let cx = x + 2.0 + draw::measure(g, F::UiSemi, lines.last().map(|s| s.as_str()).unwrap_or(""), size, 0.0);
            let cy = y0 + last as f32 * lh;
            draw_line(cx, cy - lh * 0.32, cx, cy + lh * 0.32, 2.0, self.accent);
        }
        clicked
    }

    /// Typing into the focused field: characters, Cmd/Ctrl+V paste, Backspace (held: repeats;
    /// with Cmd/Ctrl: clears).
    fn edit_focused(&mut self, value: &mut String, o: &FieldOpts) {
        let before = value.chars().count();
        // Cmd (mac) / Ctrl (Windows) shortcuts never type their letter. Ctrl+Alt is AltGr
        // on Windows keyboards ('@' on a German layout), so that still types.
        // "Pressed" too: a quick Ctrl+V can press and release Ctrl within one frame.
        let held = |a: KeyCode, b: KeyCode| is_key_down(a) || is_key_down(b) || is_key_pressed(a) || is_key_pressed(b);
        let cmd = held(KeyCode::LeftSuper, KeyCode::RightSuper);
        let ctrl = held(KeyCode::LeftControl, KeyCode::RightControl);
        let alt = held(KeyCode::LeftAlt, KeyCode::RightAlt);
        let shortcut = cmd || (ctrl && !alt);
        if !shortcut {
            for &c in &self.chars.clone() {
                if accept_char(c, o.numeric) && value.chars().count() < o.max_chars {
                    value.push(c);
                }
            }
        }
        if shortcut && is_key_pressed(KeyCode::V) {
            if let Some(clip) = miniquad::window::clipboard_get() {
                for c in clip.chars() {
                    if value.chars().count() >= o.max_chars {
                        break;
                    }
                    if accept_char(c, o.numeric) {
                        value.push(c);
                    }
                }
            }
        }
        // Backspace: one char per press, repeating while held. Cmd/Ctrl+Backspace clears.
        if is_key_pressed(KeyCode::Backspace) {
            if shortcut {
                value.clear();
            } else {
                value.pop();
            }
            self.bs_t = -0.45;
        } else if is_key_down(KeyCode::Backspace) {
            self.bs_t += self.dt;
            while self.bs_t > 0.0 {
                value.pop();
                self.bs_t -= 0.035;
            }
        }
        if value.chars().count() != before {
            self.caret_t = 0.0;
        }
    }

    pub fn typing(&self) -> bool {
        self.focus != 0
    }
}

/// `label` at `size`, or up to a quarter smaller, then cut with "…", to fit `max_w`: (text, size).
pub fn fit_label(g: &Gfx, f: F, label: &str, size: f32, tracking: f32, max_w: f32) -> (String, f32) {
    let w = draw::measure(g, f, label, size, tracking);
    if w <= max_w {
        return (label.to_string(), size);
    }
    let size = (size * max_w / w).max(size * 0.75);
    (draw::fit(g, f, label, size, tracking, max_w), size)
}

/// The pieces of a paragraph a line may break between: (what joins it to the piece before, the
/// piece). Words joined by a space; in Japanese single characters (with their punctuation and
/// brackets kept on the right side, see `draw::breakable`), joined by nothing.
fn wrap_pieces(para: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    for (wi, word) in para.split(' ').enumerate() {
        let sep = if wi == 0 { "" } else { " " };
        let mut start = 0;
        let mut prev: Option<char> = None;
        for (i, c) in word.char_indices() {
            if prev.is_some_and(|p| draw::breakable(p, c)) {
                out.push((if start == 0 { sep } else { "" }, &word[start..i]));
                start = i;
            }
            prev = Some(c);
        }
        out.push((if start == 0 { sep } else { "" }, &word[start..]));
    }
    out
}

/// Greedy line wrap to `max_w` (line breaks kept; words too long for a line are split). Lines
/// break at spaces, and in Japanese between characters (not before 、。」 or after 「).
/// Spaces are kept, so a trailing space while typing still moves the caret.
pub fn wrap_text(g: &Gfx, f: F, s: &str, size: f32, tracking: f32, max_w: f32) -> Vec<String> {
    let mut out = Vec::new();
    let gap = |a: Option<char>, b: Option<char>| match (a, b) {
        (Some(a), Some(b)) if draw::tracked(a, b) => tracking * size,
        _ => 0.0,
    };
    let mut buf = String::new();
    for para in s.split('\n') {
        let (mut cur, mut cur_w) = (String::new(), 0.0);
        for (i, (sep, piece)) in wrap_pieces(para).into_iter().enumerate() {
            buf.clear();
            buf.push_str(sep);
            buf.push_str(piece);
            let next_w = cur_w + gap(cur.chars().last(), buf.chars().next()) + draw::measure(g, f, &buf, size, tracking);
            if i == 0 || next_w <= max_w {
                cur.push_str(&buf);
                cur_w = next_w;
            } else {
                out.push(std::mem::take(&mut cur));
                cur.push_str(piece);
                cur_w = draw::measure(g, f, piece, size, tracking);
            }
            // A word wider than the line: cut it by characters.
            if cur_w > max_w {
                let (mut line, mut w, mut last) = (String::new(), 0.0, None);
                for ch in cur.chars() {
                    let cw = draw::measure(g, f, ch.encode_utf8(&mut [0u8; 4]), size, 0.0);
                    let gw = gap(last, Some(ch));
                    if w + gw + cw > max_w && !line.is_empty() {
                        out.push(std::mem::take(&mut line));
                        w = 0.0;
                    } else {
                        w += gw;
                    }
                    line.push(ch);
                    w += cw;
                    last = Some(ch);
                }
                cur_w = w;
                cur = line;
            }
        }
        out.push(cur);
    }
    out
}

/// What a settings row says: an optional leading icon, the label, and a dim description under
/// it, already wrapped to the row (`row_lines`); and what kind of control it has.
#[derive(Clone, Copy)]
pub struct RowText<'a> {
    pub icon: Option<Icon>,
    pub label: &'a str,
    pub desc: &'a [String],
    pub ctl: RowCtl,
}

/// What a settings row has on its right: nothing, something small (a switch, a short value) that
/// always stays beside the text, or something wide (slider, picker, buttons) that goes under the
/// text on narrow rows (phones held upright).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowCtl {
    None,
    Small,
    Wide,
}

/// Settings rows are drawn this much larger on phones (thumbs, a smaller canvas).
pub fn row_k(g: &Gfx) -> f32 {
    if g.mobile_ui {
        1.3
    } else {
        1.0
    }
}

/// Height a wide control takes under the text of a narrow row.
const BAND: f32 = 56.0;

/// Rows narrower than this (times `row_k`) put wide controls under their text.
const NARROW: f32 = 700.0;

/// Does a row `w` wide put its control (of kind `c`) under the text?
fn stacked(g: &Gfx, w: f32, c: RowCtl) -> bool {
    c == RowCtl::Wide && w < NARROW * row_k(g)
}

/// A settings row's control rect: the right column, or a wide control's band under the text
/// on a narrow row.
pub fn row_ctl(g: &Gfx, r: Rect, c: RowCtl) -> Rect {
    let k = row_k(g);
    if stacked(g, r.w, c) {
        let x = r.x + 62.0 * k;
        return Rect::new(x, r.y + r.h - BAND * k, r.x + r.w - 16.0 * k - x, (BAND - 8.0) * k);
    }
    let w = if r.w < NARROW * k { 190.0 * k } else { (r.w * 0.36).clamp(220.0, 340.0 * k) };
    Rect::new(r.x + r.w - w - 16.0 * k, r.y, w, r.h)
}

/// A settings row's text column (after the icon, before the control): x and width.
pub fn row_text_col(g: &Gfx, r: Rect, c: RowCtl) -> (f32, f32) {
    let k = row_k(g);
    let x = r.x + 62.0 * k;
    // Narrow rows: the text has the whole width unless a small control sits beside it.
    let end = if r.w < NARROW * k && c != RowCtl::Small { r.x + r.w - 16.0 * k } else { row_ctl(g, r, RowCtl::Small).x - 28.0 * k };
    (x, end - x)
}

/// A description wrapped to the text column of a settings row `w` wide.
pub fn row_lines(g: &Gfx, w: f32, desc: &str, c: RowCtl) -> Vec<String> {
    if desc.is_empty() {
        return Vec::new();
    }
    let (_, tw) = row_text_col(g, Rect::new(0.0, 0.0, w, 0.0), c);
    wrap_text(g, F::Ui, desc, 16.0 * row_k(g), 0.02, tw)
}

/// Height of a settings row `w` wide with `lines` lines of description.
pub fn row_h(g: &Gfx, w: f32, lines: usize, c: RowCtl) -> f32 {
    let k = row_k(g);
    let text = if lines == 0 { 62.0 * k } else { (50.0 + 22.0 * lines as f32) * k };
    if stacked(g, w, c) {
        text + (BAND - 6.0) * k
    } else {
        text
    }
}

/// Section header: small tracked label with a rule.
pub fn header(g: &Gfx, x: f32, y: f32, w: f32, label: &str, color: Color) {
    draw::text_t(g, F::UiBold, label, x, y, 16.0, 0.32, color, Align::Left);
    let lw = draw::measure(g, F::UiBold, label, 16.0, 0.32);
    draw_line(x + lw + 16.0, y, x + w, y, 1.0, alpha(color, 0.35));
    draw::diamond(vec2(x + w, y), 3.5, color);
}

/// Key hint pill, e.g. [ESC] BACK
pub fn key_hint(g: &Gfx, x: f32, y: f32, key: &str, label: &str, align_right: bool) -> f32 {
    if crate::prompts::active() {
        let gs = if key == "ANY KEY" { vec![crate::prompts::Glyph::A] } else { crate::prompts::for_keys(key) };
        if !gs.is_empty() {
            let kw = crate::prompts::width_all(&gs, 15.0);
            let lw = draw::measure(g, F::UiSemi, label, 15.0, 0.16);
            let total = kw + 10.0 + lw;
            let x0 = if align_right { x - total } else { x };
            crate::prompts::draw_all(g, &gs, x0, y, 15.0, 1.0);
            draw::text_t(g, F::UiSemi, label, x0 + kw + 10.0, y, 15.0, 0.16, TEXT_DIM, Align::Left);
            return total;
        }
    }
    let key = draw::key_text(key);
    let kw = draw::measure(g, F::UiBold, key, 15.0, 0.08) + 18.0;
    let lw = draw::measure(g, F::UiSemi, label, 15.0, 0.16);
    let total = kw + 10.0 + lw;
    let x0 = if align_right { x - total } else { x };
    let kr = Rect::new(x0, y - 14.0, kw, 28.0);
    draw::chamfer(kr, 5.0, alpha(TEXT, 0.12));
    draw::chamfer_line(kr, 5.0, 1.0, alpha(TEXT, 0.45));
    draw::text_t(g, F::UiBold, key, kr.x + kw / 2.0, y, 15.0, 0.08, TEXT, Align::Center);
    draw::text_t(g, F::UiSemi, label, x0 + kw + 10.0, y, 15.0, 0.16, TEXT_DIM, Align::Left);
    total
}

/// Top-left "ESC / BACK" key-cap (clickable). Returns true when clicked or Esc pressed.
pub fn esc_back(ui: &mut Ui, g: &Gfx, label: &str) -> bool {
    let r = Rect::new(28.0, 24.0, 120.0, 70.0);
    let over = ui.hover(r);
    if over {
        ui.hot = id("esc_back");
    }
    let h = ui.anim(id("esc_back"), over, 14.0);
    let c = mix(TEXT_DIM, TEXT, h);
    if crate::prompts::active() {
        crate::prompts::draw(g, crate::prompts::Glyph::B, 34.0, 44.0, 16.0, 0.6 + 0.4 * h);
    } else {
        draw::keycap(g, 34.0, 44.0, "ESC", 16.0, c);
    }
    draw::text_t(g, F::UiBold, label, 34.0, 78.0, 17.0, 0.2, c, Align::Left);
    let clicked = over && ui.pressed && !ui.consumed;
    if clicked {
        ui.consumed = true;
    }
    let pressed = clicked || (is_key_pressed(KeyCode::Escape) && !ui.typing());
    if pressed {
        ui.sounds.push(Sfx::UiBack);
    }
    pressed
}

/// Bottom-right slanted "NEXT ↵" style action button: a flat plate in `color` that leans out
/// on hover.
pub fn next_button(ui: &mut Ui, g: &Gfx, label: &str, color: Color) -> bool {
    let size = 30.0;
    let w = draw::measure(g, F::Hero, label, size, 0.1) + 120.0;
    let r = Rect::new(g.vw - w - 44.0, g.vh - 96.0, w, 62.0);
    let over = ui.hover(r);
    let key = id("next_button");
    if over {
        ui.hot = key;
    }
    let h = ui.anim(key, over, 16.0);
    let sk = 24.0;
    let rr = Rect::new(r.x - h * 14.0, r.y, r.w + h * 14.0, r.h);
    let pts = crate::scenes::shell::slant(rr, sk);
    draw::poly(&pts.map(|p| p + vec2(6.0, 12.0)), alpha(BLACK, 0.32));
    draw::poly(&pts, mix(color, WHITE, 0.12 * h));
    draw::poly(&[pts[0], pts[1], vec2(pts[1].x - sk * 0.2, rr.y + rr.h * 0.2), vec2(pts[0].x - sk * 0.2, rr.y + rr.h * 0.2)], alpha(WHITE, 0.12 + 0.08 * h));
    if h > 0.01 {
        draw::outline(&pts, 2.0, alpha(WHITE, 0.7 * h), true);
    }
    let ink = if color.r * 0.3 + color.g * 0.59 + color.b * 0.11 > 0.62 { BG0 } else { WHITE };
    draw::text_t(g, F::Hero, label, rr.x + rr.w / 2.0 - 16.0, rr.y + rr.h / 2.0, size, 0.1, ink, Align::Center);
    // Return-key glyph (A with a controller).
    let gx = rr.x + rr.w - 50.0;
    let gy = rr.y + rr.h / 2.0;
    if crate::prompts::active() {
        crate::prompts::draw(g, crate::prompts::Glyph::A, gx - 14.0, gy, 15.0, 1.0);
    } else {
        draw_line(gx + 10.0, gy - 10.0, gx + 10.0, gy + 2.0, 3.0, ink);
        draw_line(gx + 11.5, gy + 2.0, gx - 6.0, gy + 2.0, 3.0, ink);
        draw::poly(&[vec2(gx - 12.0, gy + 2.0), vec2(gx - 4.0, gy - 5.0), vec2(gx - 4.0, gy + 9.0)], ink);
    }
    let clicked = over && ui.pressed && !ui.consumed;
    if clicked {
        ui.consumed = true;
    }
    let go = clicked || ((is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter)) && !ui.typing());
    if go {
        ui.sounds.push(Sfx::UiSelect);
    }
    go
}

/// Width `hint_bar` needs for these hints.
pub fn hint_bar_width(g: &Gfx, hints: &[(&str, &str)]) -> f32 {
    let pad = crate::prompts::active();
    let mut w = 0.0;
    for (keys, label) in hints {
        if pad {
            let gs = crate::prompts::for_keys(keys);
            if gs.is_empty() {
                continue;
            }
            w += crate::prompts::width_all(&gs, 14.0) + 6.0;
        } else {
            for k in keys.split(' ') {
                w += draw::keycap_width(g, k, 14.0) + 6.0;
            }
        }
        w += draw::measure(g, F::UiSemi, label, 17.0, 0.04) + 6.0 + 34.0;
    }
    w
}

/// `hint_bar`, dropping hints from the front until the rest fit in `max_w`.
pub fn hint_bar_fit(g: &Gfx, x_right: f32, y: f32, max_w: f32, hints: &[(&str, &str)]) {
    let mut from = 0;
    while from < hints.len() && hint_bar_width(g, &hints[from..]) > max_w {
        from += 1;
    }
    hint_bar(g, x_right, y, &hints[from..]);
}

/// Row of key hints along the bottom: [(keys, label)].
pub fn hint_bar(g: &Gfx, x_right: f32, y: f32, hints: &[(&str, &str)]) {
    if crate::mobile::active() {
        return; // no keys on a phone
    }
    // With a controller in hand the keys become its buttons; hints it can't do are left out.
    let pad = crate::prompts::active();
    let mut x = x_right;
    for (keys, label) in hints.iter().rev() {
        if pad {
            let gs = crate::prompts::for_keys(keys);
            if gs.is_empty() {
                continue;
            }
            x -= crate::prompts::width_all(&gs, 14.0);
            crate::prompts::draw_all(g, &gs, x, y, 14.0, 0.9);
            x -= 6.0;
        } else {
            let mut parts: Vec<&str> = keys.split(' ').collect();
            parts.reverse();
            for k in parts {
                let w = draw::keycap_width(g, k, 14.0);
                x -= w;
                draw::keycap(g, x, y, k, 14.0, alpha(TEXT, 0.8));
                x -= 6.0;
            }
        }
        let lw = draw::measure(g, F::UiSemi, label, 17.0, 0.04);
        x -= lw + 6.0;
        draw::text_t(g, F::UiSemi, label, x, y, 17.0, 0.04, TEXT_DIM, Align::Left);
        x -= 34.0;
    }
}
