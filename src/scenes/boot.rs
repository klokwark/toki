//! Boot / loading sequence: the intro song kicks in, lights sweep, the logo
//! assembles on the beat while covers and previews load for real.

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::gfx::stage::StageLook;
use crate::logo;
use crate::sfx::Sfx;
use crate::song::{Preview, SongEntry};
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

pub const INTRO_SONG: &str = "tonytonychopper999-feel-the-rush";

pub struct Boot {
    t: f32,
    intro: Option<SongEntry>,
    clip: Option<Receiver<Result<Preview, String>>>,
    music_t: Option<f32>,
    covers_total: usize,
    ready_t: Option<f32>,
    streaks: Vec<(f32, f32, f32, f32)>,
    last_beat: i64,
    leaving: bool,
    rng: Rng,
}

impl Boot {
    pub fn new(ctx: &mut Ctx) -> Boot {
        let intro = ctx.lib.find(INTRO_SONG).cloned().or_else(|| ctx.lib.songs.first().cloned());
        let clip = intro.as_ref().map(|e| {
            let (tx, rx) = channel();
            let path = e.audio_path();
            let id = e.id.clone();
            std::thread::spawn(move || {
                let r = crate::audio::decode_segment(&path, 0.0, 50.0).map(|(buf, start)| {
                    let a = crate::analysis::analyze(&buf, &|_| {});
                    Preview { id, buffer: Arc::new(buf), analysis: Arc::new(a), start }
                });
                let _ = tx.send(r);
            });
            rx
        });
        if let Some(e) = &intro {
            ctx.stage.snap_colors(e.accent(), e.accent2());
        }
        // Queue every cover; Ctx generates/loads one per frame.
        let songs = ctx.lib.songs.clone();
        for e in &songs {
            ctx.cover(e);
        }
        if let Some(last) = ctx.settings.last_song.clone().and_then(|id| ctx.lib.find(&id).cloned()) {
            ctx.prefetch(&last);
        }
        Boot {
            t: 0.0,
            intro,
            clip,
            music_t: None,
            covers_total: songs.len(),
            ready_t: None,
            streaks: Vec::new(),
            last_beat: -1,
            leaving: false,
            rng: Rng::new(99),
        }
    }

    fn covers_done(&self, ctx: &Ctx) -> usize {
        ctx.lib.songs.iter().filter(|e| ctx.covers_get(&e.id).is_some()).count()
    }

    fn progress(&self, ctx: &Ctx) -> (f32, String) {
        let covers = if self.covers_total == 0 { 1.0 } else { self.covers_done(ctx) as f32 / self.covers_total as f32 };
        let music = if self.music_t.is_some() || self.intro.is_none() { 1.0 } else { 0.0 };
        let p = (covers * 0.75 + music * 0.25).min(1.0);
        let label = if music < 1.0 {
            "WARMING UP THE SPEAKERS".to_string()
        } else if covers < 1.0 {
            format!("LOADING COVERS  {}/{}", self.covers_done(ctx), self.covers_total)
        } else {
            "READY".to_string()
        };
        (p, label)
    }

    /// Logo assembly progress, locked to the music's beats once it plays.
    fn logo_k(&self, ctx: &Ctx) -> f32 {
        match self.music_t {
            Some(mt) => {
                let beat = 60.0 / ctx.music.bpm.max(60.0) as f32;
                clamp01((self.t - mt) / (beat * 6.0))
            }
            None => clamp01(self.t / 6.0) * 0.2,
        }
    }
}

impl Scene for Boot {
    fn name(&self) -> &'static str {
        "boot"
    }

    fn show_cursor(&self) -> bool {
        false
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        if let Some(rx) = &self.clip {
            if let Ok(res) = rx.try_recv() {
                self.clip = None;
                if let (Ok(p), Some(e)) = (res, self.intro.clone()) {
                    ctx.start_intro_music(&e, Arc::new(p));
                    self.music_t = Some(self.t);
                }
            }
        }
        // Beat-synced streaks + a ring on every bar.
        let b = ctx.beat();
        if b.playing {
            let bi = b.pos.floor() as i64;
            if bi != self.last_beat && bi >= 0 {
                self.last_beat = bi;
                for _ in 0..3 {
                    let y = self.rng.range(0.1, 0.9) * ctx.gfx.vh;
                    self.streaks.push((y, -200.0, self.rng.range(2600.0, 4200.0), self.rng.range(200.0, 600.0)));
                }
                if bi % 4 == 0 && self.music_t.is_some() {
                    let c = vec2(ctx.gfx.vw / 2.0, ctx.gfx.vh * 0.42);
                    ctx.fx.ring(c, 60.0, ctx.gfx.vw * 0.6, 0.9, ctx.stage.accent, 6.0);
                }
            }
        }
        let vw = ctx.gfx.vw;
        for s in self.streaks.iter_mut() {
            s.1 += s.2 * ctx.dt;
        }
        self.streaks.retain(|s| s.1 - s.3 < vw + 100.0);

        let (p, _) = self.progress(ctx);
        if p >= 1.0 && self.ready_t.is_none() && self.logo_k(ctx) >= 1.0 {
            self.ready_t = Some(self.t);
        }
        if let Some(rt) = self.ready_t {
            let any = get_last_key_pressed().is_some() || is_mouse_button_pressed(MouseButton::Left);
            if !self.leaving && self.t - rt > 0.3 && any {
                self.leaving = true;
                ctx.play(Sfx::UiSelect);
                ctx.fx.ring(vec2(ctx.gfx.vw / 2.0, ctx.gfx.vh * 0.42), 40.0, ctx.gfx.vw, 0.8, WHITE, 12.0);
                return Some(Box::new(super::title::Title::new(ctx)));
            }
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let b = ctx.beat();
        let ramp = clamp01(self.t / 2.5);
        let look = StageLook {
            beat: b.pulse,
            energy: b.energy,
            lights: 0.3 + 0.8 * ramp,
            beams: (ramp * 6.0) as usize,
            sway: 1.0 + b.energy,
            ..Default::default()
        };
        ctx.stage.draw(&ctx.gfx, &look);
        let g = &ctx.gfx;
        g.additive(true);
        for (y, x, _, len) in &self.streaks {
            draw::grad_h(Rect::new(x - len, y - 1.5, *len, 3.0), alpha(ctx.stage.accent, 0.0), alpha(brighten(ctx.stage.accent, 0.5), 0.8));
            draw::glow_raw(g, vec2(*x, *y), 26.0, alpha(WHITE, 0.6));
        }
        draw::glow_ellipse_raw(g, vec2(g.vw / 2.0, g.vh * 0.42), 700.0, 300.0, alpha(ctx.stage.accent, 0.12 + 0.18 * b.pulse));
        g.additive(false);
        ctx.fx.draw(&ctx.gfx);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let k = self.logo_k(ctx);
        let b = ctx.beat();
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let acc = ctx.stage.accent;
        let acc2 = ctx.stage.accent2;
        logo::draw_logo(g, 0, vec2(vw / 2.0, vh * 0.42), 1.0, k, ctx.time, b.pulse, acc, acc2);

        // Progress bar.
        let (p, label) = self.progress(ctx);
        let bar = Rect::new(vw / 2.0 - 300.0, vh - 150.0, 600.0, 10.0);
        let fade = if self.ready_t.is_some() { 0.0 } else { 1.0 };
        draw::skew(bar, 6.0, alpha(WHITE, 0.12 * fade));
        draw::skew(Rect::new(bar.x, bar.y, bar.w * p, bar.h), 6.0, alpha(acc, fade));
        draw::text_t(g, F::UiBold, &label, bar.x, bar.y - 22.0, 15.0, 0.34, alpha(TEXT_DIM, fade), Align::Left);
        draw::text_t(g, F::Mono, &format!("{:>3.0}%", p * 100.0), bar.x + bar.w, bar.y - 22.0, 16.0, 0.0, alpha(TEXT, fade), Align::Right);

        if let Some(rt) = self.ready_t {
            let a = clamp01((self.t - rt) / 0.4) * (0.55 + 0.45 * (ctx.time * 4.0).sin());
            draw::text_fancy(g, F::Hero, "PRESS ANY KEY", vw / 2.0, vh - 150.0, 44.0, 0.04, alpha(WHITE, a), alpha(brighten(acc, 0.3), a), alpha(scale_rgb(acc, 0.3), a), 0.0, Align::Center);
        }
        if let Some(e) = &self.intro {
            let line = format!("MUSIC  {} - {}  ·  Music provided by NoCopyrightSounds", e.meta.artist, e.meta.title);
            draw::text_t(g, F::UiSemi, &line, vw / 2.0, vh - 46.0, 15.0, 0.08, alpha(TEXT_DIM, clamp01(self.t - 1.0)), Align::Center);
        }
    }
}

/// QA / picker: all logo variants side by side.
pub struct LogoSheet;

impl Scene for LogoSheet {
    fn name(&self) -> &'static str {
        "logos"
    }
    fn update(&mut self, _ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        None
    }
    fn draw(&mut self, ctx: &mut Ctx) {
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let acc = ctx.stage.accent;
        let acc2 = ctx.stage.accent2;
        logo::draw_logo(g, 0, vec2(vw * 0.36, vh * 0.5), 0.8, 1.0, 1.3, 0.0, acc, acc2);
        logo::draw_logo(g, 1, vec2(vw * 0.8, vh * 0.46), 1.4, 1.0, 1.3, 0.0, acc, acc2);
    }
}
