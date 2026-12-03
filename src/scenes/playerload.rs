//! PLAYER SONGS: a short loading screen while the community's songs are fetched from the
//! server, and their cover art with them, then song select on that list. Offline / an error:
//! say so, Enter tries again, Esc goes back to the PLAY menu.

use super::shell;
use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::input::is_key_pressed;
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

/// Covers fetched before the list shows (the rest load as you scroll).
const COVERS: usize = 24;

pub struct PlayerLoad {
    t: f32,
    /// When the listing arrived.
    listed_at: Option<f32>,
    /// Leaving: time since the fly-out started.
    exit: Option<f32>,
    back: bool,
    covers: (usize, usize),
}

impl PlayerLoad {
    pub fn new(ctx: &mut Ctx) -> PlayerLoad {
        let mut s = PlayerLoad { t: 0.0, listed_at: None, exit: None, back: false, covers: (0, 0) };
        s.fetch(ctx);
        s
    }

    fn fetch(&mut self, ctx: &mut Ctx) {
        let p = &mut ctx.online.player;
        p.sort = 0;
        p.q.clear();
        p.genre.clear();
        p.mood.clear();
        ctx.online.browse_players(ctx.account.token(), true);
        self.listed_at = None;
    }

    fn failed(ctx: &Ctx) -> Option<String> {
        let p = &ctx.online.player;
        if p.loading() {
            return None;
        }
        p.error.as_ref().map(|e| e.message().to_string())
    }
}

impl Scene for PlayerLoad {
    fn name(&self) -> &'static str {
        "playerload"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        super::title::ensure_menu_music(ctx);
        super::world::tick(ctx);
        shell::ease_world(ctx, super::playmenu::SHIFT + 0.08);
        if std::mem::take(&mut self.back) || is_key_pressed(KeyCode::Escape) {
            ctx.play(Sfx::UiBack);
            return Some(Box::new(super::playmenu::PlayMenu::with(ctx, true)));
        }
        if let Some(e) = &mut self.exit {
            *e += ctx.dt;
            if *e > 0.25 {
                return Some(Box::new(super::select::Select::with_tab(ctx, super::select::Tab::Players)));
            }
            return None;
        }
        if Self::failed(ctx).is_some() {
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
                ctx.play(Sfx::UiSelect);
                self.fetch(ctx);
            }
            return None;
        }
        let p = &ctx.online.player;
        if p.loaded && !p.loading() && self.listed_at.is_none() {
            self.listed_at = Some(self.t);
            ctx.hover_sfx(0);
        }
        // Covers: ask for the first ones, count what's ready.
        let urls: Vec<String> = ctx.online.player.songs.iter().filter_map(|r| r.cover_url.clone()).take(COVERS).collect();
        let ready = urls.iter().filter(|u| ctx.online.images.get(u).is_some()).count();
        if ready > self.covers.0 {
            ctx.hover_sfx(ready);
        }
        self.covers = (ready, urls.len());
        // Go on once the list and its covers are in (covers get 4 s at most), and the screen
        // has shown for a moment.
        if let Some(at) = self.listed_at {
            if self.t > 0.9 && (ready >= urls.len() || self.t - at > 4.0) {
                ctx.play(Sfx::UiSwipe);
                self.exit = Some(0.0);
            }
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = super::menu_look(ctx, 0);
        ctx.stage.draw(&ctx.gfx, &look);
        super::world::render(ctx);
        if super::world::ready(ctx) < 1.0 {
            shell::decor(ctx, 1.0);
        }
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        super::world::draw(ctx, ctx.shell.world_shift);
        let acc = ctx.stage.accent;
        let out = self.exit.map(|e| ease_in_cubic(clamp01(e / 0.25))).unwrap_or(0.0);
        let k = |i: usize| -> f32 { ease_out_back(clamp01((self.t - i as f32 * 0.07) / 0.4)) * (1.0 - out) };
        let x = 210.0;
        let cy = vh / 2.0;
        let g = &ctx.gfx;
        // Title.
        let k0 = k(0);
        draw::text_t(g, F::UiBold, t!("ui.player.kicker"), x + 18.0 - (1.0 - k0) * 60.0, cy - 110.0, 15.0, 0.42, alpha(acc, k0), Align::Left);
        draw::diamond(vec2(x + 4.0 - (1.0 - k0) * 60.0, cy - 110.0), 5.0, alpha(acc, k0));
        let k1 = k(1);
        draw::text_t(g, F::Light, t!("ui.home.player_songs"), x - (1.0 - k1) * 80.0, cy - 50.0, 84.0, 0.0, alpha(WHITE, k1.min(1.0)), Align::Left);
        // Spinner: three diamonds chasing each other.
        let k2 = k(2);
        let sc = vec2(x + 26.0, cy + 40.0);
        for i in 0..3 {
            let ph = (ctx.time * 2.2 - i as f32 * 0.22).rem_euclid(1.0);
            let off = vec2((ph * std::f32::consts::TAU).cos(), (ph * std::f32::consts::TAU).sin()) * 16.0;
            draw::diamond(sc + off, 6.0 - i as f32 * 1.4, alpha(mix(acc, WHITE, 0.3), k2 * (1.0 - i as f32 * 0.25)));
        }
        // Status line + bar.
        let (status, frac) = if let Some(err) = Self::failed(ctx) {
            (format!("{err}  ·  {}", t!("ui.player.retry")), 0.0)
        } else if self.listed_at.is_none() {
            (t!("ui.player.fetching").to_string(), 0.15 + 0.1 * (ctx.time * 3.0).sin().abs())
        } else {
            let (r, n) = self.covers;
            (tn!("ui.player.covers", n, done = r), 0.3 + 0.7 * if n == 0 { 1.0 } else { r as f32 / n as f32 })
        };
        let col = if Self::failed(ctx).is_some() { CORAL } else { TEXT };
        draw::text_t(g, F::UiSemi, &status, x + 62.0, cy + 40.0, 19.0, 0.02, alpha(col, k2), Align::Left);
        let bw = 520.0;
        draw_rectangle(x, cy + 86.0, bw * k2, 4.0, alpha(WHITE, 0.1 * k2));
        draw_rectangle(x, cy + 86.0, bw * k2 * frac, 4.0, alpha(acc, k2));
        // Covers popping in under the bar as they arrive.
        let urls: Vec<String> = ctx.online.player.songs.iter().filter_map(|r| r.cover_url.clone()).take(12).collect();
        for (i, u) in urls.iter().enumerate() {
            if let Some(t) = ctx.online.images.get(u) {
                let s = 64.0;
                let c = vec2(x + 32.0 + i as f32 * 44.0, cy + 160.0 + if i % 2 == 1 { 30.0 } else { 0.0 });
                let kk = k(3 + i / 3);
                if kk > 0.0 {
                    draw::diamond(c, s * 0.55 * kk, alpha(WHITE, 0.85 * kk));
                    shell::diamond_tex(&t, c, s * 0.5 * kk, kk);
                }
            }
        }
        let _ = vw;
        if let Some(b) = shell::topbar(ctx, 1.0 - out, t!("ui.home.player_songs")) {
            if b == shell::Bar::Home {
                self.back = true;
            }
        }
        if shell::back_button(ctx, 1.0 - out) {
            self.back = true;
        }
    }
}
