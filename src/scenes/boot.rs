//! Boot / loading sequence: the intro song kicks in, lights sweep, the logo
//! assembles on the beat while covers and previews load for real.
//!
//! On a fresh install there is no music yet: the screen shows the song download (what is
//! being fetched, how much is left) until the intro and tutorial songs are in; the rest keeps
//! downloading in the background. Leaving waits for the tokigame.com session check, then goes
//! to the title (logged in / offline) or the login screen.

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::gfx::stage::StageLook;
use crate::logo;
use crate::online::Status;
use crate::sfx::Sfx;
use crate::song::{DlPhase, Preview, SongEntry, INTRO_SONG};
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

pub struct Boot {
    t: f32,
    intro: Option<SongEntry>,
    clip: Option<Receiver<Result<Preview, String>>>,
    music_t: Option<f32>,
    /// No intro music (no songs, or the clip failed to decode): the logo assembles on its own.
    silent_t: Option<f32>,
    lib_rev: u64,
    ready_t: Option<f32>,
    streaks: Vec<(f32, f32, f32, f32)>,
    last_beat: i64,
    leaving: bool,
    /// The next scene has been handed over (the transition keeps updating this one).
    left: bool,
    /// A key was pressed but the account check is still running.
    waiting_auth: bool,
    /// The library was empty when the game started (fresh install).
    first_launch: bool,
    /// The Japanese fonts were loaded (or not needed) while the logo assembles.
    fonts_warm: bool,
    rng: Rng,
}

impl Boot {
    pub fn new(ctx: &mut Ctx) -> Boot {
        ctx.account.start_check();
        if let Some(last) = ctx.settings.last_song.clone().and_then(|id| ctx.lib.find(&id).cloned()) {
            ctx.prefetch(&last);
        }
        Boot {
            t: 0.0,
            intro: None,
            clip: None,
            music_t: None,
            silent_t: None,
            lib_rev: u64::MAX,
            ready_t: None,
            streaks: Vec::new(),
            last_beat: -1,
            leaving: false,
            left: false,
            waiting_auth: false,
            first_launch: ctx.lib.songs.is_empty(),
            fonts_warm: false,
            rng: Rng::new(99),
        }
    }

    /// Start decoding the intro clip once its song is on disk.
    fn pick_intro(&mut self, ctx: &mut Ctx) {
        if self.intro.is_some() || self.clip.is_some() || self.silent_t.is_some() || ctx.lib.download_blocking() {
            return;
        }
        let Some(e) = ctx.lib.find(INTRO_SONG).cloned().or_else(|| ctx.lib.songs.first().cloned()) else {
            self.silent_t = Some(self.t);
            return;
        };
        let (tx, rx) = channel();
        let entry = e.clone();
        let id = e.id.clone();
        std::thread::spawn(move || {
            let r = entry.decode_clip(0.0, 50.0).map(|(buf, start)| {
                let a = crate::analysis::analyze(&buf, &|_| {});
                Preview { id, buffer: Arc::new(buf), analysis: Arc::new(a), start, seamless: false }
            });
            let _ = tx.send(r);
        });
        ctx.stage.snap_colors(e.accent(), e.accent2());
        self.clip = Some(rx);
        self.intro = Some(e);
    }

    fn covers_done(&self, ctx: &Ctx) -> usize {
        ctx.lib.songs.iter().filter(|e| ctx.covers_get(&e.id).is_some()).count()
    }

    /// The download owns the progress bar while the boot waits for it.
    fn download_shown(&self, ctx: &Ctx) -> bool {
        ctx.lib.download_blocking() || (self.intro.is_none() && matches!(ctx.lib.download.phase, DlPhase::Failed(_)))
    }

    fn progress(&self, ctx: &Ctx) -> (f32, String) {
        let dl = &ctx.lib.download;
        if self.download_shown(ctx) {
            return (dl.fraction(), dl.headline());
        }
        let total = ctx.lib.songs.len();
        let covers = if total == 0 { 1.0 } else { self.covers_done(ctx) as f32 / total as f32 };
        let music = if self.music_t.is_some() || self.silent_t.is_some() { 1.0 } else { 0.0 };
        let p = (covers * 0.75 + music * 0.25).min(1.0);
        let label = if music < 1.0 {
            t!("core.boot.warming").to_string()
        } else if covers < 1.0 {
            t!("core.boot.covers", done = self.covers_done(ctx), total = total)
        } else {
            t!("core.boot.ready").to_string()
        };
        (p, label)
    }

    /// Logo assembly progress, locked to the music's beats once it plays.
    fn logo_k(&self, ctx: &Ctx) -> f32 {
        match (self.music_t, self.silent_t) {
            (Some(mt), _) => {
                let beat = 60.0 / ctx.music.bpm.max(60.0) as f32;
                clamp01((self.t - mt) / (beat * 6.0))
            }
            (None, Some(st)) => 0.2 + 0.8 * clamp01((self.t - st) / 1.4),
            _ => clamp01(self.t / 6.0) * 0.2,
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
        // Covers for every song, including ones that just finished downloading.
        if ctx.lib.revision != self.lib_rev {
            self.lib_rev = ctx.lib.revision;
            let songs = ctx.lib.songs.clone();
            for e in &songs {
                ctx.cover(e);
            }
        }
        self.pick_intro(ctx);
        // Japanese song titles (or the game in Japanese): load the Japanese fonts now rather
        // than on song select's first frame.
        if !self.fonts_warm && self.t > 0.3 {
            self.fonts_warm = true;
            let jp = |s: &str| s.chars().any(draw::is_cjk);
            if crate::i18n::cjk() || ctx.lib.songs.iter().any(|e| jp(&e.meta.title) || jp(&e.meta.artist)) {
                ctx.gfx.fonts.warm_jp();
            }
        }
        if let Some(rx) = &self.clip {
            if let Ok(res) = rx.try_recv() {
                self.clip = None;
                match (res, self.intro.clone()) {
                    (Ok(p), Some(e)) => {
                        ctx.start_intro_music(&e, Arc::new(p));
                        self.music_t = Some(self.t);
                    }
                    (Err(err), _) => {
                        elog!("[boot] intro music: {err}");
                        self.silent_t = Some(self.t);
                    }
                    _ => {}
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

        let failed = matches!(ctx.lib.download.phase, DlPhase::Failed(_));
        if failed && !self.leaving && is_key_pressed(KeyCode::R) {
            ctx.play(Sfx::UiSelect);
            ctx.lib.start_download();
            if self.intro.is_none() {
                self.silent_t = None;
                self.ready_t = None;
            }
            return None;
        }

        let (p, _) = self.progress(ctx);
        let logo_done = self.logo_k(ctx) >= 1.0;
        if self.download_shown(ctx) {
            // Waiting for the download; after a failure the player may go on without it.
            if !failed {
                self.ready_t = None;
            } else if logo_done && self.ready_t.is_none() {
                self.ready_t = Some(self.t);
            }
        } else if p >= 1.0 && self.ready_t.is_none() && logo_done {
            self.ready_t = Some(self.t);
        }
        if let Some(rt) = self.ready_t {
            let any = get_last_key_pressed().is_some() || is_mouse_button_pressed(MouseButton::Left) || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Escape);
            if !self.leaving && self.t - rt > 0.3 && any {
                self.leaving = true;
                ctx.play(Sfx::UiSelect);
                ctx.fx.ring(vec2(ctx.gfx.vw / 2.0, ctx.gfx.vh * 0.42), 40.0, ctx.gfx.vw, 0.8, WHITE, 12.0);
            }
        }
        if self.leaving && !self.left {
            match ctx.account.status {
                Status::Online | Status::Offline => {
                    self.left = true;
                    return Some(Box::new(super::title::Title::new(ctx)));
                }
                // Not logged in: straight in as a guest (logging in is in the top bar).
                Status::LoggedOut => {
                    self.left = true;
                    return Some(Box::new(super::title::Title::new(ctx)));
                }
                Status::Idle => ctx.account.start_check(),
                Status::Checking => {}
            }
            self.waiting_auth = true;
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
        let dl = &ctx.lib.download;
        let failed = matches!(&dl.phase, DlPhase::Failed(_));
        let bar = Rect::new(vw / 2.0 - 300.0, vh - 150.0, 600.0, 10.0);
        let fade = if self.ready_t.is_some() { 0.0 } else { 1.0 };
        let shown = self.download_shown(ctx);
        draw::skew(bar, 6.0, alpha(WHITE, 0.12 * fade));
        draw::skew(Rect::new(bar.x, bar.y, bar.w * p, bar.h), 6.0, alpha(if failed && shown { CORAL } else { acc }, fade));
        let label = draw::fit(g, F::UiBold, &label, 15.0, 0.34, bar.w - 70.0);
        draw::text_t(g, F::UiBold, &label, bar.x, bar.y - 22.0, 15.0, 0.34, alpha(if failed && shown { CORAL } else { TEXT_DIM }, fade), Align::Left);
        draw::text_t(g, F::Mono, &format!("{:>3.0}%", p * 100.0), bar.x + bar.w, bar.y - 22.0, 16.0, 0.0, alpha(TEXT, fade), Align::Right);

        // What the download is doing right now.
        if shown && !failed {
            let y = bar.y + 36.0;
            match dl.phase {
                DlPhase::Checking => {
                    draw::text_t(g, F::UiSemi, &t!("core.boot.asking", host = crate::online::api::host_label()), bar.x, y, 16.0, 0.02, TEXT_DIM, Align::Left);
                }
                _ => {
                    let what = if dl.file.is_empty() { dl.current.clone() } else { format!("{}  ·  {}", dl.current, dl.file) };
                    let what = draw::fit(g, F::UiSemi, &what, 16.0, 0.02, bar.w);
                    draw::text_t(g, F::UiSemi, &what, bar.x, y, 16.0, 0.02, TEXT, Align::Left);
                    draw::text_t(g, F::Mono, &dl.bytes_line(), bar.x, y + 26.0, 15.0, 0.0, TEXT_DIM, Align::Left);
                }
            }
            let note = if self.first_launch {
                t!("core.boot.first_launch")
            } else {
                t!("core.boot.new_songs")
            };
            draw::text_t(g, F::UiBold, note, vw / 2.0, vh - 46.0, 14.0, 0.24, alpha(acc, 0.85), Align::Center);
        }
        if failed {
            if let DlPhase::Failed(err) = &dl.phase {
                let y = if self.ready_t.is_some() { vh - 96.0 } else { bar.y + 36.0 };
                let msg = draw::fit(g, F::UiSemi, &t!("core.boot.download_failed", error = err), 16.0, 0.02, 900.0);
                draw::text_t(g, F::UiSemi, &msg, vw / 2.0, y, 16.0, 0.02, CORAL, Align::Center);
                let label = if ctx.lib.songs.is_empty() { t!("core.boot.continue_without") } else { t!("core.common.continue") };
                let retry = t!("core.common.retry");
                let w1 = draw::keycap(g, -4000.0, 0.0, "R", 14.0, WHITE) + 10.0 + draw::measure(g, F::UiSemi, retry, 15.0, 0.16);
                let w2 = draw::keycap(g, -4000.0, 0.0, "ANY KEY", 14.0, WHITE) + 10.0 + draw::measure(g, F::UiSemi, label, 15.0, 0.16);
                let x0 = vw / 2.0 - (w1 + 40.0 + w2) / 2.0;
                crate::ui::key_hint(g, x0, y + 34.0, "R", retry, false);
                crate::ui::key_hint(g, x0 + w1 + 40.0, y + 34.0, "ANY KEY", label, false);
            }
        }

        if let Some(rt) = self.ready_t {
            let a = clamp01((self.t - rt) / 0.4) * (0.55 + 0.45 * (ctx.time * 4.0).sin());
            let (text, size) = if self.waiting_auth { (t!("core.boot.connecting"), 40.0) } else { (t!("core.boot.press_any_key"), 44.0) };
            draw::text_fancy(g, F::Hero, text, vw / 2.0, vh - 150.0, size, 0.04, alpha(WHITE, a), alpha(brighten(acc, 0.3), a), alpha(scale_rgb(acc, 0.3), a), 0.0, Align::Center);
            if dl.active() && !failed {
                let line = t!("core.boot.background", status = dl.headline(), size = crate::i18n::upper(&dl.bytes_line()));
                draw::text_t(g, F::UiBold, &line, vw / 2.0, vh - 104.0, 13.0, 0.2, alpha(TEXT_DIM, clamp01((self.t - rt) / 0.4)), Align::Center);
            }
        }
        if !shown && !failed {
            if let Some(e) = &self.intro {
                // The NoCopyrightSounds credit stays as they ask for it, in English.
                let line = format!("{}  ·  Music provided by NoCopyrightSounds", t!("core.boot.music", artist = &e.meta.artist, title = &e.meta.title));
                draw::text_t(g, F::UiSemi, &line, vw / 2.0, vh - 46.0, 15.0, 0.08, alpha(TEXT_DIM, clamp01(self.t - 1.0)), Align::Center);
            }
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
