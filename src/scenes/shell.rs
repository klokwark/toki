//! The menus' shared frame (osu!lazer was the inspiration; the look is Toki's own): drifting
//! diamonds and sparkles behind every menu with mouse parallax, the orb (the logo's ball-O
//! pulsing to the music inside a ring of spectrum spokes), the top toolbar and the BACK tab.
//!
//! State that has to survive scene changes (smoothed mouse, toolbar hover) lives in
//! `Ctx::shell`; `tick` runs once a frame from the main loop.

use crate::analysis::BANDS;
use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::icons::{self, Icon};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
use std::f32::consts::TAU;

/// Toolbar height (virtual units).
pub const BAR_H: f32 = 60.0;

#[derive(Default)]
pub struct Shell {
    /// Mouse, eased (parallax follows it softly).
    mouse: Vec2,
    /// Toolbar item under the mouse (hover sound once per change) and its eased highlight.
    bar_hot: Option<usize>,
    bar_anim: [f32; 8],
    /// BACK tab hover.
    back_k: f32,
    back_hot: bool,
}

pub fn tick(ctx: &mut Ctx) {
    let (m, dt) = (ctx.ui.mouse, ctx.dt);
    let s = &mut ctx.shell;
    if s.mouse == Vec2::ZERO {
        s.mouse = m;
    }
    s.mouse = vec2(damp(s.mouse.x, m.x, 4.0, dt), damp(s.mouse.y, m.y, 4.0, dt));
}

/// How far a layer at `depth` (0 = far away and fixed, 1 = close) shifts with the mouse.
pub fn parallax(ctx: &Ctx, depth: f32) -> Vec2 {
    let g = &ctx.gfx;
    (ctx.shell.mouse - vec2(g.vw / 2.0, g.vh / 2.0)) * (-0.028 * depth)
}

// ------------------------------------------------------------------ decorations

/// Diamonds and four-point sparkles rising slowly behind the menus, nearer ones bigger,
/// faster and brighter, all breathing with the beat. Stateless (a function of time), so it
/// carries on seamlessly from one screen to the next.
pub fn decor(ctx: &Ctx, amount: f32) {
    if amount <= 0.0 {
        return;
    }
    let g = &ctx.gfx;
    let (w, h) = (g.vw, g.vh);
    let beat = ctx.beat();
    let (acc, acc2) = (ctx.stage.accent, ctx.stage.accent2);
    let t = ctx.time;
    g.additive(true);
    for i in 0..54u64 {
        let depth = 0.2 + hash01(i, 1) * 0.8;
        let size = 4.0 + 26.0 * depth * depth;
        let speed = 8.0 + 30.0 * depth;
        let span = h + 160.0;
        let y = h + 80.0 - (hash01(i, 2) * span + t * speed).rem_euclid(span);
        let sway = (t * 0.25 + hash01(i, 4) * TAU).sin() * 22.0 * depth;
        let x = hash01(i, 3) * (w + 240.0) - 120.0 + sway;
        let p = vec2(x, y) + parallax(ctx, depth * 1.4);
        let edge = clamp01((y + 40.0) / 220.0) * clamp01((h + 60.0 - y) / 240.0);
        let a = (0.07 + 0.2 * depth) * amount * edge * (1.0 + beat.pulse * 0.7 * depth);
        if a <= 0.003 {
            continue;
        }
        let col = if hash01(i, 5) < 0.55 { acc } else { acc2 };
        let s = size * (1.0 + beat.pulse * 0.1 * depth);
        match (hash01(i, 6) * 10.0) as u32 {
            0..=5 => draw::diamond_line(p, s, 1.2 + depth * 1.4, alpha(col, a)),
            6 | 7 => draw::diamond(p, s * 0.55, alpha(col, a * 0.7)),
            _ => draw::sparkle(p, s * 0.7, t * 0.5 + i as f32, alpha(brighten(col, 0.5), a * 1.3)),
        }
    }
    g.additive(false);
}

// ------------------------------------------------------------------ the orb

/// The main menu's centrepiece: the logo's ball-O ring around a white ball, both pulsing to
/// the beat, inside a slowly turning ring of spectrum spokes. `hover` 0..1, `a` opacity.
pub fn orb(ctx: &Ctx, c: Vec2, r: f32, hover: f32, a: f32) {
    if a <= 0.0 || r <= 1.0 {
        return;
    }
    let g = &ctx.gfx;
    let beat = ctx.beat();
    let acc = ctx.stage.accent;
    let r = r * (1.0 + beat.pulse * 0.04 + hover * 0.06);
    let sp = &ctx.music.spectrum;
    g.additive(true);
    draw::glow_raw(g, c, r * 2.6, alpha(acc, (0.2 + 0.2 * beat.pulse + 0.1 * hover) * a));
    // Spectrum spokes: the low half of the spectrum mirrored around the circle, so the bass
    // sits left and right and the whole ring stays symmetrical.
    let spokes = 120;
    let rot = ctx.time * 0.1;
    let half = BANDS * 3 / 4;
    for i in 0..spokes {
        let k = i % (half * 2);
        let b = if k < half { k } else { half * 2 - 1 - k };
        let v = sp[b].clamp(0.0, 1.0).powf(0.8);
        let ang = rot + i as f32 / spokes as f32 * TAU;
        let d = vec2(ang.cos(), ang.sin());
        let r0 = r * 1.06;
        let len = r * (0.03 + v * 0.42);
        let (p0, p1) = (c + d * r0, c + d * (r0 + len));
        draw_line(p0.x, p0.y, p1.x, p1.y, (r * 0.03).max(2.0), alpha(mix(acc, WHITE, 0.3 + 0.4 * v), (0.25 + 0.6 * v) * a));
    }
    g.additive(false);
    // A dark disc so the ring reads over anything behind it.
    circle(c, r * 0.99, alpha(BG0, 0.8 * a));
    crate::logo::orb_ring(g, c, r, ctx.time * 0.2, a);
    // The ball: a white core that kicks with the beat.
    let br = r * 0.34 * (1.0 + beat.pulse * 0.14);
    g.additive(true);
    draw::glow_raw(g, c, br * 3.2, alpha(WHITE, (0.18 + 0.25 * beat.pulse) * a));
    g.additive(false);
    circle(c, br, alpha(WHITE, a));
    circle(c + vec2(-br * 0.22, -br * 0.24), br * 0.42, alpha(mix(WHITE, acc, 0.12), 0.35 * a));
}

// ------------------------------------------------------------------ toolbar

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bar {
    Home,
    Settings,
    Prev,
    Next,
    Friends,
    Account,
}

/// The top toolbar: HOME and SETTINGS on the left, the song that's playing (with previous /
/// next), FRIENDS and you on the right. `vis` 0..1 slides it in from the top.
pub fn toolbar(ctx: &mut Ctx, vis: f32) -> Option<Bar> {
    if vis <= 0.0 {
        ctx.shell.bar_hot = None;
        return None;
    }
    let (vw, acc) = (ctx.gfx.vw, ctx.stage.accent);
    let y0 = -BAR_H * (1.0 - ease_out_cubic(vis));
    let bar = Rect::new(0.0, y0, vw, BAR_H);
    draw_rectangle(bar.x, bar.y, bar.w, bar.h, alpha(BG0, 0.86));
    draw::quad(
        [vec2(0.0, y0 + BAR_H), vec2(vw, y0 + BAR_H), vec2(vw, y0 + BAR_H + 14.0), vec2(0.0, y0 + BAR_H + 14.0)],
        [alpha(BG0, 0.5), alpha(BG0, 0.5), alpha(BG0, 0.0), alpha(BG0, 0.0)],
    );
    draw::quad(
        [vec2(0.0, y0 + BAR_H - 1.5), vec2(vw * 0.5, y0 + BAR_H - 1.5), vec2(vw * 0.5, y0 + BAR_H), vec2(0.0, y0 + BAR_H)],
        [alpha(acc, 0.9), alpha(acc, 0.0), alpha(acc, 0.0), alpha(acc, 0.9)],
    );

    // ---- items: (kind, rect)
    let s = BAR_H;
    let mut items: Vec<(Bar, Rect)> = vec![(Bar::Home, Rect::new(0.0, y0, s, s)), (Bar::Settings, Rect::new(s, y0, s, s))];
    // Now playing, after the two buttons.
    let np_x = s * 2.0 + 18.0;
    let has_song = ctx.music.song_id.is_some();
    let np_w = if has_song { now_playing_width(ctx) } else { 0.0 };
    if has_song {
        items.push((Bar::Prev, Rect::new(np_x + np_w + 8.0, y0 + 10.0, 40.0, 40.0)));
        items.push((Bar::Next, Rect::new(np_x + np_w + 50.0, y0 + 10.0, 40.0, 40.0)));
    }
    // Right side: you, then friends to your left.
    let acc_w = account_width(ctx);
    let ax = vw - acc_w;
    items.push((Bar::Account, Rect::new(ax, y0, acc_w, s)));
    let fw = friends_width(ctx);
    items.push((Bar::Friends, Rect::new(ax - fw, y0, fw, s)));

    // ---- hover / click
    let m = ctx.ui.mouse;
    let hot = if vis > 0.9 { items.iter().position(|(_, r)| r.contains(m)) } else { None };
    if hot != ctx.shell.bar_hot {
        if let (Some(i), true) = (hot, ctx.ui.mouse_moved) {
            ctx.hover_sfx(i);
        }
        ctx.shell.bar_hot = hot;
    }
    for (i, a) in ctx.shell.bar_anim.iter_mut().enumerate() {
        *a = damp(*a, if hot == Some(i) { 1.0 } else { 0.0 }, 16.0, ctx.dt);
    }
    let mut out = None;
    if let Some(i) = hot {
        if ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            ctx.play(Sfx::UiSelect);
            out = Some(items[i].0);
        }
    }

    // ---- draw
    for (i, (kind, r)) in items.iter().enumerate() {
        let k = ctx.shell.bar_anim[i];
        if k > 0.01 && !matches!(kind, Bar::Prev | Bar::Next) {
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(acc, 0.14 * k));
            draw_rectangle(r.x, r.y + r.h - 3.0, r.w, 3.0, alpha(acc, k));
        }
        let col = mix(TEXT_DIM, WHITE, k);
        let c = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
        match kind {
            Bar::Home => {
                crate::logo::orb_ring(&ctx.gfx, c, 15.0 + 1.5 * k, ctx.time * 0.2, 0.9 + 0.1 * k);
                circle(c, 5.0, WHITE);
            }
            Bar::Settings => icons::draw(Icon::Gear, c, 24.0, col),
            Bar::Prev | Bar::Next => {
                if k > 0.01 {
                    circle(c, 18.0, alpha(acc, 0.2 * k));
                }
                icons::draw(if *kind == Bar::Prev { Icon::Prev } else { Icon::Next }, c, 18.0, col);
            }
            Bar::Friends => draw_friends(ctx, *r, col),
            Bar::Account => draw_account(ctx, *r, col),
        }
    }
    if has_song {
        draw_now_playing(ctx, np_x, y0 + BAR_H / 2.0, np_w);
    }
    // Tooltip under the hovered item.
    if let Some(i) = hot {
        let (kind, r) = items[i];
        let tip = match kind {
            Bar::Home => t!("ui.bar.home"),
            Bar::Settings => t!("ui.bar.settings"),
            Bar::Prev => t!("ui.bar.prev"),
            Bar::Next => t!("ui.bar.next"),
            Bar::Friends => t!("ui.bar.friends"),
            Bar::Account => t!("ui.bar.account"),
        };
        let g = &ctx.gfx;
        let tw = draw::measure(g, F::UiBold, tip, 13.0, 0.12) + 22.0;
        let tx = (r.x + r.w / 2.0 - tw / 2.0).clamp(8.0, vw - tw - 8.0);
        let k = ctx.shell.bar_anim[i];
        let ty = y0 + BAR_H + 10.0 + (1.0 - k) * -6.0;
        draw::chamfer(Rect::new(tx, ty, tw, 26.0), 5.0, alpha(BG0, 0.94 * k));
        draw::text_t(g, F::UiBold, tip, tx + tw / 2.0, ty + 13.0, 13.0, 0.12, alpha(TEXT, k), Align::Center);
    }
    out
}

fn now_playing_width(ctx: &Ctx) -> f32 {
    let g = &ctx.gfx;
    let t = crate::i18n::upper(&ctx.music.title);
    let tw = draw::measure(g, F::UiBold, &t, 15.0, 0.06).min(320.0);
    let aw = draw::measure(g, F::UiSemi, &ctx.music.artist, 13.0, 0.04).min(320.0);
    44.0 + 12.0 + tw.max(aw) + 8.0
}

fn draw_now_playing(ctx: &mut Ctx, x: f32, cy: f32, w: f32) {
    let Some(id) = ctx.music.song_id.clone() else {
        return;
    };
    let cover = ctx.lib.find(&id).cloned().and_then(|e| ctx.cover(&e));
    let g = &ctx.gfx;
    let beat = ctx.beat();
    let acc = ctx.stage.accent;
    let cs = 40.0 * (1.0 + beat.pulse * 0.04);
    if let Some(c) = cover {
        draw_texture_ex(&c, x + 22.0 - cs / 2.0, cy - cs / 2.0, WHITE, DrawTextureParams { dest_size: Some(vec2(cs, cs)), ..Default::default() });
    } else {
        draw::diamond(vec2(x + 22.0, cy), 16.0, acc);
    }
    let tx = x + 56.0;
    let t = draw::fit(g, F::UiBold, &crate::i18n::upper(&ctx.music.title), 15.0, 0.06, 320.0);
    draw::text_t(g, F::UiBold, &t, tx, cy - 8.0, 15.0, 0.06, TEXT, Align::Left);
    let a = draw::fit(g, F::UiSemi, &ctx.music.artist, 13.0, 0.04, 320.0);
    draw::text_t(g, F::UiSemi, &a, tx, cy + 11.0, 13.0, 0.04, TEXT_DIM, Align::Left);
    // A thin live spectrum under the block.
    let n = 24;
    let bw = (w - 56.0) / n as f32;
    for i in 0..n {
        let v = ctx.music.spectrum[(i * BANDS / n).min(BANDS - 1)].clamp(0.0, 1.0);
        let h = 2.0 + v * 6.0;
        draw_rectangle(tx + i as f32 * bw, cy + BAR_H / 2.0 - h - 2.0, (bw - 2.0).max(1.0), h, alpha(acc, 0.25 + 0.5 * v));
    }
}

fn friends_online(ctx: &Ctx) -> Option<usize> {
    ctx.online.social.friends.as_ref().map(|f| f.friends.iter().filter(|f| f.online).count())
}

fn friends_width(ctx: &Ctx) -> f32 {
    match friends_online(ctx) {
        Some(n) if n > 0 => 60.0 + draw::measure(&ctx.gfx, F::UiBold, &n.to_string(), 14.0, 0.0) + 8.0,
        _ => 60.0,
    }
}

fn draw_friends(ctx: &Ctx, r: Rect, col: Color) {
    let n = friends_online(ctx).unwrap_or(0);
    let cx = r.x + 30.0;
    let cy = r.y + r.h / 2.0;
    icons::draw(Icon::User, vec2(cx - 4.0, cy), 22.0, col);
    icons::draw(Icon::User, vec2(cx + 7.0, cy - 3.0), 16.0, alpha(col, 0.6));
    if n > 0 {
        circle(vec2(cx + 12.0, cy + 10.0), 4.0, MINT);
        draw::text_t(&ctx.gfx, F::UiBold, &n.to_string(), cx + 24.0, cy, 14.0, 0.0, MINT, Align::Left);
    }
}

fn account_name(ctx: &Ctx) -> (String, bool) {
    use crate::online::Status;
    match ctx.account.status {
        Status::Online => (ctx.account.user.as_ref().map(|u| u.username.clone()).unwrap_or_default(), false),
        Status::Offline => (ctx.settings.account_name.clone().unwrap_or_default(), true),
        _ => (t!("ui.bar.guest").to_string(), false),
    }
}

fn account_width(ctx: &Ctx) -> f32 {
    let (name, _) = account_name(ctx);
    let n = draw::fit(&ctx.gfx, F::UiBold, &name, 15.0, 0.04, 220.0);
    20.0 + 36.0 + 12.0 + draw::measure(&ctx.gfx, F::UiBold, &n, 15.0, 0.04) + 22.0
}

fn draw_account(ctx: &Ctx, r: Rect, col: Color) {
    let g = &ctx.gfx;
    let (name, offline) = account_name(ctx);
    let n = draw::fit(g, F::UiBold, &name, 15.0, 0.04, 220.0);
    let c = vec2(r.x + 20.0 + 18.0, r.y + r.h / 2.0);
    let acc = ctx.stage.accent;
    circle(c, 18.0, mix(BG1, acc, 0.35));
    let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    draw::text_t(g, F::HeroB, &initial, c.x, c.y + 1.0, 18.0, 0.0, WHITE, Align::Center);
    circle(c + vec2(13.0, 13.0), 5.0, if offline { AMBER } else { MINT });
    draw::text_t(g, F::UiBold, &n, c.x + 30.0, c.y, 15.0, 0.04, col, Align::Left);
}

/// Previous / next song in the library for the menu music.
pub fn skip_song(ctx: &mut Ctx, dir: i32) {
    let n = ctx.lib.songs.len();
    if n == 0 {
        return;
    }
    let cur = ctx.music.song_id.as_ref().and_then(|id| ctx.lib.songs.iter().position(|e| &e.id == id)).unwrap_or(0);
    let i = (cur as i32 + dir).rem_euclid(n as i32) as usize;
    let e = ctx.lib.songs[i].clone();
    ctx.preview(&e);
}

// ------------------------------------------------------------------ BACK

/// The BACK tab in the bottom-left corner (slides in with `vis`). True when clicked; Esc
/// stays with each screen.
pub fn back_button(ctx: &mut Ctx, vis: f32) -> bool {
    if vis <= 0.0 {
        return false;
    }
    let (vh, acc) = (ctx.gfx.vh, ctx.stage.accent);
    let k0 = ease_out_cubic(vis);
    let h = 64.0;
    let label = t!("ui.back");
    let lw = draw::measure(&ctx.gfx, F::Hero, label, 22.0, 0.04);
    let base_w = 72.0 + lw + 34.0;
    let hit = Rect::new(0.0, vh - h, base_w + 30.0, h);
    let hot = vis > 0.9 && hit.contains(ctx.ui.mouse);
    if hot && !ctx.shell.back_hot && ctx.ui.mouse_moved {
        ctx.hover_sfx(0);
    }
    ctx.shell.back_hot = hot;
    ctx.shell.back_k = damp(ctx.shell.back_k, if hot { 1.0 } else { 0.0 }, 16.0, ctx.dt);
    let k = ctx.shell.back_k;
    let w = (base_w + 26.0 * k) * k0;
    let sk = 18.0;
    let x0 = -sk;
    let r = Rect::new(x0, vh - h, w + sk, h);
    draw::skew_grad(r, sk, mix(scale_rgb(acc, 0.35), acc, k * 0.8), alpha(mix(scale_rgb(acc, 0.25), acc, k * 0.5), 0.92));
    draw::hatch(r, 10.0, 1.0, alpha(WHITE, 0.04 + 0.04 * k));
    let a = clamp01(vis * 2.0 - 1.0);
    let cy = vh - h / 2.0;
    let ix = 34.0 + (1.0 - k0) * -40.0 - 6.0 * k;
    icons::draw(Icon::Left, vec2(ix, cy), 22.0, alpha(WHITE, a));
    draw::text_t(&ctx.gfx, F::Hero, label, ix + 26.0, cy + 1.0, 22.0, 0.04, alpha(WHITE, a), Align::Left);
    if hot && ctx.ui.pressed && !ctx.ui.consumed {
        ctx.ui.consumed = true;
        ctx.play(Sfx::UiBack);
        return true;
    }
    false
}

/// A smooth filled circle (macroquad's own has only 20 sides).
pub fn circle(c: Vec2, r: f32, col: Color) {
    if r > 0.0 && col.a > 0.002 {
        draw_poly(c.x, c.y, (r * 0.8).clamp(24.0, 96.0) as u8, r, 0.0, col);
    }
}

/// A filled rounded rectangle.
pub fn rrect(r: Rect, rad: f32, col: Color) {
    if col.a <= 0.002 || r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let rad = rad.min(r.w / 2.0).min(r.h / 2.0);
    draw_rectangle(r.x + rad, r.y, r.w - rad * 2.0, r.h, col);
    draw_rectangle(r.x, r.y + rad, rad, r.h - rad * 2.0, col);
    draw_rectangle(r.x + r.w - rad, r.y + rad, rad, r.h - rad * 2.0, col);
    for (cx, cy, a0) in [(r.x + rad, r.y + rad, 180.0f32), (r.x + r.w - rad, r.y + rad, 270.0), (r.x + r.w - rad, r.y + r.h - rad, 0.0), (r.x + rad, r.y + r.h - rad, 90.0)] {
        // Quarter discs as fans (no overdraw, so translucent fills stay even).
        let n = 10;
        let mut v = vec![macroquad::models::Vertex::new(cx, cy, 0.0, 0.0, 0.0, col)];
        for i in 0..=n {
            let a = (a0 + 90.0 * i as f32 / n as f32).to_radians();
            v.push(macroquad::models::Vertex::new(cx + a.cos() * rad, cy + a.sin() * rad, 0.0, 0.0, 0.0, col));
        }
        let idx: Vec<u16> = (1..=n as u16).flat_map(|i| [0, i, i + 1]).collect();
        macroquad::models::draw_mesh(&macroquad::models::Mesh { vertices: v, indices: idx, texture: None });
    }
}

/// A soft drop shadow under a rounded card.
pub fn shadow(r: Rect, rad: f32, a: f32) {
    for (grow, al) in [(14.0f32, 0.06f32), (8.0, 0.1), (3.0, 0.16)] {
        rrect(Rect::new(r.x - grow, r.y - grow + 8.0, r.w + grow * 2.0, r.h + grow * 2.0), rad + grow, alpha(BLACK, al * a));
    }
}
