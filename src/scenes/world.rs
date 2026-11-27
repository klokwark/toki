//! The menus' live backdrop: the level world of the song the menu music plays (the game's own
//! renderer in its menu mode: no balls, no paddle), following the music, drawn to the right of
//! the menu with a soft parallax that follows the mouse. The song loads in the background; until
//! it's ready (or when it can't load) the plain menu stage shows, and the world fades in.
//!
//! It lives in `Ctx::menu_world`, so going from one menu to the next keeps it running.

use super::game::Game;
use crate::app::Ctx;
use crate::song::LoadHandle;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

#[derive(Default)]
pub struct MenuWorld {
    /// The song shown (or loading).
    id: Option<String>,
    loading: Option<LoadHandle>,
    game: Option<Game>,
    tex: Option<Texture2D>,
    /// Fade-in once the world is ready.
    k: f32,
}

/// Run the world one frame (call from a menu's `update`).
pub fn tick(ctx: &mut Ctx) {
    let mut w = ctx.menu_world.take().unwrap_or_default();
    w.tick(ctx);
    ctx.menu_world = Some(w);
}

/// Render this frame's world offscreen (call from a menu's `draw_bg`).
pub fn render(ctx: &mut Ctx) {
    let Some(mut w) = ctx.menu_world.take() else {
        return;
    };
    if let Some(g) = &mut w.game {
        let (fw, fh) = (ctx.gfx.fb_w, ctx.gfx.fb_h);
        // Under the veil a little softness doesn't show; cap the cost on big screens.
        let k = (1600.0 / fw).min(900.0 / fh).min(1.0);
        w.tex = g.studio_render(ctx, ((fw * k) as u32, (fh * k) as u32));
    }
    ctx.menu_world = Some(w);
}

/// How far the world has faded in (0 = not ready: draw the plain stage instead).
pub fn ready(ctx: &Ctx) -> f32 {
    ctx.menu_world.as_ref().filter(|w| w.tex.is_some()).map(|w| w.k).unwrap_or(0.0)
}

/// Draw the world, pushed `shift` (0..1 of the width) to the right, with parallax; then the
/// dark veil that keeps the menu side readable. Call first thing in the UI pass.
pub fn draw(ctx: &Ctx, shift: f32) {
    let g = &ctx.gfx;
    let (vw, vh) = (g.vw, g.vh);
    if let Some(w) = &ctx.menu_world {
        if let (Some(t), true) = (&w.tex, w.k > 0.0) {
            let p = super::shell::parallax(ctx, 1.6);
            let sc = 1.16;
            let (dw, dh) = (vw * sc, vh * sc);
            let x = (vw - dw) / 2.0 + vw * shift + p.x;
            let y = (vh - dh) / 2.0 + p.y * 0.6;
            draw_texture_ex(t, x, y, alpha(WHITE, w.k), DrawTextureParams { dest_size: Some(vec2(dw, dh)), ..Default::default() });
        }
    }
    veil(vw, vh);
}

/// The world centred (`shift` 0) under an even dark veil `dim` (song select: panels on both
/// sides).
pub fn draw_dim(ctx: &Ctx, shift: f32, dim: f32) {
    let g = &ctx.gfx;
    let (vw, vh) = (g.vw, g.vh);
    if let Some(w) = &ctx.menu_world {
        if let (Some(t), true) = (&w.tex, w.k > 0.0) {
            let p = super::shell::parallax(ctx, 1.2);
            let sc = 1.12;
            let (dw, dh) = (vw * sc, vh * sc);
            draw_texture_ex(t, (vw - dw) / 2.0 + vw * shift + p.x, (vh - dh) / 2.0 + p.y * 0.6, alpha(WHITE, w.k), DrawTextureParams { dest_size: Some(vec2(dw, dh)), ..Default::default() });
            draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, dim * w.k));
        }
    }
}

/// Dark from the left (where the menu sits) clearing toward the right, and a little at the
/// bottom.
pub fn veil(vw: f32, vh: f32) {
    let stops = [(0.0f32, 0.94f32), (0.30, 0.84), (0.54, 0.38), (0.78, 0.0)];
    for win in stops.windows(2) {
        let ((x0, a0), (x1, a1)) = (win[0], win[1]);
        crate::gfx::draw::quad(
            [vec2(vw * x0, 0.0), vec2(vw * x1, 0.0), vec2(vw * x1, vh), vec2(vw * x0, vh)],
            [alpha(BG0, a0), alpha(BG0, a1), alpha(BG0, a1), alpha(BG0, a0)],
        );
    }
    crate::gfx::draw::quad(
        [vec2(0.0, vh * 0.7), vec2(vw, vh * 0.7), vec2(vw, vh), vec2(0.0, vh)],
        [alpha(BG0, 0.0), alpha(BG0, 0.0), alpha(BG0, 0.7), alpha(BG0, 0.7)],
    );
    // A faint diamond lattice on the menu side.
    let cell = 120.0;
    let cols = (vw * 0.6 / cell) as i32 + 2;
    let rows = (vh / cell) as i32 + 2;
    for r in 0..rows {
        for c in 0..cols {
            let x = c as f32 * cell;
            let fade = clamp01(1.0 - x / (vw * 0.58));
            if fade > 0.01 {
                crate::gfx::draw::diamond_line(vec2(x, r as f32 * cell), cell * 0.45, 1.0, alpha(LINE, 0.22 * fade));
            }
        }
    }
}

impl MenuWorld {
    fn tick(&mut self, ctx: &mut Ctx) {
        let want = ctx.music.song_id.clone();
        if want != self.id {
            self.id = want.clone();
            self.loading = None;
            self.game = None;
            self.tex = None;
            self.k = 0.0;
            if let Some(e) = want.as_deref().and_then(|id| ctx.lib.find(id)).cloned() {
                match ctx.cached(&e.id) {
                    Some(s) => self.game = Some(Game::for_menu(ctx, &e, s)),
                    None => self.loading = Some(crate::song::load_async(&e)),
                }
            }
        }
        if let Some(h) = &mut self.loading {
            if let Some(r) = h.poll().cloned() {
                self.loading = None;
                match (r, self.id.as_deref().and_then(|id| ctx.lib.find(id)).cloned()) {
                    (Ok(song), Some(e)) => {
                        ctx.put_cache(song.clone());
                        self.game = Some(Game::for_menu(ctx, &e, song));
                    }
                    (Err(err), _) => elog!("[menu world] {err}"),
                    _ => {}
                }
            }
        }
        if let Some(g) = &mut self.game {
            if let Some(mt) = ctx.audio.music_time() {
                g.menu_follow(ctx, mt + ctx.music.time_base);
            }
            let _ = crate::app::Scene::update(g, ctx);
            if self.tex.is_some() {
                self.k = (self.k + ctx.dt * 1.5).min(1.0);
            }
        }
    }
}
