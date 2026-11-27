//! The main menu on desktop (phones keep their own layout in title.rs), 0.4.1: the song's
//! level world plays behind (scenes/world.rs); on the left, dark slanted plates with big thin
//! titles (PLAY, BUILDER, FRIENDS, MORE), the song art on their right edge; the CONTINUE
//! diamond with the last song; the newest song in the corner. MORE swaps the bottom row for
//! SETTINGS, TUTORIAL, CREDITS, QUIT.
//!
//! Everything snaps in one after the other with a soft tick when the menu opens, leans out on
//! hover, squashes on a press and flies out before the next screen comes.
//!
//! Keys / controller: arrows move, Enter / Space choose, Esc back (MORE → main row → QUIT?).

use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::input::is_key_pressed;
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Play,
    Builder,
    Friends,
    More,
    Continue,
    NewSong,
    Settings,
    Tutorial,
    Credits,
    Quit,
    Official,
    PlayerSongs,
    Multiplayer,
}

const N_ITEMS: usize = 13;

impl Item {
    fn label(self) -> &'static str {
        match self {
            Item::Play => t!("ui.home.play"),
            Item::Builder => t!("ui.home.builder"),
            Item::Friends => t!("ui.home.friends"),
            Item::More => t!("ui.home.more"),
            Item::Continue => t!("ui.home.continue"),
            Item::NewSong => t!("ui.home.new_song"),
            Item::Settings => t!("ui.home.settings"),
            Item::Tutorial => t!("ui.home.tutorial"),
            Item::Credits => t!("ui.home.credits"),
            Item::Quit => t!("ui.home.quit"),
            Item::Official => t!("ui.home.official"),
            Item::PlayerSongs => t!("ui.home.player_songs"),
            Item::Multiplayer => t!("ui.home.multiplayer"),
        }
    }
    /// The colour line under the plate (solid: no gradients).
    fn edge(self, acc: Color) -> Color {
        match self {
            Item::Play | Item::Continue | Item::NewSong | Item::Official => acc,
            Item::PlayerSongs => hex(0xf0a640),
            Item::Multiplayer => hex(0x5b8cff),
            Item::Builder => hex(0x5b8cff),
            Item::Friends => hex(0x43c9b8),
            Item::More | Item::Credits => hex(0xf0a640),
            Item::Settings => hex(0x8f9bb3),
            Item::Tutorial => hex(0x43c9b8),
            Item::Quit => CORAL,
        }
    }
}

/// What the title screen does for the menu (it owns the scene changes).
pub enum Out {
    Open(Item),
    /// Esc / BACK in the PLAY menu.
    Back,
}

/// A plate: its item, its rect relative to the cluster, and the title size.
struct Plate {
    item: Item,
    r: Rect,
    size: f32,
}

const SKEW: f32 = 40.0;
/// Plate fill: a flat, slightly cool near-black.
const PLATE: Color = Color { r: 0.085, g: 0.08, b: 0.12, a: 0.93 };

pub struct Home {
    /// Time on this screen (drives the entrance).
    t: f32,
    /// Leaving: time since the exit started, and what then opens.
    exit: Option<(f32, Item)>,
    sel: Item,
    /// Hover / selection ease per item (index = item as usize).
    anim: [f32; N_ITEMS],
    /// A short squash on the pressed item.
    press: [f32; N_ITEMS],
    /// A refusal wiggle (MULTIPLAYER).
    shake: f32,
    /// The PLAY menu (OFFICIAL SONGS, PLAYER SONGS, MULTIPLAYER) instead of the main one.
    play: bool,
    more: bool,
    more_k: f32,
    /// Entrance ticks already played.
    ticks: usize,
    has_continue: bool,
    /// Plates' hit areas from the last draw (absolute).
    hits: Vec<(Item, Rect)>,
    hot: Option<Item>,
}

fn idx(i: Item) -> usize {
    i as usize
}

impl Home {
    pub fn new(has_continue: bool) -> Home {
        Home { t: 0.0, exit: None, sel: Item::Play, anim: [0.0; N_ITEMS], press: [0.0; N_ITEMS], shake: 0.0, play: false, more: false, more_k: 0.0, ticks: 0, has_continue, hits: Vec::new(), hot: None }
    }

    /// The PLAY menu: OFFICIAL SONGS, PLAYER SONGS, MULTIPLAYER (soon), and CONTINUE.
    pub fn play_menu(has_continue: bool, sel_player: bool) -> Home {
        let mut h = Home::new(has_continue);
        h.play = true;
        h.sel = if sel_player { Item::PlayerSongs } else { Item::Official };
        h
    }

    /// Back from another screen (title.rs' old mode numbers pick what's selected).
    pub fn returning(has_continue: bool, mode: usize) -> Home {
        let mut h = Home::new(has_continue);
        let (sel, more) = match mode {
            1 => (Item::Tutorial, true),
            2 => (Item::Friends, false),
            3 => (Item::Builder, false),
            4 => (Item::Settings, true),
            5 => (Item::Credits, true),
            _ => (Item::Play, false),
        };
        h.sel = sel;
        h.more = more;
        h.more_k = if more { 1.0 } else { 0.0 };
        h
    }

    /// The cluster's top-left.
    fn origin(vh: f32) -> Vec2 {
        vec2(150.0, vh / 2.0 - 272.0)
    }

    fn plates(&self) -> (Vec<Plate>, Vec<Plate>) {
        if self.play {
            return (
                vec![
                    Plate { item: Item::Official, r: Rect::new(60.0, 0.0, 680.0, 156.0), size: 84.0 },
                    Plate { item: Item::PlayerSongs, r: Rect::new(0.0, 196.0, 640.0, 132.0), size: 66.0 },
                ],
                vec![Plate { item: Item::Multiplayer, r: Rect::new(40.0, 368.0, 600.0, 112.0), size: 52.0 }],
            );
        }
        let main = vec![
            Plate { item: Item::Play, r: Rect::new(60.0, 0.0, 680.0, 156.0), size: 92.0 },
            Plate { item: Item::Builder, r: Rect::new(0.0, 196.0, 640.0, 132.0), size: 72.0 },
        ];
        let row = vec![
            Plate { item: Item::Friends, r: Rect::new(40.0, 368.0, 300.0, 112.0), size: 52.0 },
            Plate { item: Item::More, r: Rect::new(362.0, 368.0, 300.0, 112.0), size: 52.0 },
        ];
        (main, row)
    }

    /// MORE's menu: a column of plates sliding in on the right (absolute positions).
    fn more_plates(vw: f32, vh: f32) -> Vec<Plate> {
        let (w, h, gap) = (470.0, 96.0, 22.0);
        let y0 = vh / 2.0 - (4.0 * h + 3.0 * gap) / 2.0 + 20.0;
        [Item::Settings, Item::Tutorial, Item::Credits, Item::Quit]
            .iter()
            .enumerate()
            .map(|(i, it)| Plate { item: *it, r: Rect::new(vw - w - 110.0 + i as f32 * 14.0, y0 + i as f32 * (h + gap), w, h), size: 48.0 })
            .collect()
    }

    /// The order the arrows walk: the plates top to bottom, then CONTINUE.
    fn nav(&self) -> Vec<Item> {
        if self.play {
            let mut v = vec![Item::Official, Item::PlayerSongs, Item::Multiplayer];
            if self.has_continue {
                v.push(Item::Continue);
            }
            return v;
        }
        if self.more {
            return vec![Item::Settings, Item::Tutorial, Item::Credits, Item::Quit];
        }
        let mut v = vec![Item::Play, Item::Builder, Item::Friends, Item::More];
        if self.has_continue {
            v.push(Item::Continue);
        }
        v
    }

    fn set_more(&mut self, ctx: &mut Ctx, on: bool) {
        if on == self.more {
            return;
        }
        self.more = on;
        ctx.play(if on { Sfx::UiExpand } else { Sfx::UiCollapse });
        self.sel = if on { Item::Settings } else { Item::More };
    }

    /// The menu's entrance: how far element `i` (in order of appearance) is in.
    fn enter(&self, i: usize) -> f32 {
        let k = clamp01((self.t - 0.06 - i as f32 * 0.055) / 0.42);
        let out = self.exit.map(|(e, _)| clamp01((e - i as f32 * 0.025) / 0.2)).unwrap_or(0.0);
        if out > 0.0 {
            return 1.0 - ease_in_cubic(out);
        }
        k
    }

    pub fn update(&mut self, ctx: &mut Ctx) -> Option<Out> {
        let dt = ctx.dt;
        self.t += dt;
        // Entrance ticks: a soft rising tick as each element lands.
        while self.ticks < 7 && self.t >= 0.06 + self.ticks as f32 * 0.055 + 0.2 {
            ctx.hover_sfx(self.ticks);
            self.ticks += 1;
        }
        if let Some((e, it)) = &mut self.exit {
            *e += dt;
            if *e > 0.26 {
                let it = *it;
                self.exit = None;
                return Some(Out::Open(it));
            }
            return None;
        }
        self.more_k = damp(self.more_k, if self.more { 1.0 } else { 0.0 }, 14.0, dt);
        self.shake = (self.shake - dt * 3.0).max(0.0);
        for i in 0..N_ITEMS {
            let on = self.sel as usize == i;
            self.anim[i] = damp(self.anim[i], if on { 1.0 } else { 0.0 }, 18.0, dt);
            self.press[i] = (self.press[i] - dt * 5.0).max(0.0);
        }

        // ---- keys
        let nav = self.nav();
        let at = nav.iter().position(|i| *i == self.sel).unwrap_or(0);
        let before = self.sel;
        let down = is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S);
        let up = is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W);
        let right = is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D);
        let left = is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A);
        if down {
            self.sel = nav[(at + 1).min(nav.len() - 1)];
        }
        if up {
            self.sel = nav[at.saturating_sub(1)];
        }
        if right {
            self.sel = match self.sel {
                Item::Friends => Item::More,
                Item::More => {
                    self.set_more(ctx, true);
                    Item::Settings
                }
                s if self.more => s,
                s if self.has_continue => {
                    let _ = s;
                    Item::Continue
                }
                s => s,
            };
        }
        if left {
            self.sel = match self.sel {
                Item::Continue if self.play => Item::Official,
                Item::Continue => Item::Play,
                Item::More => Item::Friends,
                s if self.more => {
                    let _ = s;
                    self.set_more(ctx, false);
                    Item::More
                }
                s => s,
            };
        }
        if self.sel != before {
            ctx.hover_sfx(self.nav().iter().position(|i| *i == self.sel).unwrap_or(0));
        }
        if is_key_pressed(KeyCode::Escape) {
            if self.play {
                ctx.play(Sfx::UiBack);
                return Some(Out::Back);
            }
            if self.more {
                ctx.play(Sfx::UiBack);
                self.set_more(ctx, false);
                return None;
            }
            return Some(Out::Open(Item::Quit));
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::KpEnter) {
            return self.choose(ctx, self.sel);
        }

        // ---- mouse (hit areas from the last draw; with MORE open only its menu, and a click
        // anywhere else closes it)
        let more_items = [Item::Settings, Item::Tutorial, Item::Credits, Item::Quit];
        let hot = if self.t > 0.4 { self.hits.iter().rev().filter(|(i, _)| !self.more || more_items.contains(i)).find(|(_, r)| r.contains(ctx.ui.mouse)).map(|(i, _)| *i) } else { None };
        if self.more && hot.is_none() && ctx.ui.pressed && !ctx.ui.consumed && self.more_k > 0.8 {
            ctx.ui.consumed = true;
            ctx.play(Sfx::UiBack);
            self.set_more(ctx, false);
            return None;
        }
        if hot != self.hot {
            if let (Some(h), true) = (hot, ctx.ui.mouse_moved) {
                self.sel = h;
                ctx.hover_sfx(self.nav().iter().position(|i| *i == h).unwrap_or(0));
            }
            self.hot = hot;
        }
        if let Some(h) = hot {
            if ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.sel = h;
                return self.choose(ctx, h);
            }
        }
        None
    }

    fn choose(&mut self, ctx: &mut Ctx, it: Item) -> Option<Out> {
        self.press[idx(it)] = 1.0;
        match it {
            Item::Multiplayer => {
                ctx.play(Sfx::UiError);
                self.shake = 1.0;
                None
            }
            Item::More => {
                ctx.play(Sfx::UiSelect);
                self.set_more(ctx, true);
                None
            }
            // The quit question and the tutorial take over this screen; no exit animation.
            Item::Quit | Item::Tutorial => {
                ctx.play(Sfx::UiSelect);
                Some(Out::Open(it))
            }
            _ => {
                ctx.play(Sfx::UiSelect);
                ctx.play(Sfx::UiSwipe);
                self.exit = Some((0.0, it));
                None
            }
        }
    }

    pub fn draw(&mut self, ctx: &mut Ctx, new_songs: usize, newest: Option<&crate::song::SongEntry>) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let par = super::shell::parallax(ctx, 0.35);
        let o = Self::origin(vh) + par;
        self.hits.clear();
        let (main, row) = self.plates();
        let cover = ctx.music.song_id.clone().and_then(|id| ctx.lib.find(&id).cloned()).and_then(|e| ctx.cover(&e));
        let builder_art = ctx.lib.songs.iter().rev().find(|e| e.player || !e.id.is_empty()).cloned().and_then(|e| ctx.cover(&e));
        let mut order = 0usize;
        for p in &main {
            let k = self.enter(order);
            order += 1;
            let art = match p.item {
                Item::Play | Item::Official => cover.clone(),
                Item::Builder => builder_art.clone(),
                Item::PlayerSongs => player_art(ctx),
                _ => None,
            };
            let sub = match p.item {
                Item::Play => tn!("ui.home.songs", ctx.lib.songs.len()),
                Item::Official => tn!("ui.home.songs", ctx.lib.songs.iter().filter(|e| !e.player).count()),
                Item::PlayerSongs => t!("ui.home.player_sub").to_string(),
                _ => t!("ui.home.builder_sub").to_string(),
            };
            self.draw_plate(ctx, p, o, k, art.as_ref(), &sub, 0.0);
        }
        // The bottom row: FRIENDS / MORE (MULTIPLAYER in the PLAY menu).
        for (i, p) in row.iter().enumerate() {
            let k = self.enter(order + i);
            let sub = match p.item {
                Item::Friends => friends_sub(ctx),
                Item::More => t!("ui.home.more_sub").to_string(),
                Item::Multiplayer => t!("ui.home.multi_sub").to_string(),
                _ => String::new(),
            };
            self.draw_plate(ctx, p, o, k, None, &sub, 0.0);
        }
        order += 2;
        // NEW on PLAY.
        if new_songs > 0 && !self.play {
            let k = ease_out_back(self.enter(order));
            let c = o + vec2(60.0 + 680.0 - 16.0, -2.0);
            if k > 0.0 {
                draw::diamond(c + vec2(3.0, 5.0), 46.0 * k, alpha(BLACK, 0.3 * k));
                draw::diamond(c, 46.0 * k, alpha(WHITE, 0.85 * k));
                draw::diamond(c, 42.0 * k, alpha(hex(0x2a9d93), k));
                draw::text_t(&ctx.gfx, F::UiBold, t!("ui.home.new"), c.x, c.y, 15.0 * k, 0.08, alpha(WHITE, k), Align::Center);
            }
        }
        order += 1;
        if self.has_continue {
            self.draw_continue(ctx, o + vec2(965.0, 285.0), self.enter(order));
        }
        order += 1;
        if let Some(e) = newest.filter(|_| !self.play) {
            self.draw_newest(ctx, e, vw, vh, self.enter(order));
        }
        // MORE: a dark band from the right with its menu, each plate snapping in from the edge.
        if self.more_k > 0.01 {
            let mk = self.more_k;
            let x0 = vw * 0.55;
            crate::gfx::draw::quad(
                [vec2(x0, 0.0), vec2(vw, 0.0), vec2(vw, vh), vec2(x0, vh)],
                [alpha(BG0, 0.0), alpha(BG0, 0.9 * mk), alpha(BG0, 0.9 * mk), alpha(BG0, 0.0)],
            );
            let plates = Self::more_plates(vw, vh);
            if let Some(f) = plates.first() {
                let g = &ctx.gfx;
                let hx = f.r.x + 40.0 + (1.0 - mk) * 200.0;
                draw::diamond(vec2(hx, f.r.y - 34.0), 4.0, alpha(ctx.stage.accent, mk));
                draw::text_t(g, F::UiBold, &crate::i18n::upper(Item::More.label()), hx + 14.0, f.r.y - 34.0, 15.0, 0.42, alpha(ctx.stage.accent, mk), Align::Left);
            }
            for (i, p) in plates.iter().enumerate() {
                let ki = clamp01(mk * 1.5 - i as f32 * 0.1);
                let push = vec2((1.0 - ease_out_back(ki)) * 260.0, 0.0);
                self.draw_plate(ctx, p, push, ki, None, "", 0.0);
            }
        }
        if !self.play {
            let g = &ctx.gfx;
            let ver = format!("v{} · {}", crate::update::current_version(), crate::online::api::CODENAME.to_uppercase());
            draw::text_t(g, F::UiSemi, &ver, 44.0, vh - 40.0, 14.0, 0.28, alpha(TEXT_DIM, 0.6), Align::Left);
        }
        let _ = acc;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_plate(&mut self, ctx: &mut Ctx, p: &Plate, o: Vec2, k: f32, art: Option<&Texture2D>, sub: &str, drop: f32) {
        if k <= 0.01 {
            return;
        }
        let acc = ctx.stage.accent;
        let a = self.anim[idx(p.item)];
        let press = self.press[idx(p.item)];
        let e = ease_out_back(k);
        // In from the left; leans right on hover; a quick squash on a press.
        let sc = 1.0 - 0.035 * (press * std::f32::consts::PI).sin();
        let disabled = p.item == Item::Multiplayer;
        let wiggle = if disabled { (self.shake * 30.0).sin() * 10.0 * self.shake } else { 0.0 };
        let x = o.x + p.r.x - (1.0 - e) * 90.0 + 16.0 * ease_out_cubic(a) + wiggle;
        let y = o.y + p.r.y + drop;
        let (w, h) = (p.r.w * sc, p.r.h * sc);
        let (x, y) = (x + (p.r.w - w) / 2.0, y + (p.r.h - h) / 2.0);
        let al = clamp01(k * 2.0);
        self.hits.push((p.item, Rect::new(x, y, w, h)));
        let pts = [vec2(x + SKEW, y), vec2(x + w, y), vec2(x + w - SKEW, y + h), vec2(x, y + h)];
        // Shadow, body, art, outline.
        draw::poly(&pts.map(|q| q + vec2(6.0, 14.0)), alpha(BLACK, 0.3 * al));
        draw::poly(&pts, alpha(mix(PLATE, mix(PLATE, acc, 0.14), a), PLATE.a * al));
        if let Some(t) = art {
            plate_art(t, x, y, w, h, al * (0.85 + 0.15 * a));
        }
        // Top sheen.
        draw::poly(&[pts[0], pts[1], vec2(x + w - SKEW * 0.15, y + h * 0.15), vec2(x + SKEW * 0.85, y + h * 0.15)], alpha(WHITE, (0.03 + 0.04 * a) * al));
        if a > 0.01 {
            draw::outline(&pts, 2.0, alpha(WHITE, 0.6 * a * al), true);
            // The selection diamond on the left.
            let c = vec2(x - 26.0, y + h / 2.0);
            ctx.gfx.additive(true);
            draw::glow_raw(&ctx.gfx, c, 30.0, alpha(WHITE, 0.4 * a * al));
            ctx.gfx.additive(false);
            draw::diamond(c, 8.0 * a, alpha(WHITE, al));
        }
        // The colour line underneath.
        let ec = p.item.edge(acc);
        draw::poly(&[vec2(x + 14.0, y + h + 6.0), vec2(x + w - SKEW - 10.0, y + h + 6.0), vec2(x + w - SKEW - 12.0, y + h + 11.0), vec2(x + 12.0, y + h + 11.0)], alpha(ec, (0.75 + 0.25 * a) * al));
        // Title and the line under it.
        let g = &ctx.gfx;
        let tx = x + SKEW * 0.6 + p.size * 0.25 + 20.0;
        let title_y = if sub.is_empty() { y + h * 0.5 } else { y + h * 0.42 };
        let max_w = w * if art.is_some() { 0.6 } else { 0.86 } - (tx - x);
        let size = fit_size(g, F::Light, p.item.label(), p.size, max_w);
        let ta = if disabled { 0.42 } else { 1.0 };
        draw::text_t(g, F::Light, p.item.label(), tx, title_y, size, 0.0, alpha(WHITE, al * ta), Align::Left);
        if disabled {
            soon_badge(g, vec2(x + w - SKEW - 18.0, y - 4.0), al);
        }
        if !sub.is_empty() {
            let sy = y + h - 24.0;
            draw::diamond(vec2(tx + 5.0, sy), 4.0, alpha(WHITE, 0.6 * al));
            let tr = if p.size < 60.0 { 0.16 } else { 0.26 };
            let s = draw::fit(g, F::UiBold, sub, 14.0, tr, w - (tx - x) - SKEW - 34.0);
            draw::text_t(g, F::UiBold, &s, tx + 18.0, sy, 14.0, tr, alpha(WHITE, 0.62 * al), Align::Left);
        }
    }

    /// CONTINUE: the last song's cover in a big diamond.
    fn draw_continue(&mut self, ctx: &mut Ctx, c: Vec2, k: f32) {
        if k <= 0.01 {
            return;
        }
        let Some(id) = ctx.settings.last_song.clone() else {
            return;
        };
        let e = ctx.lib.find(&id).cloned();
        let cover = e.as_ref().and_then(|e| ctx.cover(e));
        let a = self.anim[idx(Item::Continue)];
        let press = self.press[idx(Item::Continue)];
        let r = 190.0 * ease_out_back(k) * (1.0 + 0.04 * a - 0.04 * (press * std::f32::consts::PI).sin());
        let al = clamp01(k * 2.0);
        self.hits.push((Item::Continue, Rect::new(c.x - r * 0.7, c.y - r * 0.7, r * 1.4, r * 1.4)));
        let spin = (1.0 - ease_out_cubic(k)) * 0.6;
        let pts = |rr: f32| -> [Vec2; 4] { [0.0f32, 1.0, 2.0, 3.0].map(|i| c + Vec2::from_angle(spin - std::f32::consts::FRAC_PI_2 + i * std::f32::consts::FRAC_PI_2) * rr) };
        draw::poly(&pts(r + 6.0).map(|q| q + vec2(8.0, 18.0)), alpha(BLACK, 0.35 * al));
        draw::poly(&pts(r + 5.0), alpha(WHITE, 0.92 * al));
        draw::poly(&pts(r), alpha(PLATE, al));
        if let Some(t) = cover {
            // The cover fills the diamond (UVs from the square the diamond's corners sit on).
            let q = pts(r);
            let uv = [vec2(0.5, 0.0), vec2(1.0, 0.5), vec2(0.5, 1.0), vec2(0.0, 0.5)];
            let col = alpha(Color::new(0.82, 0.82, 0.86, 1.0), al);
            let dark = alpha(Color::new(0.35, 0.33, 0.4, 1.0), al);
            let cols = [col, col, dark, col];
            let vertices: Vec<Vertex> = (0..4).map(|i| Vertex::new(q[i].x, q[i].y, 0.0, uv[i].x, uv[i].y, cols[i])).collect();
            draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(t) });
        }
        if a > 0.01 {
            draw::outline(&pts(r + 5.0), 3.0, alpha(ctx.stage.accent, a * al), true);
        }
        let g = &ctx.gfx;
        let size = fit_size(g, F::Light, Item::Continue.label(), 46.0, r * 1.15);
        draw::text_stroke(g, F::Light, Item::Continue.label(), c.x, c.y + 26.0, size, 0.0, alpha(WHITE, al), alpha(BLACK, 0.45 * al), 2.0, Align::Center);
        if let Some(e) = e {
            let d = crate::chart::Difficulty::from_index(ctx.settings.last_difficulty.min(4));
            let line = crate::i18n::upper(&format!("{} · {}", e.meta.title, d.name()));
            let s = draw::fit(g, F::UiBold, &line, 13.0, 0.24, r * 1.0);
            draw::text_t(g, F::UiBold, &s, c.x, c.y + 66.0, 13.0, 0.24, alpha(WHITE, 0.8 * al), Align::Center);
        }
    }

    /// The newest song in the bottom-right corner, with a vertical NEW SONG tab.
    fn draw_newest(&mut self, ctx: &mut Ctx, e: &crate::song::SongEntry, vw: f32, vh: f32, k: f32) {
        if k <= 0.01 {
            return;
        }
        let cover = ctx.cover(e);
        let a = self.anim[idx(Item::NewSong)];
        let ek = ease_out_back(k);
        let tab_w = 54.0;
        let x_off = (1.0 - ek) * 300.0;
        let tab = Rect::new(vw - tab_w + x_off, vh - 270.0, tab_w, 270.0);
        draw_rectangle(tab.x, tab.y, tab.w, tab.h, alpha(PLATE, PLATE.a * clamp01(k * 2.0)));
        draw_rectangle(tab.x, tab.y, 3.0, tab.h, alpha(ctx.stage.accent, clamp01(k * 2.0)));
        let g = &ctx.gfx;
        draw::text_rot(g, F::UiBold, Item::NewSong.label(), tab.x + tab.w / 2.0, tab.y + tab.h / 2.0, 18.0, -std::f32::consts::FRAC_PI_2, alpha(WHITE, clamp01(k * 2.0)));
        let s = 196.0 * (1.0 + 0.03 * a);
        let r = Rect::new(tab.x - 22.0 - s, vh - 36.0 - s - 6.0 * a, s, s);
        self.hits.push((Item::NewSong, r));
        draw_rectangle(r.x + 6.0, r.y + 14.0, r.w, r.h, alpha(BLACK, 0.3 * k));
        draw_rectangle(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0, alpha(if a > 0.5 { ctx.stage.accent } else { WHITE }, clamp01(k * 2.0)));
        if let Some(t) = cover {
            draw_texture_ex(&t, r.x, r.y, alpha(WHITE, clamp01(k * 2.0)), DrawTextureParams { dest_size: Some(vec2(r.w, r.h)), ..Default::default() });
        }
        let title = draw::fit(g, F::UiBold, &crate::i18n::upper(&e.meta.title), 15.0, 0.12, s + 40.0);
        draw::text_t(g, F::UiBold, &title, r.x + r.w, r.y - 18.0, 15.0, 0.12, alpha(TEXT, 0.85 * clamp01(k * 2.0)), Align::Right);
    }

    pub fn chrome(&self) -> f32 {
        let out = self.exit.map(|(e, _)| clamp01(e / 0.2)).unwrap_or(0.0);
        clamp01(self.t / 0.35) * (1.0 - out)
    }

    pub fn leaving(&self) -> bool {
        self.exit.is_some()
    }

    pub fn back(&mut self, ctx: &mut Ctx) {
        self.set_more(ctx, false);
    }
}

fn friends_sub(ctx: &Ctx) -> String {
    use crate::online::Status;
    match ctx.account.status {
        Status::Online => {
            let n = ctx.online.social.friends.as_ref().map(|f| f.friends.iter().filter(|f| f.online).count()).unwrap_or(0);
            tn!("ui.home.online", n)
        }
        Status::Offline => t!("ui.home.offline").to_string(),
        _ => t!("ui.home.log_in").to_string(),
    }
}

/// The largest size up to `size` at which `s` fits `max_w`.
fn fit_size(g: &crate::gfx::Gfx, f: F, s: &str, size: f32, max_w: f32) -> f32 {
    let w = draw::measure(g, f, s, size, 0.0);
    if w <= max_w {
        size
    } else {
        (size * max_w / w).max(size * 0.5)
    }
}

/// The song art on a plate's right edge: the lower part of the cover, fading in from the left,
/// following the plate's slant.
fn plate_art(t: &Texture2D, x: f32, y: f32, w: f32, h: f32, a: f32) {
    let x0 = x + w * 0.56;
    let x1 = x + w;
    // UVs: a strip from the cover's lower middle, matching the area's aspect.
    let aspect = (x1 - x0) / h;
    // The cover's middle band (generated covers carry their title along the bottom).
    let vh = (1.0 / aspect).min(1.0) * 0.8;
    let (v0, v1) = (0.42 - vh / 2.0, 0.42 + vh / 2.0);
    let (u0, u1) = (0.05, 0.95);
    let clear = Color::new(1.0, 1.0, 1.0, 0.0);
    let full = Color::new(1.0, 1.0, 1.0, a);
    let pts = [vec2(x0 + SKEW * 0.5, y), vec2(x1, y), vec2(x1 - SKEW, y + h), vec2(x0 - SKEW * 0.5, y + h)];
    let uvs = [vec2(u0, v0), vec2(u1, v0), vec2(u1, v1), vec2(u0, v1)];
    let cols = [clear, full, full, clear];
    let vertices: Vec<Vertex> = (0..4).map(|i| Vertex::new(pts[i].x, pts[i].y, 0.0, uvs[i].x, uvs[i].y, cols[i])).collect();
    draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(t.clone()) });
}

/// A player song's cover for the PLAYER SONGS plate (the first in the listing with art).
fn player_art(ctx: &mut Ctx) -> Option<Texture2D> {
    let urls: Vec<String> = ctx.online.player.songs.iter().filter_map(|r| r.cover_url.clone()).take(3).collect();
    urls.iter().find_map(|u| ctx.online.images.get(u))
}

/// COMING SOON™: an amber tag hanging off a plate's top-right corner (right-aligned to `at`).
fn soon_badge(g: &crate::gfx::Gfx, at: Vec2, a: f32) {
    let label = t!("ui.home.coming_soon");
    let w = draw::measure(g, F::UiBold, label, 14.0, 0.18) + 40.0;
    let h = 30.0;
    let (x, y) = (at.x - w, at.y - h / 2.0);
    let sk = 10.0;
    let pts = [vec2(x + sk, y), vec2(x + w, y), vec2(x + w - sk, y + h), vec2(x, y + h)];
    draw::poly(&pts.map(|p| p + vec2(3.0, 5.0)), alpha(BLACK, 0.35 * a));
    draw::poly(&pts, alpha(hex(0xf0a640), a));
    draw::text_t(g, F::UiBold, label, x + w / 2.0, y + h / 2.0 + 1.0, 14.0, 0.18, alpha(BG0, a), Align::Center);
}
