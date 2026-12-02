//! The menus' shared frame (osu!lazer was the inspiration; the look is Toki's own): drifting
//! diamonds and sparkles behind every menu with mouse parallax, the orb (the logo's ball-O
//! pulsing to the music inside a ring of spectrum spokes), the top toolbar and the BACK tab.
//!
//! State that has to survive scene changes (smoothed mouse, toolbar hover) lives in
//! `Ctx::shell`; `tick` runs once a frame from the main loop.

use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::icons::{self, Icon};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
use std::f32::consts::TAU;

/// The 0.4.1 plate fill: a flat, slightly cool near-black.
pub const PLATE: Color = Color { r: 0.085, g: 0.08, b: 0.12, a: 0.93 };

/// A slanted plate's corners (`sk` = how far the top edge is pushed right).
pub fn slant(r: Rect, sk: f32) -> [Vec2; 4] {
    [vec2(r.x + sk, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w - sk, r.y + r.h), vec2(r.x, r.y + r.h)]
}

/// Below the top bar (virtual units).
pub const BAR_H: f32 = 100.0;

#[derive(Default)]
pub struct Shell {
    /// Mouse, eased (parallax follows it softly).
    mouse: Vec2,
    /// Toolbar item under the mouse (hover sound once per change) and its eased highlight.
    bar_hot: Option<usize>,
    bar_anim: [f32; 8],
    /// BACK tab hover.
    back_k: f32,
    /// The menu music is paused from the top bar.
    pub music_paused: bool,
    /// How far the level world sits to the right behind the menus (eased per screen).
    pub world_shift: f32,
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

/// Ease the level world toward `target` (each menu has its own, so the camera drifts between
/// them).
pub fn ease_world(ctx: &mut Ctx, target: f32) {
    let s = &mut ctx.shell;
    s.world_shift = if s.world_shift == 0.0 { target } else { damp(s.world_shift, target, 3.5, ctx.dt) };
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

// ------------------------------------------------------------------ top bar

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bar {
    Home,
    Prev,
    PlayPause,
    Next,
    Friends,
    Settings,
    Account,
}

/// Bar height and its distance from the top edge.
pub const BAR_Y: f32 = 22.0;
pub const BAR_ISLAND_H: f32 = 68.0;

/// A floating glass island: dark, two corners cut.
fn island(r: Rect, a: f32) {
    let c = 16.0;
    let pts = [vec2(r.x + c, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h - c), vec2(r.x + r.w - c, r.y + r.h), vec2(r.x, r.y + r.h), vec2(r.x, r.y + c)];
    draw::poly(&pts.map(|p| p + vec2(0.0, 10.0)), alpha(BLACK, 0.22 * a));
    draw::poly(&pts, alpha(Color::new(0.06, 0.055, 0.09, 1.0), 0.84 * a));
    draw::outline(&pts, 1.0, alpha(WHITE, 0.09 * a), true);
}

/// The top bar: three floating islands, each dropping in on its own (`vis` 0..1). Left: the
/// logo and where you are (`section`); middle: the menu music (cover, title, artist,
/// progress, previous / pause / next); right: friends, settings and you.
pub fn topbar(ctx: &mut Ctx, vis: f32, section: &str) -> Option<Bar> {
    if vis <= 0.0 {
        ctx.shell.bar_hot = None;
        return None;
    }
    let vw = ctx.gfx.vw;
    let acc = ctx.stage.accent;
    let drop = |i: usize| -> (f32, f32) {
        let k = clamp01(vis * 1.6 - i as f32 * 0.25);
        (-(1.0 - ease_out_back(k)) * 110.0, clamp01(k * 2.0))
    };
    let h = BAR_ISLAND_H;
    let mut items: Vec<(Bar, Rect)> = Vec::new();

    // ---- left: logo + section
    let (dy0, a0) = drop(0);
    let g = &ctx.gfx;
    let sec = crate::i18n::upper(section);
    let sw = draw::measure(g, F::UiBold, &sec, 14.0, 0.3);
    let left = Rect::new(40.0, BAR_Y + dy0, 26.0 + 34.0 + 16.0 + 92.0 + 26.0 + sw + 30.0, h);
    island(left, a0);
    items.push((Bar::Home, Rect::new(left.x, left.y, 160.0, h)));

    // ---- middle: the music
    let (dy1, a1) = drop(1);
    let mid = Rect::new(vw / 2.0 - 290.0, BAR_Y + dy1, 580.0, h);
    island(mid, a1);
    let has_song = ctx.music.song_id.is_some();
    let ctl_y = mid.y + h / 2.0;
    let ctl_x = mid.x + mid.w - 152.0;
    if has_song {
        items.push((Bar::Prev, Rect::new(ctl_x, ctl_y - 21.0, 42.0, 42.0)));
        items.push((Bar::PlayPause, Rect::new(ctl_x + 48.0, ctl_y - 21.0, 42.0, 42.0)));
        items.push((Bar::Next, Rect::new(ctl_x + 96.0, ctl_y - 21.0, 42.0, 42.0)));
    }

    // ---- right: friends, settings, you
    let (dy2, a2) = drop(2);
    let (name, status) = account_name(ctx);
    let g = &ctx.gfx;
    let n = draw::fit(g, F::UiBold, &name, 18.0, 0.06, 200.0);
    let nw = draw::measure(g, F::UiBold, &n, 18.0, 0.06).max(draw::measure(g, F::UiBold, status.0, 12.0, 0.2));
    let rw = 18.0 + 44.0 * 2.0 + 22.0 + nw + 14.0 + 56.0 + 12.0;
    let right = Rect::new(vw - 40.0 - rw, BAR_Y + dy2, rw, h);
    island(right, a2);
    let cy = right.y + h / 2.0;
    items.push((Bar::Friends, Rect::new(right.x + 14.0, cy - 22.0, 44.0, 44.0)));
    items.push((Bar::Settings, Rect::new(right.x + 60.0, cy - 22.0, 44.0, 44.0)));
    items.push((Bar::Account, Rect::new(right.x + 114.0, right.y, right.w - 114.0, h)));

    // ---- hover / click
    let m = ctx.ui.mouse;
    let hot = if vis > 0.95 { items.iter().position(|(_, r)| r.contains(m)) } else { None };
    if hot != ctx.shell.bar_hot {
        if let (Some(i), true) = (hot, ctx.ui.mouse_moved) {
            ctx.hover_sfx(i);
        }
        ctx.shell.bar_hot = hot;
    }
    for (i, a) in ctx.shell.bar_anim.iter_mut().enumerate() {
        *a = damp(*a, if hot == Some(i) { 1.0 } else { 0.0 }, 18.0, ctx.dt);
    }
    let mut out = None;
    if let Some(i) = hot {
        if ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            ctx.play(Sfx::UiSelect);
            out = Some(items[i].0);
        }
    }
    let anims = ctx.shell.bar_anim;
    let hk = |kind: Bar| -> f32 { items.iter().position(|(b, _)| *b == kind).map(|i| anims[i.min(7)]).unwrap_or(0.0) };

    // ---- draw: left
    let g = &ctx.gfx;
    let lc = vec2(left.x + 26.0 + 17.0, left.y + h / 2.0);
    let hh = hk(Bar::Home);
    crate::logo::orb_ring(g, lc, 17.0 * (1.0 + 0.08 * hh), ctx.time * 0.2, a0);
    circle(lc, 6.5, alpha(WHITE, a0));
    draw::text_t(g, F::UiBold, "TOKI", lc.x + 30.0, lc.y, 25.0, 0.34, alpha(mix(TEXT, WHITE, hh), a0), Align::Left);
    let sx = lc.x + 30.0 + 92.0 + 8.0;
    draw_line(sx, lc.y - 15.0, sx, lc.y + 15.0, 1.0, alpha(WHITE, 0.14 * a0));
    draw::text_t(g, F::UiBold, &sec, sx + 18.0, lc.y, 14.0, 0.3, alpha(TEXT_DIM, a0), Align::Left);

    // ---- draw: middle
    if has_song {
        let id = ctx.music.song_id.clone().unwrap_or_default();
        let cover = ctx.lib.find(&id).cloned().and_then(|e| ctx.cover(&e));
        let g = &ctx.gfx;
        let dc = vec2(mid.x + 14.0 + 24.0, mid.y + h / 2.0);
        draw::diamond(dc, 27.0, alpha(WHITE, 0.85 * a1));
        if let Some(t) = cover {
            diamond_tex(&t, dc, 25.0, a1);
        }
        let tx = dc.x + 40.0;
        let max_w = ctl_x - tx - 16.0;
        let t = draw::fit(g, F::UiBold, &crate::i18n::upper(&ctx.music.title), 18.0, 0.08, max_w);
        draw::text_t(g, F::UiBold, &t, tx, mid.y + 25.0, 18.0, 0.08, alpha(TEXT, a1), Align::Left);
        let ar = draw::fit(g, F::Ui, &ctx.music.artist, 15.0, 0.02, max_w);
        draw::text_t(g, F::Ui, &ar, tx, mid.y + 46.0, 15.0, 0.02, alpha(TEXT_DIM, a1), Align::Left);
        // Where the loop is now (the music's own clock, so it wraps when the loop does).
        let (s0, s1) = ctx.music.span;
        let p = ctx.audio.music_time().map(|t| (((t + ctx.music.time_base) - s0) / (s1 - s0).max(0.1)).clamp(0.0, 1.0) as f32).unwrap_or(0.0);
        let (px0, px1, py) = (tx, ctl_x - 18.0, mid.y + h - 9.0);
        draw_rectangle(px0, py, px1 - px0, 3.0, alpha(WHITE, 0.1 * a1));
        draw_rectangle(px0, py, (px1 - px0) * p, 3.0, alpha(acc, a1));
        let paused = ctx.shell.music_paused;
        for (kind, icon) in [(Bar::Prev, Icon::Prev), (Bar::PlayPause, if paused { Icon::Play } else { Icon::Pause }), (Bar::Next, Icon::Next)] {
            let Some((_, r)) = items.iter().find(|(b, _)| *b == kind) else { continue };
            let k = hk(kind);
            let c = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
            if kind == Bar::PlayPause {
                rrect(*r, 10.0, alpha(mix(acc, WHITE, 0.15 * k), a1));
                icons::draw(icon, c, 20.0, alpha(BG0, a1));
            } else {
                if k > 0.01 {
                    rrect(*r, 10.0, alpha(WHITE, 0.08 * k * a1));
                }
                icons::draw(icon, c, 20.0, alpha(mix(TEXT_DIM, WHITE, k), a1));
            }
        }
    }

    // ---- draw: right
    let g = &ctx.gfx;
    for (kind, icon) in [(Bar::Friends, Icon::User), (Bar::Settings, Icon::Gear)] {
        let Some((_, r)) = items.iter().find(|(b, _)| *b == kind) else { continue };
        let k = hk(kind);
        if k > 0.01 {
            rrect(*r, 10.0, alpha(WHITE, 0.08 * k * a2));
        }
        let c = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
        icons::draw(icon, c, 24.0, alpha(mix(TEXT_DIM, WHITE, k), a2));
        if kind == Bar::Friends {
            if let Some(n) = friends_online(ctx).filter(|n| *n > 0) {
                let bc = c + vec2(13.0, -12.0);
                rrect(Rect::new(bc.x - 10.0, bc.y - 10.0, 20.0, 20.0), 10.0, alpha(hex(0x2a9d93), a2));
                draw::text_t(g, F::UiBold, &n.to_string(), bc.x, bc.y, 12.0, 0.0, alpha(WHITE, a2), Align::Center);
            }
        }
    }
    let sep = right.x + 112.0;
    draw_line(sep, cy - 17.0, sep, cy + 17.0, 1.0, alpha(WHITE, 0.14 * a2));
    let ka = hk(Bar::Account);
    let ax = right.x + right.w - 12.0 - 28.0;
    let nx = ax - 40.0;
    draw::text_t(g, F::UiBold, &n, nx, cy - 9.0, 18.0, 0.06, alpha(mix(TEXT, WHITE, ka), a2), Align::Right);
    draw::text_t(g, F::UiBold, status.0, nx, cy + 13.0, 12.0, 0.2, alpha(status.1, a2), Align::Right);
    // The avatar: a diamond with your initial, rimmed in the song's colour.
    let av = vec2(ax, cy);
    draw::diamond(av, 27.0 + 2.0 * ka, alpha(acc, a2));
    draw::diamond(av, 24.0, alpha(Color::new(0.12, 0.11, 0.17, 1.0), a2));
    let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    draw::text_t(g, F::UiBold, &initial, av.x, av.y + 1.0, 18.0, 0.0, alpha(WHITE, a2), Align::Center);

    // ---- tooltip under the hovered button
    if let Some(i) = hot {
        let (kind, r) = items[i];
        let tip = match kind {
            Bar::Home => t!("ui.bar.home"),
            Bar::Prev => t!("ui.bar.prev"),
            Bar::PlayPause => t!("ui.bar.pause"),
            Bar::Next => t!("ui.bar.next"),
            Bar::Friends => t!("ui.bar.friends"),
            Bar::Settings => t!("ui.bar.settings"),
            Bar::Account if matches!(ctx.account.status, crate::online::Status::Online | crate::online::Status::Offline) => t!("ui.bar.account"),
            Bar::Account => t!("ui.bar.log_in"),
        };
        let k = ctx.shell.bar_anim[i.min(7)];
        let g = &ctx.gfx;
        let tw = draw::measure(g, F::UiBold, tip, 13.0, 0.12) + 22.0;
        let tx = (r.x + r.w / 2.0 - tw / 2.0).clamp(8.0, vw - tw - 8.0);
        let ty = BAR_Y + h + 12.0 - (1.0 - k) * 6.0;
        rrect(Rect::new(tx, ty, tw, 26.0), 6.0, alpha(Color::new(0.06, 0.055, 0.09, 1.0), 0.95 * k));
        draw::text_t(g, F::UiBold, tip, tx + tw / 2.0, ty + 13.0, 13.0, 0.12, alpha(TEXT, k), Align::Center);
    }
    out
}

/// A texture clipped to a diamond (its corners on the square's edge midpoints).
pub fn diamond_tex(t: &Texture2D, c: Vec2, r: f32, a: f32) {
    use macroquad::models::{draw_mesh, Mesh, Vertex};
    let q = [vec2(c.x, c.y - r), vec2(c.x + r, c.y), vec2(c.x, c.y + r), vec2(c.x - r, c.y)];
    let uv = [vec2(0.5, 0.0), vec2(1.0, 0.5), vec2(0.5, 1.0), vec2(0.0, 0.5)];
    let col = alpha(WHITE, a);
    let vertices: Vec<Vertex> = (0..4).map(|i| Vertex::new(q[i].x, q[i].y, 0.0, uv[i].x, uv[i].y, col)).collect();
    draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(t.clone()) });
}

fn friends_online(ctx: &Ctx) -> Option<usize> {
    ctx.online.social.friends.as_ref().map(|f| f.friends.iter().filter(|f| f.online).count())
}

/// Your name and status line (label, colour).
fn account_name(ctx: &Ctx) -> (String, (&'static str, Color)) {
    use crate::online::Status;
    match ctx.account.status {
        Status::Online => (ctx.account.user.as_ref().map(|u| u.username.clone()).unwrap_or_default(), (t!("ui.bar.online"), hex(0x3fbf8f))),
        Status::Offline => (ctx.settings.account_name.clone().unwrap_or_default(), (t!("ui.bar.offline"), AMBER)),
        _ => (t!("ui.bar.guest").to_string(), (t!("ui.bar.not_logged_in"), TEXT_DIM)),
    }
}

/// Pause / resume the menu music.
pub fn toggle_music(ctx: &mut Ctx) {
    ctx.shell.music_paused = !ctx.shell.music_paused;
    ctx.audio.pause_music(ctx.shell.music_paused);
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
    // Skipping plays the next one (a paused player starts again).
    ctx.shell.music_paused = false;
    ctx.audio.pause_music(false);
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
