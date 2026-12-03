//! The Studio's widget kit: compact pro-tool controls in Toki's neon-on-dark look.
//!
//! Immediate mode like the rest of the game's UI, plus an overlay layer: menus, popovers
//! (colour, ease), the modal dialog, tooltips and toasts are drawn last by `end` and take the
//! pointer first. While an overlay is open (or the pointer is over one), everything drawn
//! between `begin` and `end` sees no pointer and no clicks; `end` gives them back to the
//! overlays. Results of overlay choices arrive at the widget that opened them on the next frame
//! (`menu_pick`, the colour / ease / dropdown widgets do this themselves).

use std::collections::HashMap;

use macroquad::prelude::*;

use super::icons::{self, Icon};
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::input::is_key_pressed;
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{id as uid, Ui};
use crate::util::*;
use toki_level::doc::Ease;

// ---------------------------------------------------------------- palette

/// The editor's background: matte black (Studio and Song Builder).
pub const BG: Color = hex(0x212529);
pub const PANEL: Color = hex(0x1b1e21);
pub const PANEL_HI: Color = hex(0x2b3035);
pub const PANEL_HEAD: Color = hex(0x25292d);
pub const FIELD: Color = hex(0x16181b);
pub const FIELD_HI: Color = hex(0x1f2225);
pub const HAIR: Color = hex(0x343a40);
pub const HAIR_HI: Color = hex(0x495057);
pub const SHADOW: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 };

/// Standard row height for controls.
pub const ROW: f32 = 28.0;
/// Text sizes.
pub const T_SMALL: f32 = 12.0;
pub const T_HEAD: f32 = 12.0;

pub fn hair(r: Rect, c: Color) {
    draw_rectangle_lines(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 1.0, c);
}

/// A panel's body: flat fill, hairline border.
pub fn panel(r: Rect) {
    draw_rectangle(r.x, r.y, r.w, r.h, PANEL);
    hair(r, HAIR);
}

/// A shortcut as small keycaps ("Ctrl+Shift+D").
pub fn keys_text(g: &Gfx, keys: &str, right: f32, cy: f32, col: Color) -> f32 {
    let w = draw::measure(g, F::Mono, keys, T_SMALL, 0.0);
    draw::text_t(g, F::Mono, keys, right, cy, T_SMALL, 0.0, col, Align::Right);
    w
}

// ---------------------------------------------------------------- state

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Ok,
    Warn,
    Error,
}

struct Toast {
    text: String,
    level: Level,
    t: f32,
}

#[derive(Clone, Debug)]
pub struct MenuItem {
    pub id: u32,
    pub label: String,
    pub icon: Option<Icon>,
    pub keys: String,
    pub enabled: bool,
    pub checked: bool,
    /// A separator line above this item.
    pub sep: bool,
}

impl MenuItem {
    pub fn new(id: u32, label: impl Into<String>) -> MenuItem {
        MenuItem { id, label: label.into(), icon: None, keys: String::new(), enabled: true, checked: false, sep: false }
    }
    pub fn icon(mut self, i: Icon) -> MenuItem {
        self.icon = Some(i);
        self
    }
    pub fn keys(mut self, k: &str) -> MenuItem {
        self.keys = k.to_string();
        self
    }
    pub fn enabled(mut self, on: bool) -> MenuItem {
        self.enabled = on;
        self
    }
    pub fn checked(mut self, on: bool) -> MenuItem {
        self.checked = on;
        self
    }
    pub fn sep(mut self) -> MenuItem {
        self.sep = true;
        self
    }
}

struct Menu {
    id: u64,
    at: Vec2,
    items: Vec<MenuItem>,
    hi: Option<usize>,
    /// Width it wants (measured on the first draw).
    min_w: f32,
    /// Opened this frame (the opening click must not close it).
    fresh: bool,
}

enum Pop {
    Color { id: u64, anchor: Rect, hsv: [f32; 3], a: f32, drag: u8, fresh: bool },
    Ease { id: u64, anchor: Rect, ease: Ease, drag: u8, fresh: bool },
}

struct Modal {
    id: u64,
    title: String,
    body: String,
    ok: String,
    cancel: String,
    danger: bool,
}

/// Number field options.
#[derive(Clone, Copy)]
pub struct Num {
    pub min: f32,
    pub max: f32,
    /// Change per virtual unit dragged.
    pub per_px: f32,
    /// Right-click resets to this.
    pub def: f32,
    pub decimals: usize,
    pub unit: &'static str,
}

impl Num {
    pub fn new(min: f32, max: f32, def: f32) -> Num {
        let range = (max - min).abs().max(1e-6);
        let decimals = if range >= 200.0 {
            0
        } else if range >= 20.0 {
            1
        } else if range >= 2.0 {
            2
        } else {
            3
        };
        Num { min, max, per_px: range / 600.0, def, decimals, unit: "" }
    }
    pub fn per_px(mut self, v: f32) -> Num {
        self.per_px = v;
        self
    }
    pub fn decimals(mut self, d: usize) -> Num {
        self.decimals = d;
        self
    }
    pub fn unit(mut self, u: &'static str) -> Num {
        self.unit = u;
        self
    }
}

pub struct Kit {
    pub accent: Color,
    /// Overlay rects of the last frame (they take the pointer).
    over_prev: Vec<Rect>,
    over_now: Vec<Rect>,
    /// Input withheld from the panels while an overlay owns the pointer.
    held: Option<((bool, bool, bool, f32, Vec<char>), Vec2)>,
    anim: HashMap<u64, f32>,
    dt: f32,
    time: f32,
    tip_req: Option<(u64, Rect, String, String)>,
    tip_id: u64,
    tip_t: f32,
    menu: Option<Menu>,
    picked: Option<(u64, u32)>,
    pop: Option<Pop>,
    /// A popover's edited value waiting for its widget (next frame).
    pop_color: Option<(u64, [f32; 4])>,
    pop_ease: Option<(u64, Ease)>,
    modal: Option<Modal>,
    modal_res: Option<(u64, bool)>,
    toasts: Vec<Toast>,
    /// Number field being typed into.
    edit: Option<(u64, String)>,
    /// Text field with focus.
    text_focus: u64,
    grab: f32,
    last_click: (u64, f32),
    /// Splitter being dragged.
    split_grab: f32,
    /// Number field / splitter being dragged (own state: scripted input can't keep `ui.active`).
    drag_id: u64,
    /// Where widgets were last frame, by key (the demo director aims at these).
    pub anchors: HashMap<String, Rect>,
    /// The focused text field / the number being typed into was drawn this frame.
    text_seen: bool,
    edit_seen: bool,
}

impl Kit {
    pub fn new() -> Kit {
        Kit {
            accent: IRIS,
            over_prev: Vec::new(),
            over_now: Vec::new(),
            held: None,
            anim: HashMap::new(),
            dt: 0.016,
            time: 0.0,
            tip_req: None,
            tip_id: 0,
            tip_t: 0.0,
            menu: None,
            picked: None,
            pop: None,
            pop_color: None,
            pop_ease: None,
            modal: None,
            modal_res: None,
            toasts: Vec::new(),
            edit: None,
            text_focus: 0,
            grab: 0.0,
            last_click: (0, -10.0),
            split_grab: 0.0,
            drag_id: 0,
            anchors: HashMap::new(),
            text_seen: false,
            edit_seen: false,
        }
    }

    /// Records where a widget is (for the demo director).
    pub fn anchor(&mut self, key: &str, r: Rect) {
        if let Some(a) = self.anchors.get_mut(key) {
            *a = r;
        } else {
            self.anchors.insert(key.to_string(), r);
        }
    }

    /// Whether a menu, popover or dialog is open.
    pub fn overlay_open(&self) -> bool {
        self.menu.is_some() || self.pop.is_some() || self.modal.is_some()
    }

    /// The id of the open menu, if any (the menu bar switches menus on hover).
    pub fn open_menu_id(&self) -> Option<u64> {
        self.menu.as_ref().map(|m| m.id)
    }

    /// Start of a frame, before any panel draws.
    pub fn begin(&mut self, ui: &mut Ui, accent: Color) {
        // A field that wasn't drawn last frame (its panel changed) loses its focus.
        if self.text_focus != 0 && !self.text_seen || self.edit.is_some() && !self.edit_seen {
            self.cancel_edits(ui);
        }
        self.text_seen = false;
        self.edit_seen = false;
        self.accent = accent;
        self.dt = ui.dt;
        self.time = ui.time;
        self.over_prev = std::mem::take(&mut self.over_now);
        self.tip_req = None;
        let blocked = self.overlay_open() || self.over_prev.iter().any(|r| r.contains(ui.mouse));
        if blocked {
            let m = ui.mouse;
            let input = ui.take_input();
            ui.mouse = vec2(-1.0e5, -1.0e5);
            self.held = Some((input, m));
        }
    }

    /// End of a frame: overlays draw and handle input.
    pub fn end(&mut self, ui: &mut Ui, g: &Gfx) {
        if let Some((input, m)) = self.held.take() {
            ui.put_input(input);
            ui.mouse = m;
        }
        self.draw_toasts(g);
        self.draw_menu(ui, g);
        self.draw_pop(ui, g);
        self.draw_modal(ui, g);
        self.draw_tip(ui, g);
    }

    fn ease_anim(&mut self, id: u64, on: bool, rate: f32) -> f32 {
        let dt = self.dt;
        let v = self.anim.entry(id).or_insert(0.0);
        *v = damp(*v, if on { 1.0 } else { 0.0 }, rate, dt);
        *v
    }

    fn double(&mut self, id: u64) -> bool {
        let d = self.last_click.0 == id && self.time - self.last_click.1 < 0.35;
        self.last_click = (id, self.time);
        d
    }

    /// Ask for a tooltip on `r` (shown after a short hover).
    pub fn tip(&mut self, id: u64, r: Rect, text: &str, keys: &str) {
        self.tip_req = Some((id, r, text.to_string(), keys.to_string()));
    }

    // ------------------------------------------------------------ buttons

    /// Square icon button (toolbars). `on` = active / toggled.
    #[allow(clippy::too_many_arguments)]
    pub fn icon_button(&mut self, ui: &mut Ui, _g: &Gfx, key: &str, r: Rect, icon: Icon, tip: &str, keys: &str, on: bool, enabled: bool) -> bool {
        self.anchor(key, r);
        let id = uid(key);
        let over = enabled && ui.hover(r);
        let clicked = over && ui.pressed && !ui.consumed;
        if clicked {
            ui.consumed = true;
            ui.active = id;
        }
        let h = self.ease_anim(id, over, 18.0);
        let down = ui.active == id && ui.down;
        let acc = self.accent;
        if on {
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(acc, 0.20 + 0.08 * h));
            hair(r, alpha(acc, 0.85));
        } else if h > 0.01 {
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(PANEL_HI, h));
            hair(r, alpha(HAIR_HI, h));
        }
        if down {
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(BLACK, 0.25));
        }
        let col = if !enabled {
            TEXT_FAINT
        } else if on {
            brighten(acc, 0.35)
        } else {
            mix(TEXT_DIM, TEXT, h)
        };
        icons::draw(icon, vec2(r.x + r.w / 2.0, r.y + r.h / 2.0 + if down { 1.0 } else { 0.0 }), (r.h * 0.6).min(22.0), col);
        if over && !tip.is_empty() {
            self.tip(id, r, tip, keys);
        }
        if clicked {
            ui.sounds.push(Sfx::UiToggle);
        }
        clicked
    }

    /// Text button with an optional icon. `primary` fills with the accent.
    #[allow(clippy::too_many_arguments)]
    pub fn button(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, label: &str, icon: Option<Icon>, primary: bool, enabled: bool) -> bool {
        self.anchor(key, r);
        let id = uid(key);
        let over = enabled && ui.hover(r);
        let clicked = over && ui.pressed && !ui.consumed;
        if clicked {
            ui.consumed = true;
            ui.active = id;
            ui.sounds.push(Sfx::UiSelect);
        }
        let h = self.ease_anim(id, over, 18.0);
        let acc = self.accent;
        let down = ui.active == id && ui.down;
        let cut = 6.0;
        if primary && enabled {
            draw::chamfer(r, cut, mix(darken(acc, 0.25), acc, 0.75 + 0.25 * h));
            draw::chamfer_line(r, cut, 1.0, alpha(brighten(acc, 0.4), 0.6 + 0.4 * h));
        } else {
            draw::chamfer(r, cut, mix(FIELD_HI, PANEL_HI, h));
            draw::chamfer_line(r, cut, 1.0, if enabled { mix(HAIR_HI, acc, h * 0.8) } else { HAIR });
        }
        if down {
            draw::chamfer(r, cut, alpha(BLACK, 0.25));
        }
        // Light accents (yellow, mint) take dark text.
        let luma = 0.2126 * acc.r + 0.7152 * acc.g + 0.0722 * acc.b;
        let tc = if !enabled {
            TEXT_FAINT
        } else if primary {
            if luma > 0.62 {
                FIELD
            } else {
                WHITE
            }
        } else {
            mix(TEXT_DIM, TEXT, 0.6 + 0.4 * h)
        };
        let iw = if icon.is_some() { 22.0 } else { 0.0 };
        // A label too long for the button (other languages run longer) gets tighter tracking and
        // smaller type first; only then is it cut.
        let room = r.w - iw - 12.0;
        let (mut size, mut track) = (13.0, 0.14);
        if draw::measure(g, F::UiBold, label, size, track) > room {
            track = 0.04;
            while size > 10.5 && draw::measure(g, F::UiBold, label, size, track) > room {
                size -= 0.5;
            }
        }
        let txt = draw::fit(g, F::UiBold, label, size, track, room);
        let tw = draw::measure(g, F::UiBold, &txt, size, track);
        let x0 = r.x + (r.w - tw - iw) / 2.0;
        let cy = r.y + r.h / 2.0;
        if let Some(i) = icon {
            icons::draw(i, vec2(x0 + 8.0, cy), 15.0, tc);
        }
        draw::text_t(g, F::UiBold, &txt, x0 + iw, cy + 1.0, size, track, tc, Align::Left);
        clicked
    }

    /// A small toggle pill (AUTO, 1X…): outlined in the accent while on.
    pub fn pill(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, label: &str, on: bool) -> bool {
        let id = uid(key);
        let over = ui.hover(r);
        let clicked = over && ui.pressed && !ui.consumed;
        if clicked {
            ui.consumed = true;
            ui.sounds.push(Sfx::UiToggle);
        }
        let h = self.ease_anim(id, over, 18.0);
        draw_rectangle(r.x, r.y, r.w, r.h, if on { alpha(self.accent, 0.16) } else { mix(FIELD, PANEL_HI, h) });
        hair(r, if on { alpha(self.accent, 0.9) } else { mix(HAIR, HAIR_HI, h) });
        draw::text_t(g, F::UiBold, label, r.x + r.w / 2.0, r.y + r.h / 2.0 + 1.0, 11.0, 0.14, if on { brighten(self.accent, 0.3) } else { mix(TEXT_FAINT, TEXT_DIM, h) }, Align::Center);
        clicked
    }

    /// Tabs along `r` (underline style). Returns true when the tab changed.
    pub fn tabs(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, items: &[(Icon, &str)], sel: &mut usize) -> bool {
        let n = items.len().max(1);
        let w = r.w / n as f32;
        let mut changed = false;
        draw_rectangle(r.x, r.y + r.h - 1.0, r.w, 1.0, HAIR);
        for (i, (icon, text)) in items.iter().enumerate() {
            let tr = Rect::new(r.x + i as f32 * w, r.y, w, r.h);
            self.anchor(&format!("{key}#{i}"), tr);
            let id = uid(&format!("{key}#{i}"));
            let over = ui.hover(tr);
            let h = self.ease_anim(id, over, 18.0);
            let on = *sel == i;
            if over && ui.pressed && !ui.consumed && !on {
                ui.consumed = true;
                *sel = i;
                changed = true;
                ui.sounds.push(Sfx::UiToggle);
            }
            let col = if on { TEXT } else { mix(TEXT_FAINT, TEXT_DIM, 0.5 + 0.5 * h) };
            // A long label (other languages) gets smaller type, then tighter tracking, to fit.
            let (mut size, mut track) = (T_HEAD, 0.18);
            let room = tr.w - 34.0;
            let fit = |s: f32, k: f32| draw::measure(g, F::UiBold, text, s, k);
            if fit(size, track) > room {
                track = 0.06;
                while size > 9.0 && fit(size, track) > room {
                    size -= 0.5;
                }
            }
            let tw = fit(size, track) + 22.0;
            let x0 = tr.x + (tr.w - tw) / 2.0;
            icons::draw(*icon, vec2(x0 + 7.0, tr.y + tr.h / 2.0), 14.0, if on { self.accent } else { col });
            draw::text_t(g, F::UiBold, text, x0 + 22.0, tr.y + tr.h / 2.0 + 1.0, size, track, col, Align::Left);
            if on {
                draw_rectangle(tr.x + 6.0, tr.y + tr.h - 2.0, tr.w - 12.0, 2.0, self.accent);
            }
        }
        changed
    }

    /// Collapsible section header. Returns the (possibly toggled) open state's change.
    pub fn section(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, title: &str, open: &mut bool) -> bool {
        let id = uid(key);
        let over = ui.hover(r);
        let h = self.ease_anim(id, over, 18.0);
        draw_rectangle(r.x, r.y, r.w, r.h, alpha(PANEL_HI, 0.55 + 0.45 * h));
        draw_rectangle(r.x, r.y + r.h - 1.0, r.w, 1.0, HAIR);
        icons::draw(if *open { Icon::Down } else { Icon::Right }, vec2(r.x + 12.0, r.y + r.h / 2.0), 13.0, TEXT_DIM);
        draw::text_t(g, F::UiBold, title, r.x + 24.0, r.y + r.h / 2.0 + 1.0, T_HEAD, 0.2, mix(TEXT_DIM, TEXT, 0.4 + 0.6 * h), Align::Left);
        if over && ui.pressed && !ui.consumed {
            ui.consumed = true;
            *open = !*open;
            return true;
        }
        false
    }

    // ------------------------------------------------------------ fields

    fn field_bg(&mut self, r: Rect, id: u64, over: bool, active: bool) {
        let h = self.ease_anim(id, over || active, 18.0);
        draw_rectangle(r.x, r.y, r.w, r.h, mix(FIELD, FIELD_HI, h));
        hair(r, if active { alpha(self.accent, 0.9) } else { mix(HAIR, HAIR_HI, h) });
    }

    /// Splits a row into (label, field) parts.
    fn split_row(g: &Gfx, r: Rect, label: &str) -> Rect {
        if label.is_empty() {
            return r;
        }
        let lw = (r.w * 0.42).floor();
        let txt = draw::fit(g, F::UiSemi, label, 13.0, 0.04, lw - 10.0);
        draw::text_t(g, F::UiSemi, &txt, r.x + 2.0, r.y + r.h / 2.0 + 1.0, 13.0, 0.04, TEXT_DIM, Align::Left);
        Rect::new(r.x + lw, r.y, r.w - lw, r.h)
    }

    /// A number: drag sideways to scrub (Shift fine, Ctrl coarse), double-click to type,
    /// right-click resets. Returns true when the value changed.
    #[allow(clippy::too_many_arguments)]
    pub fn number(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, label: &str, v: &mut f32, n: Num) -> bool {
        let id = uid(key);
        let f = Self::split_row(g, r, label);
        self.anchor(key, f);
        let over = ui.hover(f);
        let old = *v;
        let (lo, hi) = (n.min.min(n.max), n.max.max(n.min));
        let n = Num { min: lo, max: hi, ..n };
        let typing = self.edit.as_ref().is_some_and(|(e, _)| *e == id);
        // Values are only clamped when the user changes them (a value outside the range shows
        // as it is: no silent rewrites).
        let mut user = false;
        if typing {
            self.edit_seen = true;
            user = self.type_number(ui, id, v, n);
        } else {
            if over && ui.pressed && !ui.consumed {
                ui.consumed = true;
                ui.active = id;
                self.drag_id = id;
                self.grab = ui.mouse.x;
                if self.double(id) {
                    self.edit = Some((id, trim_num(*v, n.decimals)));
                    self.edit_seen = true;
                    ui.focus = id;
                }
            }
            if !ui.down && self.drag_id == id {
                self.drag_id = 0;
            }
            if self.drag_id == id && ui.down && self.edit.is_none() {
                let dx = ui.mouse.x - self.grab;
                self.grab = ui.mouse.x;
                let k = if shift() { 0.1 } else if ctrl() { 10.0 } else { 1.0 };
                if dx != 0.0 {
                    *v += dx * n.per_px * k;
                    user = true;
                }
            }
            if over && ui.rpressed {
                *v = n.def;
                user = true;
            }
        }
        if user {
            *v = v.clamp(n.min, n.max);
            if !v.is_finite() {
                *v = n.def;
            }
        }
        let active = typing || (self.drag_id == id && ui.down);
        self.field_bg(f, id, over, active);
        // Range fill along the bottom.
        let span = (n.max - n.min).max(1e-6);
        let k = clamp01((*v - n.min) / span);
        let (a, b) = if n.min < 0.0 && n.max > 0.0 {
            let z = clamp01(-n.min / span);
            (z.min(k), z.max(k))
        } else {
            (0.0, k)
        };
        if span.is_finite() && span < 1e6 {
            draw_rectangle(f.x + 1.0 + (f.w - 2.0) * a, f.y + f.h - 3.0, ((f.w - 2.0) * (b - a)).max(1.0), 2.0, alpha(self.accent, if active { 1.0 } else { 0.55 }));
        }
        let cy = f.y + f.h / 2.0 + 1.0;
        if let Some((_, buf)) = self.edit.as_ref().filter(|(e, _)| *e == id) {
            draw::text_t(g, F::Mono, buf, f.x + 8.0, cy, 14.0, 0.0, WHITE, Align::Left);
            let cw = draw::measure(g, F::Mono, buf, 14.0, 0.0);
            if (self.time * 2.0).fract() < 0.6 {
                draw_rectangle(f.x + 9.0 + cw, f.y + 6.0, 1.5, f.h - 12.0, self.accent);
            }
        } else {
            let s = format!("{}{}", trim_num(*v, n.decimals), n.unit);
            draw::text_t(g, F::Mono, &s, f.x + f.w - 8.0, cy, 14.0, 0.0, if active { WHITE } else { TEXT }, Align::Right);
            if over {
                // Scrub arrows hint.
                icons::draw(Icon::Left, vec2(f.x + 9.0, f.y + f.h / 2.0), 10.0, TEXT_FAINT);
                icons::draw(Icon::Right, vec2(f.x + 19.0, f.y + f.h / 2.0), 10.0, TEXT_FAINT);
            }
        }
        if over && !typing {
            self.tip(id, f, t!("editor.kit.number_tip"), "");
        }
        user && (*v - old).abs() > 1e-9
    }

    /// Typing into a number field; true when a typed value was committed.
    fn type_number(&mut self, ui: &mut Ui, id: u64, v: &mut f32, n: Num) -> bool {
        let Some((_, buf)) = self.edit.as_mut() else { return false };
        for c in ui.chars.drain(..) {
            if c.is_ascii_digit() || c == '.' || c == '-' {
                buf.push(c);
            }
        }
        if is_key_pressed(KeyCode::Backspace) {
            buf.pop();
        }
        // A click anywhere (even one a panel took) ends the typing.
        let commit = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Tab) || ui.pressed || ui.rpressed;
        let cancel = is_key_pressed(KeyCode::Escape);
        let mut done = false;
        if commit || cancel {
            if commit {
                if let Ok(x) = buf.trim().parse::<f32>() {
                    if x.is_finite() {
                        *v = x.clamp(n.min, n.max);
                        done = true;
                    }
                }
            }
            self.edit = None;
            if ui.focus == id {
                ui.focus = 0;
            }
        }
        done
    }

    /// Drops any text / number typing (the selection changed under it).
    pub fn cancel_edits(&mut self, ui: &mut Ui) {
        for id in [self.text_focus, self.edit.as_ref().map(|e| e.0).unwrap_or(0)] {
            if id != 0 && ui.focus == id {
                ui.focus = 0;
            }
        }
        self.text_focus = 0;
        self.edit = None;
    }

    /// A colour swatch; click opens the HSV picker.
    pub fn color(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, label: &str, v: &mut [f32; 4]) -> bool {
        let id = uid(key);
        let mut changed = false;
        if let Some((pid, c)) = self.pop_color {
            if pid == id {
                if *v != c {
                    *v = c;
                    changed = true;
                }
                self.pop_color = None;
            }
        }
        let f = Self::split_row(g, r, label);
        let over = ui.hover(f);
        let open = matches!(&self.pop, Some(Pop::Color { id: p, .. }) if *p == id);
        self.field_bg(f, id, over, open);
        let sw = Rect::new(f.x + 4.0, f.y + 4.0, 34.0, f.h - 8.0);
        checker(sw);
        draw_rectangle(sw.x, sw.y, sw.w, sw.h, Color::new(v[0], v[1], v[2], v[3]));
        hair(sw, alpha(WHITE, 0.25));
        let hexs = format!("#{:02X}{:02X}{:02X}", (v[0] * 255.0) as u8, (v[1] * 255.0) as u8, (v[2] * 255.0) as u8);
        draw::text_t(g, F::Mono, &hexs, sw.x + sw.w + 8.0, f.y + f.h / 2.0 + 1.0, 13.0, 0.0, TEXT, Align::Left);
        draw::text_t(g, F::Mono, &format!("{:.0}%", v[3] * 100.0), f.x + f.w - 8.0, f.y + f.h / 2.0 + 1.0, 13.0, 0.0, TEXT_DIM, Align::Right);
        if over && ui.pressed && !ui.consumed {
            ui.consumed = true;
            let (h, s, val) = rgb_to_hsv(v[0], v[1], v[2]);
            self.pop = Some(Pop::Color { id, anchor: f, hsv: [h, s, val], a: v[3], drag: 0, fresh: true });
        }
        if over && ui.rpressed {
            // Right-click copies nothing yet; keep consistent: no-op.
        }
        changed
    }

    /// An easing picker: shows the curve; click opens presets + a bezier editor.
    pub fn ease(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, label: &str, e: &mut Ease) -> bool {
        let id = uid(key);
        let mut changed = false;
        if let Some((pid, x)) = self.pop_ease {
            if pid == id {
                if *e != x {
                    *e = x;
                    changed = true;
                }
                self.pop_ease = None;
            }
        }
        let f = Self::split_row(g, r, label);
        let over = ui.hover(f);
        let open = matches!(&self.pop, Some(Pop::Ease { id: p, .. }) if *p == id);
        self.field_bg(f, id, over, open);
        let cr = Rect::new(f.x + 6.0, f.y + 5.0, 30.0, f.h - 10.0);
        curve(cr, *e, self.accent, 1.5);
        draw::text_t(g, F::UiSemi, &ease_label(*e), cr.x + cr.w + 10.0, f.y + f.h / 2.0 + 1.0, 13.0, 0.04, TEXT, Align::Left);
        icons::draw(Icon::Down, vec2(f.x + f.w - 12.0, f.y + f.h / 2.0), 12.0, TEXT_DIM);
        if over && ui.pressed && !ui.consumed {
            ui.consumed = true;
            self.pop = Some(Pop::Ease { id, anchor: f, ease: *e, drag: 0, fresh: true });
        }
        changed
    }

    /// A dropdown of options. Returns true when the choice changed.
    #[allow(clippy::too_many_arguments)]
    pub fn dropdown(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, label: &str, opts: &[&str], idx: &mut usize) -> bool {
        let id = uid(key);
        let mut changed = false;
        if let Some(i) = self.menu_pick(id) {
            if (i as usize) < opts.len() && i as usize != *idx {
                *idx = i as usize;
                changed = true;
            }
        }
        let f = Self::split_row(g, r, label);
        self.anchor(key, f);
        let over = ui.hover(f);
        let open = self.open_menu_id() == Some(id);
        self.field_bg(f, id, over, open);
        let cur = opts.get(*idx).copied().unwrap_or("");
        let txt = draw::fit(g, F::UiSemi, cur, 13.0, 0.04, f.w - 34.0);
        draw::text_t(g, F::UiSemi, &txt, f.x + 9.0, f.y + f.h / 2.0 + 1.0, 13.0, 0.04, TEXT, Align::Left);
        icons::draw(Icon::Down, vec2(f.x + f.w - 12.0, f.y + f.h / 2.0), 12.0, if open { self.accent } else { TEXT_DIM });
        if over && ui.pressed && !ui.consumed {
            ui.consumed = true;
            let items = opts.iter().enumerate().map(|(i, o)| MenuItem::new(i as u32, *o).checked(i == *idx)).collect();
            self.open_menu_w(id, vec2(f.x, f.y + f.h + 2.0), items, f.w);
        }
        changed
    }

    /// Checkbox with a label to its right.
    pub fn checkbox(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, label: &str, v: &mut bool) -> bool {
        let id = uid(key);
        let over = ui.hover(r);
        let clicked = over && ui.pressed && !ui.consumed;
        if clicked {
            ui.consumed = true;
            *v = !*v;
            ui.sounds.push(Sfx::UiToggle);
        }
        let h = self.ease_anim(id, over, 18.0);
        let b = Rect::new(r.x + 2.0, r.y + r.h / 2.0 - 8.0, 16.0, 16.0);
        draw_rectangle(b.x, b.y, b.w, b.h, if *v { alpha(self.accent, 0.85) } else { FIELD });
        hair(b, if *v { self.accent } else { mix(HAIR_HI, TEXT_DIM, h) });
        if *v {
            icons::draw(Icon::Check, vec2(b.x + 8.0, b.y + 8.0), 14.0, WHITE);
        }
        draw::text_t(g, F::UiSemi, label, b.x + 26.0, r.y + r.h / 2.0 + 1.0, 13.0, 0.04, mix(TEXT_DIM, TEXT, h), Align::Left);
        clicked
    }

    /// One-line text field. Returns true when the text changed.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, label: &str, v: &mut String, placeholder: &str) -> bool {
        let f = Self::split_row(g, r, label);
        self.text_in(ui, g, uid(key), f, v, placeholder, 0.0)
    }

    /// A search box: magnifier on the left, and a clear button while there is text. Returns
    /// true when the text changed.
    #[allow(clippy::too_many_arguments)]
    pub fn search(&mut self, ui: &mut Ui, g: &Gfx, key: &str, r: Rect, v: &mut String, placeholder: &str) -> bool {
        let id = uid(key);
        // The clear button takes its click before the field sees it.
        let clear = Rect::new(r.x + r.w - r.h, r.y, r.h, r.h);
        let mut cleared = false;
        if !v.is_empty() && ui.hover(clear) && ui.pressed && !ui.consumed {
            ui.consumed = true;
            v.clear();
            cleared = true;
            ui.sounds.push(Sfx::UiBack);
        }
        let changed = self.text_in(ui, g, id, r, v, placeholder, 22.0);
        let cy = r.y + r.h / 2.0;
        let focused = self.text_focus == id;
        icons::draw(Icon::Search, vec2(r.x + 15.0, cy), 15.0, if focused { self.accent } else { TEXT_DIM });
        if !v.is_empty() {
            let h = self.ease_anim(uid(&format!("{key}#clear")), ui.hover(clear), 18.0);
            icons::draw(Icon::Close, vec2(clear.x + clear.w / 2.0, cy), 13.0, mix(TEXT_DIM, TEXT, h));
        }
        changed || cleared
    }

    /// The text editing behind `text` and `search`, in the field `f`; the text starts `inset`
    /// further in (room for an icon).
    #[allow(clippy::too_many_arguments)]
    fn text_in(&mut self, ui: &mut Ui, g: &Gfx, id: u64, f: Rect, v: &mut String, placeholder: &str, inset: f32) -> bool {
        let over = ui.hover(f);
        let focused = self.text_focus == id;
        let old = v.clone();
        if over && ui.pressed && !ui.consumed {
            ui.consumed = true;
            self.text_focus = id;
            self.text_seen = true;
            ui.focus = id;
        } else if focused {
            self.text_seen = true;
            if (ui.pressed || ui.rpressed) && !over || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Tab) {
                self.text_focus = 0;
                if ui.focus == id {
                    ui.focus = 0;
                }
            } else {
                for c in ui.chars.drain(..) {
                    if !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c) && v.chars().count() < 400 {
                        v.push(c);
                    }
                }
                if is_key_pressed(KeyCode::Backspace) {
                    v.pop();
                }
                let cmd = ctrl();
                if cmd && is_key_pressed(KeyCode::V) {
                    if let Some(s) = macroquad::miniquad::window::clipboard_get() {
                        v.push_str(&s.replace(['\n', '\r'], " "));
                    }
                }
            }
        }
        let focused = self.text_focus == id;
        self.field_bg(f, id, over, focused);
        let cy = f.y + f.h / 2.0 + 1.0;
        let x = f.x + 8.0 + inset;
        if v.is_empty() && !focused {
            let ph = draw::fit(g, F::Ui, placeholder, 13.0, 0.0, f.w - 18.0 - inset * 2.0);
            draw::text_t(g, F::Ui, &ph, x, cy, 13.0, 0.0, TEXT_FAINT, Align::Left);
        } else {
            // Show the end of long text while typing.
            let mut shown = v.clone();
            while draw::measure(g, F::UiSemi, &shown, 13.0, 0.02) > f.w - 18.0 - inset * 2.0 && !shown.is_empty() {
                shown.remove(0);
            }
            draw::text_t(g, F::UiSemi, &shown, x, cy, 13.0, 0.02, TEXT, Align::Left);
            if focused && (self.time * 2.0).fract() < 0.6 {
                let w = draw::measure(g, F::UiSemi, &shown, 13.0, 0.02);
                draw_rectangle(x + 1.0 + w, f.y + 6.0, 1.5, f.h - 12.0, self.accent);
            }
        }
        *v != old
    }

    /// Whether a kit text / number field is being typed into.
    pub fn typing(&self) -> bool {
        self.text_focus != 0 || self.edit.is_some()
    }

    /// Whether the text field `key` has the keyboard focus.
    pub fn focused(&self, key: &str) -> bool {
        self.text_focus != 0 && self.text_focus == uid(key)
    }

    /// Gives the text field `key` the keyboard focus (it must be drawn this frame).
    pub fn focus_text(&mut self, ui: &mut Ui, key: &str) {
        let id = uid(key);
        self.text_focus = id;
        self.text_seen = true;
        ui.focus = id;
    }

    /// A draggable splitter; `v` changes by the drag distance (along x when `vertical`).
    pub fn splitter(&mut self, ui: &mut Ui, key: &str, r: Rect, vertical: bool, v: &mut f32, min: f32, max: f32) -> bool {
        let id = uid(key);
        let over = ui.hover(r);
        if over && ui.pressed && !ui.consumed {
            ui.consumed = true;
            ui.active = id;
            self.split_grab = if vertical { ui.mouse.x } else { ui.mouse.y };
        }
        let on = ui.active == id && ui.down;
        let old = *v;
        if on {
            let m = if vertical { ui.mouse.x } else { ui.mouse.y };
            *v = (*v + m - self.split_grab).clamp(min, max);
            self.split_grab = m;
        }
        let h = self.ease_anim(id, over || on, 16.0);
        if h > 0.01 {
            let c = alpha(self.accent, 0.7 * h);
            if vertical {
                draw_rectangle(r.x + r.w / 2.0 - 1.0, r.y, 2.0, r.h, c);
            } else {
                draw_rectangle(r.x, r.y + r.h / 2.0 - 1.0, r.w, 2.0, c);
            }
        }
        *v != old
    }

    /// Vertical scrollbar + wheel for a scrolling area. Returns the clamped scroll.
    pub fn scroll(&mut self, ui: &mut Ui, r: Rect, scroll: &mut f32, content: f32) {
        let max = (content - r.h).max(0.0);
        if ui.hover(r) && ui.wheel != 0.0 {
            *scroll -= ui.wheel * 48.0;
        }
        *scroll = scroll.clamp(0.0, max);
        if max > 0.0 {
            let k = r.h / content;
            let bh = (r.h * k).max(24.0);
            let by = r.y + (r.h - bh) * (*scroll / max);
            draw_rectangle(r.x + r.w - 5.0, by, 3.0, bh, alpha(TEXT_DIM, 0.45));
        }
    }

    // ------------------------------------------------------------ menus

    /// Opens a menu at `at` (the result arrives through `menu_pick(id)`).
    pub fn open_menu(&mut self, id: u64, at: Vec2, items: Vec<MenuItem>) {
        self.open_menu_w(id, at, items, 0.0);
    }

    pub fn open_menu_w(&mut self, id: u64, at: Vec2, items: Vec<MenuItem>, min_w: f32) {
        self.menu = Some(Menu { id, at, items, hi: None, min_w, fresh: true });
        self.pop = None;
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    /// The item picked from menu `id` (once).
    pub fn menu_pick(&mut self, id: u64) -> Option<u32> {
        match self.picked {
            Some((m, i)) if m == id => {
                self.picked = None;
                Some(i)
            }
            _ => None,
        }
    }

    fn draw_menu(&mut self, ui: &mut Ui, g: &Gfx) {
        let Some(m) = self.menu.as_mut() else { return };
        let acc = self.accent;
        let row = 30.0;
        let mut w = m.min_w.max(180.0);
        for it in &m.items {
            let lw = draw::measure(g, F::UiSemi, &it.label, 14.0, 0.02) + 44.0 + if it.keys.is_empty() { 0.0 } else { draw::measure(g, F::Mono, &it.keys, T_SMALL, 0.0) + 30.0 };
            w = w.max(lw + 16.0);
        }
        let seps = m.items.iter().filter(|i| i.sep).count() as f32;
        let h = m.items.len() as f32 * row + seps * 9.0 + 10.0;
        let mut at = m.at;
        at.x = at.x.min(g.vw - w - 6.0).max(4.0);
        if at.y + h > g.vh - 6.0 {
            at.y = (at.y - h - 34.0).max(4.0);
        }
        let r = Rect::new(at.x, at.y, w, h);
        self.over_now.push(r);
        draw_rectangle(r.x + 4.0, r.y + 6.0, r.w, r.h, SHADOW);
        draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HEAD);
        hair(r, HAIR_HI);
        // Keyboard navigation.
        let enabled: Vec<usize> = m.items.iter().enumerate().filter(|(_, i)| i.enabled).map(|(k, _)| k).collect();
        if is_key_pressed(KeyCode::Down) && !enabled.is_empty() {
            let cur = m.hi.and_then(|h| enabled.iter().position(|&k| k == h));
            m.hi = Some(enabled[cur.map(|c| (c + 1) % enabled.len()).unwrap_or(0)]);
        }
        if is_key_pressed(KeyCode::Up) && !enabled.is_empty() {
            let cur = m.hi.and_then(|h| enabled.iter().position(|&k| k == h));
            m.hi = Some(enabled[cur.map(|c| (c + enabled.len() - 1) % enabled.len()).unwrap_or(enabled.len() - 1)]);
        }
        let mut y = r.y + 5.0;
        let mut pick: Option<u32> = None;
        for (k, it) in m.items.iter().enumerate() {
            if it.sep {
                draw_rectangle(r.x + 8.0, y + 4.0, r.w - 16.0, 1.0, HAIR);
                y += 9.0;
            }
            let ir = Rect::new(r.x + 4.0, y, r.w - 8.0, row);
            let key = format!("menu:{}", it.label);
            match self.anchors.get_mut(&key) {
                Some(a) => *a = ir,
                None => {
                    self.anchors.insert(key, ir);
                }
            }
            if ui.mouse_moved && ui.hover(ir) && it.enabled {
                m.hi = Some(k);
            }
            let hi = m.hi == Some(k);
            if hi {
                draw_rectangle(ir.x, ir.y, ir.w, ir.h, alpha(acc, 0.28));
                draw_rectangle(ir.x, ir.y, 2.0, ir.h, acc);
            }
            let col = if !it.enabled { TEXT_FAINT } else if hi { WHITE } else { TEXT };
            let cy = ir.y + row / 2.0;
            if it.checked {
                icons::draw(Icon::Check, vec2(ir.x + 14.0, cy), 14.0, acc);
            } else if let Some(i) = it.icon {
                icons::draw(i, vec2(ir.x + 14.0, cy), 15.0, if it.enabled { mix(TEXT_DIM, TEXT, if hi { 1.0 } else { 0.3 }) } else { TEXT_FAINT });
            }
            draw::text_t(g, F::UiSemi, &it.label, ir.x + 32.0, cy + 1.0, 14.0, 0.02, col, Align::Left);
            if !it.keys.is_empty() {
                keys_text(g, &it.keys, ir.x + ir.w - 10.0, cy + 1.0, if hi { TEXT } else { TEXT_FAINT });
            }
            if it.enabled && ui.hover(ir) && ui.pressed && !ui.consumed && !m.fresh {
                pick = Some(it.id);
            }
            y += row;
        }
        if is_key_pressed(KeyCode::Enter) {
            if let Some(h) = m.hi {
                pick = Some(m.items[h].id);
            }
        }
        let id = m.id;
        let fresh = std::mem::replace(&mut m.fresh, false);
        if let Some(p) = pick {
            ui.consumed = true;
            ui.sounds.push(Sfx::UiSelect);
            self.picked = Some((id, p));
            self.menu = None;
        } else if is_key_pressed(KeyCode::Escape) || (!fresh && (ui.pressed || ui.rpressed) && !r.contains(ui.mouse) && !ui.consumed) {
            ui.consumed = true;
            ui.pressed = false;
            self.menu = None;
        }
    }

    // ------------------------------------------------------------ popovers

    fn draw_pop(&mut self, ui: &mut Ui, g: &Gfx) {
        let acc = self.accent;
        let Some(pop) = self.pop.as_mut() else { return };
        let (anchor, fresh) = match pop {
            Pop::Color { anchor, fresh, .. } | Pop::Ease { anchor, fresh, .. } => (*anchor, fresh),
        };
        let was_fresh = std::mem::replace(fresh, false);
        let (w, h) = match pop {
            Pop::Color { .. } => (260.0, 270.0),
            Pop::Ease { .. } => (300.0, 330.0),
        };
        let mut r = Rect::new(anchor.x + anchor.w - w, anchor.y + anchor.h + 4.0, w, h);
        if r.y + r.h > g.vh - 8.0 {
            r.y = anchor.y - h - 4.0;
        }
        r.x = r.x.clamp(4.0, g.vw - w - 4.0);
        r.y = r.y.max(4.0);
        self.over_now.push(r);
        draw_rectangle(r.x + 4.0, r.y + 6.0, r.w, r.h, SHADOW);
        draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HEAD);
        hair(r, HAIR_HI);
        let m = ui.mouse;
        let down = ui.down;
        let pressed = ui.pressed && !ui.consumed;
        let mut close = !was_fresh && pressed && !r.contains(m);
        if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Enter) {
            close = true;
        }
        match pop {
            Pop::Color { id, hsv, a, drag, .. } => {
                let sq = Rect::new(r.x + 12.0, r.y + 12.0, 200.0, 200.0);
                let hue = Rect::new(sq.x + sq.w + 10.0, sq.y, 24.0, sq.h);
                let al = Rect::new(sq.x, sq.y + sq.h + 12.0, sq.w + 34.0, 18.0);
                if pressed {
                    *drag = if sq.contains(m) {
                        1
                    } else if hue.contains(m) {
                        2
                    } else if al.contains(m) {
                        3
                    } else {
                        0
                    };
                }
                if !down {
                    *drag = 0;
                }
                match *drag {
                    1 => {
                        hsv[1] = clamp01((m.x - sq.x) / sq.w);
                        hsv[2] = 1.0 - clamp01((m.y - sq.y) / sq.h);
                    }
                    2 => hsv[0] = clamp01((m.y - hue.y) / hue.h),
                    3 => *a = clamp01((m.x - al.x) / al.w),
                    _ => {}
                }
                // Saturation / value square: hue gradient then black.
                let (hr, hg, hb) = hsv_to_rgb(hsv[0], 1.0, 1.0);
                draw::grad_h(sq, WHITE, Color::new(hr, hg, hb, 1.0));
                draw::grad_v(sq, alpha(BLACK, 0.0), BLACK);
                hair(sq, HAIR_HI);
                let p = vec2(sq.x + hsv[1] * sq.w, sq.y + (1.0 - hsv[2]) * sq.h);
                draw::aa_ring(p, 6.0, 2.0, WHITE);
                draw::aa_ring(p, 7.5, 1.0, BLACK);
                for i in 0..24 {
                    let k0 = i as f32 / 24.0;
                    let (r0, g0, b0) = hsv_to_rgb(k0, 1.0, 1.0);
                    let (r1, g1, b1) = hsv_to_rgb(k0 + 1.0 / 24.0, 1.0, 1.0);
                    draw::grad_v(Rect::new(hue.x, hue.y + k0 * hue.h, hue.w, hue.h / 24.0 + 0.5), Color::new(r0, g0, b0, 1.0), Color::new(r1, g1, b1, 1.0));
                }
                hair(hue, HAIR_HI);
                let hy = hue.y + hsv[0] * hue.h;
                draw_rectangle_lines(hue.x - 2.0, hy - 3.0, hue.w + 4.0, 6.0, 2.0, WHITE);
                let (cr, cg, cb) = hsv_to_rgb(hsv[0], hsv[1], hsv[2]);
                checker(al);
                draw::grad_h(al, Color::new(cr, cg, cb, 0.0), Color::new(cr, cg, cb, 1.0));
                hair(al, HAIR_HI);
                draw_rectangle(al.x + *a * al.w - 2.0, al.y - 2.0, 4.0, al.h + 4.0, WHITE);
                let hexs = format!("#{:02X}{:02X}{:02X}  {:.0}%", (cr * 255.0) as u8, (cg * 255.0) as u8, (cb * 255.0) as u8, *a * 100.0);
                draw::text_t(g, F::Mono, &hexs, r.x + 12.0, r.y + r.h - 16.0, 13.0, 0.0, TEXT, Align::Left);
                self.pop_color = Some((*id, [cr, cg, cb, *a]));
            }
            Pop::Ease { id, ease, drag, .. } => {
                // Preset grid.
                let cols = 4;
                let tile = (r.w - 24.0 - 6.0 * (cols as f32 - 1.0)) / cols as f32;
                let mut picked: Option<Ease> = None;
                for (i, e) in Ease::NAMED.iter().enumerate() {
                    let tr = Rect::new(r.x + 12.0 + (i % cols) as f32 * (tile + 6.0), r.y + 12.0 + (i / cols) as f32 * 44.0, tile, 38.0);
                    let over = tr.contains(m);
                    let on = *ease == *e;
                    draw_rectangle(tr.x, tr.y, tr.w, tr.h, if on { alpha(acc, 0.25) } else if over { PANEL_HI } else { FIELD });
                    hair(tr, if on { acc } else { HAIR });
                    curve(Rect::new(tr.x + 6.0, tr.y + 5.0, tr.w - 12.0, tr.h - 16.0), *e, if on { WHITE } else { acc }, 1.4);
                    let name = draw::fit(g, F::Ui, e.name(), 9.0, 0.0, tr.w - 4.0);
                    draw::text_t(g, F::Ui, &name, tr.x + tr.w / 2.0, tr.y + tr.h - 5.0, 9.0, 0.0, TEXT_DIM, Align::Center);
                    if over && pressed {
                        picked = Some(*e);
                    }
                }
                if let Some(e) = picked {
                    *ease = e;
                }
                // Bezier editor.
                let rows = Ease::NAMED.len().div_ceil(cols) as f32;
                let br = Rect::new(r.x + 40.0, r.y + 18.0 + rows * 44.0, r.w - 80.0, r.h - 30.0 - rows * 44.0);
                draw_rectangle(br.x, br.y, br.w, br.h, FIELD);
                hair(br, HAIR);
                let mut b = match *ease {
                    Ease::Bezier(b) => b,
                    _ => [0.33, 0.0, 0.67, 1.0],
                };
                let to = |x: f32, y: f32| vec2(br.x + x * br.w, br.y + (1.0 - y) * br.h);
                let h1 = to(b[0], b[1]);
                let h2 = to(b[2], b[3]);
                if pressed && grow(br, 14.0).contains(m) {
                    *drag = if (m - h1).length() < 14.0 { 1 } else if (m - h2).length() < 14.0 { 2 } else { 0 };
                }
                if !down {
                    *drag = 0;
                }
                if *drag > 0 {
                    let x = clamp01((m.x - br.x) / br.w);
                    let y = ((br.y + br.h - m.y) / br.h).clamp(-0.5, 1.5);
                    if *drag == 1 {
                        b[0] = x;
                        b[1] = y;
                    } else {
                        b[2] = x;
                        b[3] = y;
                    }
                    *ease = Ease::Bezier(b);
                }
                let (p0, p3) = (to(0.0, 0.0), to(1.0, 1.0));
                let (h1, h2) = (to(b[0], b[1]), to(b[2], b[3]));
                draw_line(p0.x, p0.y, h1.x, h1.y, 1.0, alpha(TEXT_DIM, 0.7));
                draw_line(p3.x, p3.y, h2.x, h2.y, 1.0, alpha(TEXT_DIM, 0.7));
                curve(br, *ease, acc, 2.0);
                for h in [h1, h2] {
                    draw::aa_disc(h, 5.0, if matches!(*ease, Ease::Bezier(_)) { WHITE } else { TEXT_FAINT });
                    draw::aa_ring(h, 6.5, 1.0, acc);
                }
                draw::text_t(g, F::Ui, t!("editor.kit.bezier_hint"), br.x + br.w / 2.0, br.y + br.h + 10.0, 11.0, 0.0, TEXT_FAINT, Align::Center);
                self.pop_ease = Some((*id, *ease));
            }
        }
        if r.contains(m) && (ui.pressed || ui.down) {
            ui.consumed = true;
        }
        if close {
            if pressed {
                ui.consumed = true;
                ui.pressed = false;
            }
            self.pop = None;
        }
    }

    // ------------------------------------------------------------ dialog

    /// Asks a yes / no question; the answer arrives through `modal_result(id)`.
    pub fn confirm(&mut self, id: u64, title: &str, body: &str, ok: &str, cancel: &str, danger: bool) {
        self.modal = Some(Modal { id, title: title.into(), body: body.into(), ok: ok.into(), cancel: cancel.into(), danger });
    }

    pub fn modal_result(&mut self, id: u64) -> Option<bool> {
        match self.modal_res {
            Some((m, r)) if m == id => {
                self.modal_res = None;
                Some(r)
            }
            _ => None,
        }
    }

    fn draw_modal(&mut self, ui: &mut Ui, g: &Gfx) {
        let Some(md) = self.modal.as_ref() else { return };
        let acc = self.accent;
        draw_rectangle(0.0, 0.0, g.vw, g.vh, alpha(BLACK, 0.55));
        let lines = crate::ui::wrap_text(g, F::Ui, &md.body, 15.0, 0.0, 440.0);
        let h = 130.0 + lines.len() as f32 * 21.0;
        let r = Rect::new(g.vw / 2.0 - 250.0, g.vh / 2.0 - h / 2.0, 500.0, h);
        self.over_now.push(Rect::new(0.0, 0.0, g.vw, g.vh));
        draw_rectangle(r.x + 6.0, r.y + 8.0, r.w, r.h, SHADOW);
        draw::chamfer(r, 10.0, PANEL_HEAD);
        draw::chamfer_line(r, 10.0, 1.0, HAIR_HI);
        icons::draw(if md.danger { Icon::Warning } else { Icon::Info }, vec2(r.x + 30.0, r.y + 34.0), 20.0, if md.danger { CORAL } else { acc });
        draw::text_t(g, F::UiBold, &md.title, r.x + 50.0, r.y + 35.0, 17.0, 0.06, WHITE, Align::Left);
        for (i, l) in lines.iter().enumerate() {
            draw::text_t(g, F::Ui, l, r.x + 30.0, r.y + 68.0 + i as f32 * 21.0, 15.0, 0.0, TEXT_DIM, Align::Left);
        }
        let (id, ok, cancel, danger) = (md.id, md.ok.clone(), md.cancel.clone(), md.danger);
        let by = r.y + r.h - 52.0;
        let mut res = None;
        // The buttons grow with their labels (other languages run longer).
        let bw = |label: &str, min: f32| (draw::measure(g, F::UiBold, label, 13.0, 0.14) + 36.0).max(min);
        let okr = Rect::new(r.x + r.w - 20.0 - bw(&ok, 140.0), by, bw(&ok, 140.0), 36.0);
        let cw = bw(&cancel, 130.0);
        if self.button(ui, g, "kit_modal_cancel", Rect::new(okr.x - 10.0 - cw, by, cw, 36.0), &cancel, None, false, true) || is_key_pressed(KeyCode::Escape) {
            res = Some(false);
        }
        if danger {
            draw::chamfer(grow(okr, 1.0), 6.0, alpha(CORAL, 0.35));
        }
        if self.button(ui, g, "kit_modal_ok", okr, &ok, None, true, true) || is_key_pressed(KeyCode::Enter) {
            res = Some(true);
        }
        ui.consumed = true;
        if let Some(v) = res {
            self.modal_res = Some((id, v));
            self.modal = None;
        }
    }

    // ------------------------------------------------------------ tooltips, toasts

    fn draw_tip(&mut self, ui: &Ui, g: &Gfx) {
        let Some((id, anchor, text, keys)) = self.tip_req.take() else {
            self.tip_id = 0;
            self.tip_t = 0.0;
            return;
        };
        if id != self.tip_id {
            self.tip_id = id;
            self.tip_t = 0.0;
        }
        self.tip_t += self.dt;
        if self.tip_t < 0.45 || ui.down || self.overlay_open() {
            return;
        }
        let k = clamp01((self.tip_t - 0.45) / 0.12);
        let tw = draw::measure(g, F::Ui, &text, 13.0, 0.0);
        let kw = if keys.is_empty() { 0.0 } else { draw::measure(g, F::Mono, &keys, T_SMALL, 0.0) + 18.0 };
        let w = tw + kw + 20.0;
        let mut r = Rect::new(anchor.x + anchor.w / 2.0 - w / 2.0, anchor.y + anchor.h + 6.0, w, 26.0);
        if r.y + r.h > g.vh - 4.0 {
            r.y = anchor.y - r.h - 6.0;
        }
        r.x = r.x.clamp(4.0, g.vw - w - 4.0);
        draw_rectangle(r.x + 2.0, r.y + 3.0, r.w, r.h, alpha(SHADOW, 0.5 * k));
        draw_rectangle(r.x, r.y, r.w, r.h, alpha(hex(0x1c1840), k));
        hair(r, alpha(HAIR_HI, k));
        draw::text_t(g, F::Ui, &text, r.x + 10.0, r.y + 14.0, 13.0, 0.0, alpha(TEXT, k), Align::Left);
        if !keys.is_empty() {
            keys_text(g, &keys, r.x + r.w - 10.0, r.y + 14.0, alpha(self.accent, k));
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, level: Level) {
        self.toasts.push(Toast { text: text.into(), level, t: 0.0 });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    fn draw_toasts(&mut self, g: &Gfx) {
        let dt = self.dt;
        self.toasts.retain_mut(|t| {
            t.t += dt;
            t.t < 4.0
        });
        let mut y = g.vh - 46.0;
        for t in self.toasts.iter().rev() {
            let a = clamp01(t.t / 0.15) * clamp01((4.0 - t.t) / 0.4);
            let w = draw::measure(g, F::UiSemi, &t.text, 14.0, 0.02).min(560.0) + 58.0;
            let r = Rect::new(g.vw - w - 18.0 + (1.0 - a) * 30.0, y - 40.0, w, 40.0);
            let (icon, col) = match t.level {
                Level::Info => (Icon::Info, self.accent),
                Level::Ok => (Icon::Check, MINT),
                Level::Warn => (Icon::Warning, AMBER),
                Level::Error => (Icon::Error, CORAL),
            };
            draw_rectangle(r.x + 3.0, r.y + 4.0, r.w, r.h, alpha(SHADOW, 0.6 * a));
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(PANEL_HEAD, a));
            hair(r, alpha(HAIR_HI, a));
            draw_rectangle(r.x, r.y, 3.0, r.h, alpha(col, a));
            icons::draw(icon, vec2(r.x + 22.0, r.y + 20.0), 16.0, alpha(col, a));
            let txt = draw::fit(g, F::UiSemi, &t.text, 14.0, 0.02, 560.0);
            draw::text_t(g, F::UiSemi, &txt, r.x + 40.0, r.y + 21.0, 14.0, 0.02, alpha(TEXT, a), Align::Left);
            y -= 46.0;
        }
    }
}

// ---------------------------------------------------------------- helpers

/// `r` grown by `d` on every side.
pub fn grow(r: Rect, d: f32) -> Rect {
    Rect::new(r.x - d, r.y - d, r.w + d * 2.0, r.h + d * 2.0)
}

/// `c` mixed towards black by `k`.
pub fn darken(c: Color, k: f32) -> Color {
    Color::new(c.r * (1.0 - k), c.g * (1.0 - k), c.b * (1.0 - k), c.a)
}

pub fn shift() -> bool {
    crate::input::is_key_down(KeyCode::LeftShift) || crate::input::is_key_down(KeyCode::RightShift)
}

pub fn ctrl() -> bool {
    use crate::input::is_key_down;
    is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl) || is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper)
}

pub fn alt() -> bool {
    crate::input::is_key_down(KeyCode::LeftAlt) || crate::input::is_key_down(KeyCode::RightAlt)
}

fn trim_num(v: f32, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s == "-0" || s.starts_with("-0.") && s[1..].chars().all(|c| c == '0' || c == '.') {
        return s[1..].to_string();
    }
    s
}

/// A transparency checkerboard behind colour swatches.
pub fn checker(r: Rect) {
    draw_rectangle(r.x, r.y, r.w, r.h, hex(0x2a2a2a));
    let s = 6.0;
    let mut y = r.y;
    let mut row = 0;
    while y < r.y + r.h {
        let mut x = r.x + if row % 2 == 0 { 0.0 } else { s };
        while x < r.x + r.w {
            draw_rectangle(x, y, s.min(r.x + r.w - x), s.min(r.y + r.h - y), hex(0x474747));
            x += s * 2.0;
        }
        y += s;
        row += 1;
    }
}

/// An easing curve drawn in `r` (0..1 both ways, overshoot allowed).
pub fn curve(r: Rect, e: Ease, col: Color, th: f32) {
    let n = 64;
    let pts: Vec<Vec2> = (0..=n)
        .map(|i| {
            let k = i as f32 / n as f32;
            vec2(r.x + k * r.w, r.y + r.h - e.apply(k) * r.h)
        })
        .collect();
    draw::aa_outline(&pts, th, col, false);
}

pub fn ease_label(e: Ease) -> String {
    match e {
        Ease::Bezier(_) => t!("editor.kit.custom_curve").into(),
        e => {
            let n = e.name();
            let mut s = String::new();
            for (i, c) in n.chars().enumerate() {
                if i > 0 && c.is_uppercase() {
                    s.push(' ');
                }
                s.push(c);
            }
            s
        }
    }
}

pub fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d < 1e-6 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max < 1e-6 { 0.0 } else { d / max };
    (h, s, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i as i32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips() {
        for c in [(1.0, 0.0, 0.0), (0.2, 0.6, 0.9), (0.5, 0.5, 0.5), (0.0, 0.0, 0.0), (1.0, 1.0, 0.3)] {
            let (h, s, v) = rgb_to_hsv(c.0, c.1, c.2);
            let (r, g, b) = hsv_to_rgb(h, s, v);
            assert!((r - c.0).abs() < 1e-4 && (g - c.1).abs() < 1e-4 && (b - c.2).abs() < 1e-4, "{c:?}");
        }
    }

    #[test]
    fn numbers_trim() {
        assert_eq!(trim_num(-0.0001, 2), "0.00");
        assert_eq!(trim_num(1.5, 1), "1.5");
        assert_eq!(trim_num(-2.0, 0), "-2");
    }
}
