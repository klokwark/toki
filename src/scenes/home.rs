//! The main menu on desktop (phones keep their own layout in title.rs). osu!lazer gave the
//! flow; the look is Toki's: the orb (the logo's ball-O) pulses alone to the menu music;
//! click it and it slides aside while a band of tiles slides out of it (PLAY, BUILDER,
//! SETTINGS, CREDITS, QUIT). PLAY swaps the band for the ways to play (JUMP BACK IN, SONGS,
//! PLAYLISTS, PLAYER MAPS, TUTORIAL). Esc / BACK fold it back up; left alone it folds up by
//! itself. The toolbar comes down as soon as the menu opens.
//!
//! Keys / controller: Enter / Space open and choose, ← → (↑ ↓) pick, 1-5 jump, Esc back.

use super::shell::{self, Bar};
use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::icons::{self, Icon};
use crate::input::is_key_pressed;
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Play,
    Builder,
    Settings,
    Credits,
    Quit,
    Continue,
    Songs,
    Playlists,
    PlayerMaps,
    Tutorial,
}

impl Item {
    fn label(self) -> &'static str {
        match self {
            Item::Play => t!("menus.title.play"),
            Item::Builder => t!("menus.title.builder"),
            Item::Settings => t!("menus.title.settings"),
            Item::Credits => t!("menus.title.credits"),
            Item::Quit => t!("menus.title.quit"),
            Item::Continue => t!("menus.title.jump_back_in"),
            Item::Songs => t!("ui.menu.songs"),
            Item::Playlists => t!("menus.select.tab_playlists"),
            Item::PlayerMaps => t!("menus.select.tab_player_maps"),
            Item::Tutorial => t!("menus.title.tutorial"),
        }
    }
    fn desc(self) -> &'static str {
        match self {
            Item::Play => t!("menus.title.play_desc"),
            Item::Builder => t!("menus.title.builder_desc"),
            Item::Settings => t!("menus.title.settings_desc"),
            Item::Credits => t!("menus.title.credits_desc"),
            Item::Quit => t!("ui.menu.quit_desc"),
            Item::Continue => "",
            Item::Songs => t!("ui.menu.songs_desc"),
            Item::Playlists => t!("ui.menu.playlists_desc"),
            Item::PlayerMaps => t!("ui.menu.player_maps_desc"),
            Item::Tutorial => t!("menus.title.tutorial_desc"),
        }
    }
    fn tint(self, acc: Color) -> Color {
        match self {
            Item::Play | Item::Songs => acc,
            Item::Builder | Item::PlayerMaps => IRIS,
            Item::Settings | Item::Playlists => CYAN,
            Item::Credits | Item::Tutorial => AMBER,
            Item::Quit => CORAL,
            Item::Continue => MINT,
        }
    }
    fn icon(self) -> Icon {
        match self {
            Item::Play => Icon::Play,
            Item::Builder => Icon::Wave,
            Item::Settings => Icon::Gear,
            Item::Credits => Icon::Star,
            Item::Quit => Icon::Logout,
            Item::Continue => Icon::Play,
            Item::Songs => Icon::Music,
            Item::Playlists => Icon::Layers,
            Item::PlayerMaps => Icon::User,
            Item::Tutorial => Icon::Help,
        }
    }
}

/// What the title screen has to do for the menu (it owns the scene changes).
pub enum Out {
    Open(Item),
    Bar(Bar),
}

const ORB_IDLE: f32 = 240.0;
const ORB_OPEN: f32 = 132.0;
const TILE_W: f32 = 206.0;
const TILE_WIDE: f32 = 268.0;
const TILE_H: f32 = 176.0;
const GAP: f32 = 8.0;
const SKEW: f32 = 22.0;
/// Seconds without input before the open menu folds back to the orb.
const IDLE_FOLD: f32 = 25.0;

pub struct Home {
    /// -1 the orb alone, 0 the main band, 1 PLAY's band.
    level: i32,
    open_k: f32,
    sub_k: f32,
    sel: [usize; 2],
    anim: [[f32; 5]; 2],
    orb_k: f32,
    orb_hot: bool,
    hot: Option<usize>,
    idle: f32,
    /// Time on this screen (the hint under the orb fades in after a while).
    t: f32,
    has_continue: bool,
}

impl Home {
    pub fn new(has_continue: bool) -> Home {
        Home { level: -1, open_k: 0.0, sub_k: 0.0, sel: [0, 0], anim: [[0.0; 5]; 2], orb_k: 0.0, orb_hot: false, hot: None, idle: 0.0, t: 0.0, has_continue }
    }

    /// Back from another screen: open where that screen lives (title.rs' old mode numbers).
    pub fn returning(has_continue: bool, mode: usize) -> Home {
        let mut h = Home::new(has_continue);
        let (level, item) = match mode {
            0 => (1, Item::Songs),
            1 => (1, Item::Tutorial),
            3 => (0, Item::Builder),
            4 => (0, Item::Settings),
            5 => (0, Item::Credits),
            _ => (0, Item::Play),
        };
        h.level = level;
        h.open_k = 1.0;
        h.sub_k = if level == 1 { 1.0 } else { 0.0 };
        let l = level as usize;
        h.sel[l] = h.items(l).iter().position(|i| *i == item).unwrap_or(0);
        h.anim[l][h.sel[l]] = 1.0;
        if level == 1 {
            h.sel[0] = 0;
        }
        h
    }

    fn items(&self, level: usize) -> Vec<Item> {
        if level == 0 {
            vec![Item::Play, Item::Builder, Item::Settings, Item::Credits, Item::Quit]
        } else if self.has_continue {
            vec![Item::Continue, Item::Songs, Item::Playlists, Item::PlayerMaps, Item::Tutorial]
        } else {
            vec![Item::Songs, Item::Playlists, Item::PlayerMaps, Item::Tutorial]
        }
    }

    pub fn is_open(&self) -> bool {
        self.level >= 0
    }

    fn orb_pos(&self, vw: f32, vh: f32) -> (Vec2, f32) {
        let k = ease_in_out_cubic(clamp01(self.open_k));
        let r = ORB_IDLE + (ORB_OPEN - ORB_IDLE) * k;
        let n = |l: usize| self.items(l).len() as f32;
        let count = n(0) + (n(1) - n(0)) * self.sub_k;
        let band_w = (count - 1.0) * (TILE_W + GAP) + TILE_WIDE;
        let open_x = ((vw - band_w - ORB_OPEN * 2.0 - 40.0) / 2.0 + ORB_OPEN).max(ORB_OPEN + 60.0);
        let x = vw / 2.0 + (open_x - vw / 2.0) * k;
        (vec2(x, vh / 2.0 + 10.0), r)
    }

    /// Each tile's final rect in `level`'s band (the selected one is wider).
    fn tile_rects(&self, level: usize, vw: f32, vh: f32) -> Vec<Rect> {
        let n = self.items(level).len();
        let (c, _) = self.orb_pos(vw, vh);
        let mut x = c.x + ORB_OPEN + 40.0;
        let y = vh / 2.0 + 10.0 - TILE_H / 2.0;
        (0..n)
            .map(|i| {
                let w = TILE_W + (TILE_WIDE - TILE_W) * self.anim[level][i];
                let r = Rect::new(x, y, w, TILE_H);
                x += w + GAP;
                r
            })
            .collect()
    }

    fn set_level(&mut self, ctx: &mut Ctx, level: i32) {
        if level == self.level {
            return;
        }
        if level > self.level {
            ctx.play(if self.level < 0 { Sfx::UiSting } else { Sfx::UiExpand });
        } else {
            ctx.play(Sfx::UiCollapse);
        }
        if level == 1 && self.level == 0 {
            // SONGS first (JUMP BACK IN sits just left of it).
            self.sel[1] = usize::from(self.has_continue);
        }
        self.level = level;
        self.idle = 0.0;
    }

    pub fn update(&mut self, ctx: &mut Ctx, bar: Option<Bar>) -> Option<Out> {
        let dt = ctx.dt;
        self.t += dt;
        self.idle += dt;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        self.open_k = damp(self.open_k, if self.level >= 0 { 1.0 } else { 0.0 }, 7.0, dt);
        self.sub_k = damp(self.sub_k, if self.level == 1 { 1.0 } else { 0.0 }, 8.0, dt);
        for l in 0..2 {
            for i in 0..5 {
                let on = i == self.sel[l] && self.level == l as i32;
                self.anim[l][i] = damp(self.anim[l][i], if on { 1.0 } else { 0.0 }, 14.0, dt);
            }
        }
        if ctx.ui.mouse_moved || ctx.ui.pressed {
            self.idle = 0.0;
        }
        if let Some(b) = bar {
            self.idle = 0.0;
            if b == Bar::Home {
                self.set_level(ctx, -1);
                return None;
            }
            return Some(Out::Bar(b));
        }
        if self.level >= 0 && self.idle > IDLE_FOLD {
            self.set_level(ctx, -1);
        }

        // ---- keys
        let enter = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::KpEnter);
        if is_key_pressed(KeyCode::Escape) {
            self.idle = 0.0;
            if self.level >= 0 {
                ctx.play(Sfx::UiBack);
                self.set_level(ctx, self.level - 1);
                return None;
            }
            return Some(Out::Open(Item::Quit));
        }
        if self.level < 0 {
            if enter || is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) {
                self.set_level(ctx, 0);
            }
        } else {
            let l = self.level as usize;
            let n = self.items(l).len();
            let before = self.sel[l];
            let next = is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) || is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S);
            let prev = is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) || is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W);
            if next {
                self.sel[l] = (self.sel[l] + 1).min(n - 1);
            }
            if prev {
                self.sel[l] = self.sel[l].saturating_sub(1);
            }
            for (i, k) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5].iter().enumerate() {
                if i < n && is_key_pressed(*k) {
                    self.sel[l] = i;
                }
            }
            if self.sel[l] != before {
                self.idle = 0.0;
                ctx.hover_sfx(self.sel[l]);
            }
            if enter {
                self.idle = 0.0;
                return self.choose(ctx, self.items(l)[self.sel[l]]);
            }
        }

        // ---- mouse: the orb
        let (c, r) = self.orb_pos(vw, vh);
        let over_orb = ctx.ui.mouse.distance(c) < r * 1.05 && !ctx.ui.consumed;
        if over_orb && !self.orb_hot && ctx.ui.mouse_moved {
            ctx.hover_sfx(0);
        }
        self.orb_hot = over_orb;
        self.orb_k = damp(self.orb_k, if over_orb { 1.0 } else { 0.0 }, 12.0, dt);
        if over_orb && ctx.ui.pressed {
            ctx.ui.consumed = true;
            match self.level {
                -1 => self.set_level(ctx, 0),
                0 => self.set_level(ctx, 1),
                _ => {
                    let it = self.items(1)[self.sel[1]];
                    return self.choose(ctx, it);
                }
            }
            return None;
        }
        // Idle: a click anywhere opens.
        if self.level < 0 && ctx.ui.pressed && !ctx.ui.consumed && ctx.ui.mouse.y > shell::BAR_H {
            ctx.ui.consumed = true;
            self.set_level(ctx, 0);
            return None;
        }

        // ---- mouse: tiles
        self.hot = None;
        if self.level >= 0 && self.open_k > 0.8 {
            let l = self.level as usize;
            let rects = self.tile_rects(l, vw, vh);
            if let Some(i) = rects.iter().position(|r| r.contains(ctx.ui.mouse)) {
                self.hot = Some(i);
                if ctx.ui.mouse_moved && self.sel[l] != i {
                    self.sel[l] = i;
                    ctx.hover_sfx(i);
                }
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    self.sel[l] = i;
                    return self.choose(ctx, self.items(l)[i]);
                }
            }
        }
        None
    }

    fn choose(&mut self, ctx: &mut Ctx, it: Item) -> Option<Out> {
        match it {
            Item::Play => {
                self.set_level(ctx, 1);
                None
            }
            Item::Quit => {
                ctx.play(Sfx::UiBack);
                Some(Out::Open(it))
            }
            _ => {
                ctx.play(Sfx::UiSelect);
                Some(Out::Open(it))
            }
        }
    }

    pub fn draw(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let beat = ctx.beat();
        let (c, r) = self.orb_pos(vw, vh);

        // ---- the band behind the tiles
        let bk = ease_out_cubic(clamp01(self.open_k));
        if bk > 0.01 {
            let bh = (TILE_H + 36.0) * bk;
            let y = vh / 2.0 + 10.0 - bh / 2.0;
            draw_rectangle(0.0, y, vw, bh, alpha(BG0, 0.55 * bk));
            draw::hatch(Rect::new(0.0, y, vw, bh), 14.0, 1.0, alpha(WHITE, 0.025 * bk));
            for yy in [y, y + bh - 1.5] {
                draw::quad(
                    [vec2(c.x, yy), vec2(vw, yy), vec2(vw, yy + 1.5), vec2(c.x, yy + 1.5)],
                    [alpha(acc, 0.8 * bk), alpha(acc, 0.0), alpha(acc, 0.0), alpha(acc, 0.8 * bk)],
                );
            }
        }

        // ---- tiles: level 0 folds into the orb while PLAY's band unfolds out of it
        for l in 0..2usize {
            let v = self.open_k * if l == 0 { 1.0 - self.sub_k } else { self.sub_k };
            if v > 0.01 {
                self.draw_band(ctx, l, v, c.x, beat.pulse);
            }
        }

        // ---- the orb on top
        shell::orb(ctx, c, r, self.orb_k, 1.0);

        // ---- under the orb: the hint when alone, the selected tile's line when open
        let g = &ctx.gfx;
        let idle_k = clamp01((1.0 - self.open_k) * 1.5) * clamp01((self.t - 2.5) / 1.2);
        if idle_k > 0.01 {
            let a = idle_k * (0.55 + 0.25 * (ctx.time * 2.0).sin().abs());
            draw::text_t(g, F::UiBold, t!("ui.menu.hint"), c.x, (c.y + r * 1.62 + 34.0).min(vh - 110.0), 15.0, 0.45, alpha(TEXT_DIM, a), Align::Center);
        }
        if self.level >= 0 {
            let l = self.level as usize;
            let it = self.items(l)[self.sel[l].min(self.items(l).len() - 1)];
            let rects = self.tile_rects(l, vw, vh);
            if let Some(rr) = rects.get(self.sel[l]) {
                let d = it.desc();
                let a = self.anim[l][self.sel[l]] * clamp01(self.open_k * 2.0 - 1.0);
                if !d.is_empty() && a > 0.01 {
                    let x = (rr.x + rr.w / 2.0 - 12.0).clamp(c.x + ORB_OPEN, vw - 60.0);
                    draw::text_t(g, F::UiSemi, d, x, rr.y + rr.h + 52.0, 17.0, 0.02, alpha(TEXT, 0.85 * a), Align::Center);
                }
            }
        }
    }

    fn draw_band(&self, ctx: &mut Ctx, l: usize, v: f32, from_x: f32, pulse: f32) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let items = self.items(l);
        let rects = self.tile_rects(l, vw, vh);
        for (i, (it, rr)) in items.iter().zip(rects.iter()).enumerate() {
            let k = ease_out_cubic(clamp01(v * 1.5 - i as f32 * 0.1));
            if k <= 0.01 {
                continue;
            }
            // Slide out of the orb.
            let x = from_x + (rr.x - from_x) * k;
            let r = Rect::new(x, rr.y, rr.w, rr.h);
            let a = self.anim[l][i];
            let tint = it.tint(acc);
            let base = mix(BG1, tint, 0.16 + 0.1 * a);
            let top = mix(base, tint, 0.55 * a + 0.12 * a * pulse);
            draw::skew_grad(r, SKEW, alpha(top, 0.96 * k), alpha(base, 0.9 * k));
            draw::hatch(r, 12.0, 1.0, alpha(WHITE, (0.03 + 0.05 * a) * k));
            // A bright edge on the selected tile.
            if a > 0.01 {
                draw::poly(&[vec2(r.x + SKEW, r.y), vec2(r.x + r.w + SKEW, r.y), vec2(r.x + r.w + SKEW - 1.0, r.y + 4.0), vec2(r.x + SKEW - 1.0, r.y + 4.0)], alpha(brighten(tint, 0.5), a * k));
            }
            let cx = r.x + r.w / 2.0;
            let g = &ctx.gfx;
            let col = alpha(mix(mix(TEXT_DIM, tint, 0.35), WHITE, a), k);
            if *it == Item::Continue {
                self.draw_continue(ctx, r, a, k);
                continue;
            }
            let bounce = 1.0 + 0.14 * a + 0.05 * a * pulse;
            icons::draw(it.icon(), vec2(cx, r.y + 70.0 - 6.0 * a), 46.0 * bounce, col);
            let (label, size) = fit_shrink(g, it.label(), 26.0, r.w - 30.0);
            draw::text_t(g, F::Hero, &label, cx, r.y + r.h - 44.0, size, 0.02, col, Align::Center);
        }
    }

    /// JUMP BACK IN: the last song's cover with its title.
    fn draw_continue(&self, ctx: &mut Ctx, r: Rect, a: f32, k: f32) {
        let Some(id) = ctx.settings.last_song.clone() else {
            return;
        };
        let e = ctx.lib.find(&id).cloned();
        let cover = e.as_ref().and_then(|e| ctx.cover(e));
        let g = &ctx.gfx;
        let cx = r.x + r.w / 2.0;
        let cs = 76.0 + 10.0 * a;
        if let Some(t) = cover {
            draw_rectangle(cx - cs / 2.0 - 3.0, r.y + 18.0 - 3.0, cs + 6.0, cs + 6.0, alpha(WHITE, 0.8 * k));
            draw_texture_ex(&t, cx - cs / 2.0, r.y + 18.0, alpha(WHITE, k), DrawTextureParams { dest_size: Some(vec2(cs, cs)), ..Default::default() });
            icons::draw(Icon::Play, vec2(cx, r.y + 18.0 + cs / 2.0), 30.0 * (0.8 + 0.4 * a), alpha(WHITE, k * (0.4 + 0.6 * a)));
        }
        let col = alpha(mix(TEXT, WHITE, a), k);
        let (label, size) = fit_shrink(g, Item::Continue.label(), 22.0, r.w - 30.0);
        draw::text_t(g, F::Hero, &label, cx, r.y + r.h - 50.0, size, 0.02, col, Align::Center);
        if let Some(e) = e {
            let t = draw::fit(g, F::UiSemi, &e.meta.title, 14.0, 0.02, r.w - 30.0);
            draw::text_t(g, F::UiSemi, &t, cx, r.y + r.h - 24.0, 14.0, 0.02, alpha(TEXT_DIM, k), Align::Center);
        }
    }

    /// Keys for the hint bar.
    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.level < 0 {
            vec![("ENTER", t!("ui.menu.open")), ("ESC", t!("menus.title.quit"))]
        } else {
            vec![("← →", t!("ui.menu.pick")), ("ENTER", t!("ui.menu.choose")), ("ESC", t!("ui.back"))]
        }
    }

    /// The toolbar and BACK show once the menu is open.
    pub fn chrome(&self) -> f32 {
        clamp01(self.open_k * 1.3 - 0.2)
    }

    pub fn back(&mut self, ctx: &mut Ctx) {
        self.set_level(ctx, self.level - 1);
    }
}

/// The label at `size`, shrunk (down to 55 %) before it's cut short to fit `max_w`.
fn fit_shrink(g: &crate::gfx::Gfx, s: &str, size: f32, max_w: f32) -> (String, f32) {
    let w = draw::measure(g, F::Hero, s, size, 0.02);
    if w <= max_w {
        return (s.to_string(), size);
    }
    let size = (size * max_w / w).max(size * 0.55);
    (draw::fit(g, F::Hero, s, size, 0.02, max_w), size)
}
