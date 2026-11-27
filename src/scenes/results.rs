//! Results: score count-up, judgement tiles, stat chips, grade stamp, timeline.

use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::sfx::Sfx;
use crate::song::LoadedSong;
use crate::ui::theme::*;
use crate::ui;
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

use super::game::{Extra, Game, Judge, Launch, ResultData};
use crate::online::net::{poll, Job};
use crate::online::scores::{self, Outcome};
use crate::online::types::{thousands, ScoreSubmit};

/// What happened to this run on tokigame.com.
enum Upload {
    /// Not sent (AUTO / NO FAIL / tutorial / QA): the reason, if worth showing.
    Skipped(Option<&'static str>),
    /// A song that only exists on this computer.
    LocalSong,
    Sending,
    Done(Outcome),
}

pub struct Results {
    d: ResultData,
    upload: Upload,
    upload_job: Option<Job<(Outcome, usize)>>,
    upload_t: f32,
    t: f32,
    shown: f64,
    stamped: bool,
    next_clicked: bool,
    retry: bool,
    /// Which results whooshes have played.
    sfx_step: u8,
    /// SAVE CARD: the shareable result card (src/share.rs).
    share: crate::share::Share,
    /// RETRY / NEXT handed over the next scene (this one keeps updating under the transition).
    left: bool,
}

/// Only runs where something was judged are saved or sent (an empty run is not a clear).
pub fn uploadable(counts: &[u32; 4]) -> bool {
    counts.iter().sum::<u32>() > 0
}

/// Debug entry for `--shot results`.
pub fn debug_results(ctx: &mut Ctx) -> Box<dyn Scene> {
    // QA: TOKI_SHOT_RESULTS=song=<id>,card,rank,failed,auto,practice,fc,ap,tutorial varies the run; `card` saves its card.
    let qa = std::env::var("TOKI_SHOT_RESULTS").unwrap_or_default();
    let id = qa.split(',').find_map(|f| f.trim().strip_prefix("song=")).unwrap_or("rezadead-pretend");
    let e = ctx.lib.find(id).cloned().or_else(|| ctx.lib.songs.first().cloned()).expect("songs");
    let chart = e.load_chart(Difficulty::Expert).expect("chart");
    let buf = crate::audio::SoundBuffer { samples: vec![0.0; 4410 * 2], rate: 44100 };
    let song = Arc::new(LoadedSong { id: e.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(crate::analysis::Analysis::empty(0.1)) });
    let mut rng = Rng::new(5);
    let timeline = (0..300)
        .map(|i| {
            let r = rng.f32();
            (i as f32 / 300.0, if r < 0.8 { Judge::Perfect } else if r < 0.93 { Judge::Great } else if r < 0.98 { Judge::Good } else { Judge::Miss })
        })
        .collect();
    let mut r = Results::build(
        ctx,
        ResultData {
            entry: e,
            diff: Difficulty::Expert,
            chart,
            song,
            mods: Default::default(),
            score: 1_284_550,
            accuracy: 0.9632,
            counts: [261, 31, 21, 7],
            smashes: 11,
            max_combo: 188,
            failed: false,
            full_combo: false,
            timeline,
            new_best: true,
            prev_best: None,
            grade: "S".into(),
            tutorial: false,
            extra: Extra { chain_hit: 40, chain_total: 42, dodge_ok: 5, dodge_total: 6, slide_ok: 3, slide_total: 4 },
            run_id: String::new(),
        },
        false,
    );
    r.t = 4.0;
    for f in qa.split(',') {
        match f.trim() {
            "failed" => {
                (r.d.failed, r.d.grade, r.d.new_best) = (true, "F".into(), false);
                r.d.timeline.retain(|(x, _)| *x < 0.63);
            }
            "auto" => (r.d.mods.auto, r.d.new_best) = (true, false),
            "practice" => (r.d.mods.practice, r.d.mods.no_fail, r.d.mods.mirror, r.d.new_best) = (75, true, true, false),
            "fc" => (r.d.full_combo, r.d.counts) = (true, [301, 19, 0, 0]),
            "ap" => {
                (r.d.full_combo, r.d.counts, r.d.grade, r.d.accuracy) = (true, [320, 0, 0, 0], "SS".into(), 1.0);
                (r.d.score, r.d.max_combo) = (12_345_678, 320);
            }
            "tutorial" => r.d.tutorial = true,
            "rank" => {
                let res = crate::online::types::ScoreResult { rank: Some(12), previous_rank: Some(40), new_best: true, ..Default::default() };
                r.upload = Upload::Done(Outcome::Uploaded(res));
            }
            "card" => r.share.request(),
            _ => {}
        }
    }
    Box::new(r)
}

impl Results {
    pub fn new(ctx: &mut Ctx, d: ResultData) -> Results {
        Results::build(ctx, d, true)
    }

    fn build(ctx: &mut Ctx, d: ResultData, may_upload: bool) -> Results {
        let e = d.entry.clone();
        ctx.preview(&e);
        let (upload, upload_job) = Self::start_upload(ctx, &d, may_upload);
        let share = crate::share::Share::new(ctx);
        Results { d, upload, upload_job, upload_t: 0.0, t: 0.0, shown: 0.0, stamped: false, next_clicked: false, retry: false, sfx_step: 0, share, left: false }
    }

    /// AUTO and NO FAIL runs are never uploaded (MIRROR is fine); failed runs are, unranked.
    fn start_upload(ctx: &mut Ctx, d: &ResultData, may_upload: bool) -> (Upload, Option<Job<(Outcome, usize)>>) {
        if !may_upload || d.tutorial || ctx.recording {
            return (Upload::Skipped(None), None);
        }
        if !uploadable(&d.counts) {
            return (Upload::Skipped(None), None);
        }
        if d.mods.auto {
            return (Upload::Skipped(Some(t!("menus.results.skip_auto"))), None);
        }
        if d.mods.practice > 0 {
            return (Upload::Skipped(Some(t!("menus.results.skip_practice"))), None);
        }
        if d.mods.no_fail {
            return (Upload::Skipped(Some(t!("menus.results.skip_no_fail"))), None);
        }
        if d.diff == crate::chart::Difficulty::Ultra {
            return (Upload::Skipped(Some(t!("menus.results.skip_ultra"))), None);
        }
        if !d.entry.player && ctx.online.studio_known(&d.entry.id) == Some(false) {
            return (Upload::LocalSong, None);
        }
        // Guests don't put scores on the leaderboards (not now, and not later with whoever logs
        // in next): the run stays on this computer.
        if matches!(ctx.account.status, crate::online::Status::LoggedOut | crate::online::Status::Idle) {
            return (Upload::Skipped(Some(t!("core.onboarding.guest_scores"))), None);
        }
        let entry = ScoreSubmit {
            song: d.entry.id.clone(),
            difficulty: crate::online::hub::diff_key(d.diff).to_string(),
            score: d.score,
            accuracy: ((d.accuracy as f64) * 10000.0).round() / 100.0,
            max_combo: d.max_combo,
            perfect: d.counts[0],
            great: d.counts[1],
            good: d.counts[2],
            miss: d.counts[3],
            failed: d.failed,
            run_id: d.run_id.clone(),
        };
        // Offline or logged out: no token, the score goes straight into the queue.
        let owner = ctx.account.queue_owner(ctx.settings.account_name.as_deref());
        (Upload::Sending, Some(scores::submit_async(entry, ctx.account.token().cloned(), owner)))
    }
}

const STAMP_T: f32 = 2.1;

impl Scene for Results {
    fn mobile_ui(&self) -> bool {
        true
    }
    fn presence(&self, ctx: &Ctx) -> Option<crate::presence::State> {
        use crate::presence::State;
        let d = &self.d;
        if d.tutorial {
            return Some(State::Tutorial);
        }
        let song = crate::presence::song(ctx, &d.entry);
        Some(if d.failed {
            State::Failed { song }
        } else {
            let all_perfect = d.full_combo && d.counts[1] == 0 && d.counts[2] == 0;
            State::Results { song, grade: d.grade.clone(), accuracy: d.accuracy, full_combo: d.full_combo, all_perfect }
        })
    }
    fn name(&self) -> &'static str {
        "results"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        self.upload_t += ctx.dt;
        {
            match poll(&mut self.upload_job) {
                Some((out, left)) => {
                    ctx.online.after_upload(left);
                    match &out {
                        Outcome::Uploaded(r) => {
                            let diff = crate::online::hub::diff_key(self.d.diff);
                            if r.new_best {
                                ctx.online.note_best(&self.d.entry.id, diff, self.d.score, self.d.accuracy as f64 * 100.0, &r.grade);
                            } else {
                                ctx.online.invalidate_boards(&self.d.entry.id);
                            }
                        }
                        Outcome::NeedsLogin => ctx.account.on_unauthorized(),
                        _ => {}
                    }
                    self.upload = Upload::Done(out);
                    self.upload_t = 0.0;
                }
                None => {}
            }
        }
        // C / X: save the result card (waits briefly for the worldwide rank).
        let online = match &self.upload {
            Upload::Done(Outcome::Uploaded(r)) => Some(r),
            _ => None,
        };
        // Test builds don't make shareable images; phones don't either (no SAVE CARD there).
        if !crate::testbuild::ACTIVE && !ctx.gfx.mobile_ui {
            self.share.update(ctx, &self.d, matches!(self.upload, Upload::Sending), online);
        }
        let k = ease_out_cubic(clamp01((self.t - 0.45) / 1.5)) as f64;
        self.shown = self.d.score as f64 * k;
        // Recorded whooshes: panels sweeping in, then a heavy one whose peak is the grade stamp.
        if self.sfx_step == 0 {
            self.sfx_step = 1;
            ctx.sfx.play_ex(&ctx.audio, Sfx::WhooshQuick, 0.9, -0.35, 1.0);
        }
        if self.sfx_step == 1 && self.t > 0.32 {
            self.sfx_step = 2;
            ctx.sfx.play_ex(&ctx.audio, Sfx::WhooshLight, 0.55, 0.3, 1.08);
        }
        if self.sfx_step == 2 && self.t > STAMP_T - ctx.sfx.peak(Sfx::WhooshImpact) {
            self.sfx_step = 3;
            ctx.play(Sfx::WhooshImpact);
        }
        if self.t > STAMP_T && !self.stamped {
            self.stamped = true;
            if self.d.new_best && !self.d.mods.auto {
                ctx.sfx.play_ex(&ctx.audio, Sfx::WhooshTrailer, 0.6, 0.4, 1.12);
            }
            let c = vec2(ctx.gfx.vw * 0.75, 430.0);
            let gc = super::grade_color(&self.d.grade);
            ctx.fx.burst(c, 60, gc, 1100.0, 0.8, 5.0);
            ctx.fx.stars(c, 14, WHITE, 900.0);
            ctx.fx.ring(c, 80.0, 560.0, 0.8, WHITE, 8.0);
            ctx.fx.shake(0.3);
        }
        if self.left {
            return None;
        }
        if (is_key_pressed(KeyCode::R) || self.retry) && !self.d.tutorial && super::game::claim_end(&mut self.left) {
            self.retry = false;
            ctx.stop_preview(0.2);
            // Same as PLAY in song select: the loading loop carries over to the READY card.
            ctx.start_loading_music();
            return Some(Box::new(Game::new(
                ctx,
                Launch {
                    entry: self.d.entry.clone(),
                    diff: self.d.diff,
                    chart: self.d.chart.clone(),
                    song: self.d.song.clone(),
                    mods: self.d.mods,
                    start_at: 0.0,
                    return_to: None,
                    tutorial: false,
                },
            )));
        }
        if std::mem::take(&mut self.next_clicked) || is_key_pressed(KeyCode::Escape) {
            if self.t < STAMP_T {
                self.t = STAMP_T;
                if self.sfx_step < 3 {
                    // Skipped ahead: no time for the build-up, just the hit.
                    self.sfx_step = 3;
                    ctx.play(Sfx::Smash);
                }
                return None;
            }
            self.left = true;
            return Some(Box::new(super::select::Select::new(ctx)));
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = super::menu_look(ctx, 3);
        ctx.stage.draw(&ctx.gfx, &look);
        // The song's cover as a huge faded backdrop on the right.
        if let Some(c) = ctx.covers_get(&self.d.entry.id) {
            let g = &ctx.gfx;
            let s = g.vh * 1.15;
            let x = g.vw - s * 0.82;
            // Fades in from transparent on the left: no hard edge against the stage.
            let r = Rect::new(x, (g.vh - s) / 2.0, s, s);
            let (a0, a1) = (Color::new(0.4, 0.4, 0.45, 0.0), Color::new(0.4, 0.4, 0.45, 0.6));
            draw::tex_quad(&c, r, [a0, a1, a1, a0]);
            draw::grad_v(Rect::new(x, g.vh * 0.72, s, g.vh * 0.28), alpha(BG0, 0.0), alpha(BG0, 0.7));
        }
        ctx.fx.draw(&ctx.gfx);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        if ctx.gfx.mobile_ui {
            return self.draw_mobile(ctx);
        }
        let cover = ctx.cover(&self.d.entry);
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let acc = self.d.entry.accent();
        let t = self.t;
        let slide = |delay: f32| (1.0 - ease_out_expo(clamp01((t - delay) / 0.55))) * -420.0;
        let fade = |delay: f32| clamp01((t - delay) / 0.3);
        let panel = super::shell::PLATE;
        let x0 = 90.0;
        let colw = vw * 0.5 - 80.0;

        // ---- header
        {
            let x = x0 + slide(0.0);
            let y = 72.0;
            if let Some(c) = &cover {
                draw_rectangle(x - 4.0, y - 4.0, 108.0, 108.0, WHITE);
                draw_texture_ex(c, x, y, WHITE, DrawTextureParams { dest_size: Some(vec2(100.0, 100.0)), ..Default::default() });
            }
            let title = draw::fit(g, F::Light, &self.d.entry.meta.title, 56.0, 0.0, colw - 140.0);
            draw::text_t(g, F::Light, &title, x + 128.0, y + 30.0, 56.0, 0.0, WHITE, Align::Left);
            draw::text_t(g, F::UiBold, &crate::i18n::upper(&self.d.entry.meta.artist), x + 130.0, y + 68.0, 18.0, 0.18, TEXT_DIM, Align::Left);
            let label = if self.d.tutorial { t!("menus.title.tutorial").to_string() } else { self.d.diff.name().to_string() };
            let pw = draw::measure(g, F::HeroB, &label, 18.0, 0.04) + 32.0;
            draw::poly(&super::shell::slant(Rect::new(x + 130.0, y + 84.0, pw, 28.0), 8.0), self.d.diff.color());
            draw::text_t(g, F::HeroB, &label, x + 130.0 + pw / 2.0 + 4.0, y + 98.0, 18.0, 0.04, BG0, Align::Center);
        }

        // ---- score block
        let sy = 236.0;
        {
            let x = x0 + slide(0.12);
            let r = Rect::new(x, sy, colw, 190.0);
            plate(r, 1.0, acc);
            draw::text_t(g, F::UiBold, t!("menus.results.score"), r.x + 40.0, r.y + 40.0, 18.0, 0.42, TEXT_DIM, Align::Left);
            let st = format!("{}", self.shown.round() as u64);
            draw::text_t(g, F::Light, &st, r.x + 40.0, r.y + 110.0, 112.0, 0.0, WHITE, Align::Left);
            let prev = self.d.prev_best.as_ref().map(|b| b.score);
            let line = match prev {
                Some(p) if self.d.score > p => format!("{}  {}   +{}", t!("menus.select.best"), p, self.d.score - p),
                Some(p) => format!("{}  {}", t!("menus.select.best"), p),
                None => t!("menus.results.first_clear").to_string(),
            };
            draw::text_t(g, F::UiBold, &line, r.x + 42.0, r.y + 166.0, 18.0, 0.12, alpha(TEXT, 0.85), Align::Left);
            let online_best = matches!(&self.upload, Upload::Done(Outcome::Uploaded(r)) if r.new_best);
            if (self.d.new_best || online_best) && !self.d.mods.auto && t > STAMP_T {
                let k = ease_out_back(clamp01((t - STAMP_T) / 0.3));
                let tw = (draw::measure(g, F::Hero, t!("menus.results.new_best"), 30.0, 0.02) + 50.0).max(200.0);
                let tag = Rect::new(r.x + r.w - 30.0 - tw, r.y - 22.0, tw * k, 52.0);
                draw::poly(&super::shell::slant(tag, 14.0), FUCHSIA);
                if k > 0.6 {
                    draw::text_t(g, F::Hero, t!("menus.results.new_best"), tag.x + tag.w / 2.0 + 6.0, tag.y + 26.0, 30.0, 0.02, WHITE, Align::Center);
                }
            }
        }

        // ---- judgement tiles
        let ty = sy + 216.0;
        let rows = [(Judge::Perfect, self.d.counts[0]), (Judge::Great, self.d.counts[1]), (Judge::Good, self.d.counts[2]), (Judge::Miss, self.d.counts[3])];
        let tw = (colw - 3.0 * 16.0) / 4.0;
        for (i, (j, n)) in rows.iter().enumerate() {
            let d = 0.3 + i as f32 * 0.08;
            let k = fade(d);
            let x = x0 + i as f32 * (tw + 16.0) + slide(d) * 0.3;
            let r = Rect::new(x, ty + (1.0 - k) * 30.0, tw, 132.0);
            let c = match j {
                Judge::Perfect => hex(0xff8fe6),
                Judge::Great => hex(0x5ab8ff),
                Judge::Good => hex(0x7ee36a),
                Judge::Miss => hex(0xff4d6a),
            };
            plate(r, k, c);
            draw::text_t(g, F::UiBold, j.label(), r.x + r.w / 2.0, r.y + 36.0, 18.0, 0.3, alpha(brighten(c, 0.3), k), Align::Center);
            let count = ((*n as f32) * ease_out_cubic(clamp01((t - d - 0.2) / 0.8))).round() as u32;
            draw::text_t(g, F::Light, &count.to_string(), r.x + r.w / 2.0, r.y + 88.0, 58.0, 0.0, alpha(WHITE, k), Align::Center);
        }

        // ---- stat chips
        let cy = ty + 160.0;
        {
            let k = fade(0.7);
            // Accuracy ring.
            let rc = vec2(x0 + 70.0, cy + 70.0);
            let acc_k = self.d.accuracy * ease_out_cubic(clamp01((t - 0.7) / 1.0));
            draw::arc(rc, 56.0, 12.0, 0.0, std::f32::consts::TAU, alpha(WHITE, 0.08 * k), 64);
            draw::arc(rc, 56.0, 12.0, -std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * acc_k, alpha(acc, k), 64);
            draw::text_t(g, F::Light, &format!("{:.1}", acc_k * 100.0), rc.x, rc.y - 4.0, 34.0, 0.0, alpha(WHITE, k), Align::Center);
            // Inside the ring: shrink a long word rather than cross it.
            let al = t!("menus.results.acc_pct");
            let asz = (12.0 * 80.0 / draw::measure(g, F::UiBold, al, 12.0, 0.3)).min(12.0);
            draw::text_t(g, F::UiBold, al, rc.x, rc.y + 24.0, asz, 0.3, alpha(TEXT_DIM, k), Align::Center);
            let e = &self.d.extra;
            let mut chips: Vec<(&str, String)> = vec![(t!("menus.results.max_combo"), self.d.max_combo.to_string()), ("SMASH", self.d.smashes.to_string())];
            if e.chain_total > 0 {
                chips.push(("CHAINS", format!("{}/{}", e.chain_hit, e.chain_total)));
            }
            if e.dodge_total > 0 {
                chips.push((t!("menus.results.dodges"), format!("{}/{}", e.dodge_ok, e.dodge_total)));
            }
            if e.slide_total > 0 {
                chips.push(("SLIDES", format!("{}/{}", e.slide_ok, e.slide_total)));
            }
            let mut x = x0 + 160.0;
            let mut y = cy + 10.0;
            for (label, val) in chips {
                let w = 150.0;
                if x + w > x0 + colw + 4.0 {
                    x = x0 + 160.0;
                    y += 70.0;
                }
                let r = Rect::new(x, y, w, 58.0);
                plate(r, k, alpha(WHITE, 0.25));
                let label = draw::fit(g, F::UiBold, label, 12.0, 0.26, w - 20.0);
                draw::text_t(g, F::UiBold, &label, r.x + 14.0, r.y + 18.0, 12.0, 0.26, alpha(TEXT_DIM, k), Align::Left);
                draw::text_t(g, F::Light, &val, r.x + 16.0, r.y + 40.0, 28.0, 0.0, alpha(WHITE, k), Align::Left);
                x += w + 12.0;
            }
        }

        // ---- grade stamp (right)
        let gc = super::grade_color(&self.d.grade);
        let gcen = vec2(vw * 0.75, 430.0);
        if t > STAMP_T - 0.05 {
            let k = clamp01((t - STAMP_T) / 0.28);
            let s = lerp(2.2, 1.0, ease_out_cubic(k));
            let a = k;
            // Ribbon above.
            let summary = if self.d.failed {
                t!("menus.results.failed")
            } else if self.d.full_combo && self.d.counts[1] == 0 && self.d.counts[2] == 0 {
                t!("menus.results.all_perfect")
            } else if self.d.full_combo {
                t!("menus.full_combo")
            } else if self.d.tutorial {
                t!("menus.results.tutorial_clear")
            } else {
                t!("menus.results.track_clear")
            };
            let rw = draw::measure(g, F::Hero, summary, 34.0, 0.06) + 70.0;
            let rr = Rect::new(gcen.x - rw / 2.0, 140.0, rw, 56.0);
            draw::poly(&super::shell::slant(rr, 16.0), alpha(if self.d.failed { CORAL } else { gc }, a));
            draw::text_t(g, F::UiBold, summary, gcen.x + 4.0, rr.y + 28.0, 26.0, 0.3, alpha(BG0, a), Align::Center);
            // Tick ring.
            for i in 0..60 {
                let ang = i as f32 / 60.0 * std::f32::consts::TAU + ctx.time * 0.15;
                let d = vec2(ang.cos(), ang.sin());
                let (r0, r1) = if i % 5 == 0 { (190.0, 222.0) } else { (200.0, 214.0) };
                draw_line(gcen.x + d.x * r0, gcen.y + d.y * r0, gcen.x + d.x * r1, gcen.y + d.y * r1, if i % 5 == 0 { 3.0 } else { 1.5 }, alpha(if i % 5 == 0 { WHITE } else { gc }, 0.7 * a));
            }
            draw::ring(gcen, 176.0, 3.0, alpha(gc, 0.55 * a), 96);
            g.additive(true);
            draw::glow_raw(g, gcen, 300.0, alpha(gc, 0.22 * a));
            g.additive(false);
            draw::grade(g, &self.d.grade, vec2(gcen.x - 8.0, gcen.y - 6.0), 250.0 * s * 0.72, a);
            draw::text_t(g, F::UiBold, t!("menus.results.rank"), gcen.x, gcen.y + 262.0, 18.0, 0.7, alpha(TEXT, a), Align::Center);
            self.draw_upload(g, gcen.x, gcen.y + 318.0, a);
        }

        // ---- timeline (full width under the stats)
        let tl = Rect::new(x0, vh - 250.0, vw - x0 * 2.0, 110.0);
        {
            let k = fade(0.9);
            plate(tl, k, acc);
            draw::text_t(g, F::UiBold, t!("menus.results.timeline"), tl.x + 20.0, tl.y - 18.0, 14.0, 0.34, alpha(TEXT_DIM, k), Align::Left);
            let reveal = clamp01((t - 0.9) / 1.1);
            for (x, j) in &self.d.timeline {
                if *x > reveal {
                    continue;
                }
                let (yy, c, h) = match j {
                    Judge::Perfect => (0.3, hex(0xff8fe6), 26.0),
                    Judge::Great => (0.5, hex(0x5ab8ff), 22.0),
                    Judge::Good => (0.68, hex(0x7ee36a), 18.0),
                    Judge::Miss => (0.86, CORAL, 26.0),
                };
                let px = tl.x + 16.0 + x * (tl.w - 32.0);
                draw_rectangle(px - 1.0, tl.y + tl.h * yy - h / 2.0, 2.5, h, alpha(c, 0.85 * k));
            }
        }

        // ---- buttons
        if ui::next_button(&mut ctx.ui, &ctx.gfx, t!("menus.results.next"), acc) {
            self.next_clicked = true;
        }
        // RETRY and the share button sit left of NEXT, however long its word is.
        let next_x = vw - 40.0 - (draw::measure(&ctx.gfx, F::Hero, t!("menus.results.next"), 34.0, 0.02) + 84.0);
        let retry_x = next_x - 266.0;
        let sx = if self.d.tutorial { next_x - 326.0 } else { retry_x - 274.0 };
        if !crate::testbuild::ACTIVE {
            self.share.draw(ctx, Rect::new(sx, vh - 82.0, 250.0, 52.0));
        }
        let g = &ctx.gfx;
        if !self.d.tutorial {
            let rr = Rect::new(retry_x, vh - 82.0, 190.0, 52.0);
            let over = rr.contains(ctx.ui.mouse);
            let pts = super::shell::slant(rr, 16.0);
            draw::poly(&pts, super::shell::PLATE);
            draw::outline(&pts, 1.5, alpha(WHITE, if over { 0.8 } else { 0.25 }), true);
            let col = if over { WHITE } else { TEXT_DIM };
            draw::keycap(g, rr.x + 26.0, rr.y + 26.0, "R", 14.0, col);
            let size = (24.0 * (rr.w - 70.0) / draw::measure(g, F::UiBold, t!("menus.retry"), 24.0, 0.14)).min(24.0);
            draw::text_t(g, F::UiBold, t!("menus.retry"), rr.x + rr.w / 2.0 + 22.0, rr.y + 26.0, size, 0.14, col, Align::Center);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                self.retry = true;
                ctx.ui.consumed = true;
            }
        } else {
            draw::text_t(g, F::UiSemi, t!("menus.results.tut_keys"), vw / 2.0, vh - 40.0, 16.0, 0.16, TEXT_DIM, Align::Center);
        }
    }
}

impl Results {
    /// Under the grade: "#12 WORLDWIDE ↑ from #40", or what happened to the upload.
    fn draw_upload(&self, g: &crate::gfx::Gfx, x: f32, y: f32, a: f32) {
        let k = a * clamp01(self.upload_t / 0.3);
        match &self.upload {
            Upload::Skipped(Some(why)) => draw::text_t(g, F::UiBold, why, x, y, 15.0, 0.2, alpha(TEXT_DIM, a), Align::Center),
            Upload::Skipped(None) => {}
            Upload::LocalSong => draw::text_t(g, F::UiBold, t!("menus.results.local_song"), x, y, 15.0, 0.2, alpha(TEXT_DIM, a), Align::Center),
            Upload::Sending => {
                let dots = ".".repeat(1 + (self.t * 3.0) as usize % 3);
                draw::text_t(g, F::UiBold, &format!("{}{dots}", t!("menus.results.uploading")), x, y, 15.0, 0.24, alpha(TEXT_DIM, a), Align::Center);
            }
            Upload::Done(Outcome::Uploaded(r)) => match r.rank {
                Some(rank) => {
                    let main = t!("menus.select.worldwide", rank = thousands(rank));
                    draw::text_fancy(g, F::Hero, &main, x, y + 4.0, 40.0, 0.02, alpha(WHITE, k), alpha(brighten(AMBER, 0.2), k), alpha(BG0, 0.0), 0.0, Align::Center);
                    match r.previous_rank {
                        Some(p) if p > rank => {
                            draw::text_t(g, F::UiBold, &t!("menus.results.from_rank", rank = thousands(p)), x, y + 44.0, 16.0, 0.2, alpha(MINT, k), Align::Center);
                        }
                        None if r.new_best => draw::text_t(g, F::UiBold, t!("menus.results.first_online"), x, y + 44.0, 14.0, 0.2, alpha(MINT, k), Align::Center),
                        _ => {}
                    }
                }
                None if self.d.failed => draw::text_t(g, F::UiBold, t!("menus.results.failed_saved"), x, y, 15.0, 0.2, alpha(TEXT_DIM, k), Align::Center),
                None => draw::text_t(g, F::UiBold, t!("menus.results.saved_online"), x, y, 15.0, 0.2, alpha(MINT, k), Align::Center),
            },
            Upload::Done(Outcome::Queued(why)) => {
                // Offline, or the server is busy: say which (both keep the score queued).
                let m = if why == "offline" || why.starts_with("can't reach") {
                    draw::fit(g, F::UiBold, t!("menus.results.queued_offline"), 15.0, 0.16, 820.0)
                } else {
                    draw::fit(g, F::UiBold, &t!("menus.results.queued_later", why = crate::i18n::upper(why)), 15.0, 0.16, 720.0)
                };
                draw::text_t(g, F::UiBold, &m, x, y, 15.0, 0.16, alpha(AMBER, k), Align::Center);
            }
            Upload::Done(Outcome::NeedsLogin) => {
                draw::text_t(g, F::UiBold, t!("menus.results.relogin"), x, y, 15.0, 0.16, alpha(CORAL, k), Align::Center);
            }
            Upload::Done(Outcome::Dropped(m)) => {
                let m = draw::fit(g, F::UiBold, &t!("menus.results.not_uploaded", why = crate::i18n::upper(m)), 15.0, 0.16, 640.0);
                draw::text_t(g, F::UiBold, &m, x, y, 15.0, 0.16, alpha(TEXT_DIM, k), Align::Center);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::uploadable;

    #[test]
    fn empty_runs_are_never_sent() {
        assert!(!uploadable(&[0, 0, 0, 0]));
        assert!(uploadable(&[0, 0, 0, 1]), "all misses is still a real (failed) run");
        assert!(uploadable(&[261, 31, 21, 7]));
    }

    /// RETRY held / clicked again while the transition still shows the results: one new Game.
    #[test]
    fn retry_builds_one_game() {
        let mut left = false;
        let games = (0..30).filter(|_| crate::scenes::game::claim_end(&mut left)).count();
        assert_eq!(games, 1);
    }
}

// ---------------------------------------------------------------- phones

impl Results {
    /// What happened to the score online, in a line.
    fn upload_line(&self) -> Option<(String, Color)> {
        match &self.upload {
            Upload::Skipped(Some(why)) => Some((why.to_string(), TEXT_DIM)),
            Upload::Skipped(None) => None,
            Upload::LocalSong => Some((t!("menus.results.phone_local").into(), TEXT_DIM)),
            Upload::Sending => Some((t!("menus.results.uploading_short").into(), TEXT_DIM)),
            Upload::Done(crate::online::scores::Outcome::Uploaded(r)) => Some((
                match r.rank {
                    Some(n) => {
                        let w = t!("menus.select.worldwide", rank = crate::online::types::thousands(n));
                        if r.new_best { format!("{w} · {}", t!("menus.results.new_best_short")) } else { w }
                    }
                    None => t!("menus.results.saved_online_short").into(),
                },
                AMBER,
            )),
            Upload::Done(crate::online::scores::Outcome::Queued(m)) => Some((crate::i18n::upper(m), TEXT_DIM)),
            Upload::Done(crate::online::scores::Outcome::NeedsLogin) => Some((t!("menus.results.relogin_phone").into(), CORAL)),
            Upload::Done(crate::online::scores::Outcome::Dropped(m)) => Some((crate::i18n::upper(m), CORAL)),
        }
    }

    /// Phones: the song, the grade, the score, the four judgements, RETRY and NEXT. Upright
    /// in one column; sideways the song and grade left, the numbers and buttons right.
    fn draw_mobile(&mut self, ctx: &mut Ctx) {
        use super::mui;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let port = vh > vw;
        let pad = mui::PAD;
        let d = &self.d;
        let acc = d.entry.accent();
        let k = ease_out_expo(clamp01(self.t / 0.6));
        let (lx, lw, rx, rw) = if port { (pad, vw - 2.0 * pad, pad, vw - 2.0 * pad) } else { (pad, vw * 0.45 - pad, vw * 0.45 + pad * 0.5, vw * 0.55 - pad * 1.5) };

        // Song card.
        let sc = Rect::new(lx, 28.0, lw, 150.0);
        mui::card(sc);
        let cs = sc.h - 28.0;
        if let Some(t) = ctx.cover(&d.entry) {
            draw_texture_ex(&t, sc.x + 14.0, sc.y + 14.0, WHITE, DrawTextureParams { dest_size: Some(vec2(cs, cs)), ..Default::default() });
        }
        let tx = sc.x + cs + 30.0;
        let tw = sc.w - cs - 50.0;
        mui::label(ctx, F::Hero, &crate::i18n::upper(&d.entry.meta.title), tx, sc.y + 48.0, 40.0, tw, WHITE, Align::Left);
        mui::label(ctx, F::UiBold, &crate::i18n::upper(&d.entry.meta.artist), tx, sc.y + 88.0, 20.0, tw, TEXT, Align::Left);
        let dl = if d.tutorial { t!("menus.title.tutorial") } else { d.diff.name() };
        let dw = draw::measure(&ctx.gfx, F::Hero, dl, 20.0, 0.04) + 30.0;
        draw::skew(Rect::new(tx, sc.y + 108.0, dw, 30.0), 8.0, d.diff.color());
        draw::text_t(&ctx.gfx, F::Hero, dl, tx + dw / 2.0 + 2.0, sc.y + 123.0, 20.0, 0.04, BG0, Align::Center);

        // Grade.
        let gy = if port { 400.0 } else { 440.0 };
        let gc = vec2(lx + lw / 2.0, gy);
        let head = if d.failed { t!("menus.results.failed") } else if d.full_combo { t!("menus.full_combo") } else { t!("menus.results.track_clear") };
        draw::text_t(&ctx.gfx, F::Hero, head, gc.x, gc.y - 170.0, 34.0, 0.04, if d.failed { CORAL } else { acc }, Align::Center);
        ctx.gfx.additive(true);
        draw::glow_ellipse_raw(&ctx.gfx, gc, 300.0, 300.0, alpha(acc, 0.25 * k));
        ctx.gfx.additive(false);
        draw::grade(&ctx.gfx, &d.grade, gc, 220.0 * (0.85 + 0.15 * k), k);

        // Score, accuracy, combo.
        let mut y = if port { 640.0 } else { 70.0 };
        draw::text_t(&ctx.gfx, F::UiBold, t!("menus.results.score"), rx + rw / 2.0, y, 18.0, 0.3, TEXT_DIM, Align::Center);
        let shown = (d.score as f64 * ease_out_cubic(clamp01((self.t - 0.2) / 1.2)) as f64) as u64;
        draw::text_t(&ctx.gfx, F::Hero, &crate::online::types::thousands(shown), rx + rw / 2.0, y + 62.0, 88.0, 0.0, WHITE, Align::Center);
        if d.new_best && !d.failed {
            let bw = (draw::measure(&ctx.gfx, F::Hero, t!("menus.results.new_best"), 22.0, 0.04) + 40.0).max(200.0);
            let r = Rect::new(rx + rw / 2.0 - bw / 2.0, y + 116.0, bw, 40.0);
            draw::skew(r, 10.0, FUCHSIA);
            draw::text_t(&ctx.gfx, F::Hero, t!("menus.results.new_best"), r.center().x + 2.0, r.center().y + 1.0, 22.0, 0.04, WHITE, Align::Center);
        }
        y += 186.0;
        let line = format!("{:.2}%  ·  COMBO {}", d.accuracy * 100.0, d.max_combo);
        draw::text_t(&ctx.gfx, F::Hero, &line, rx + rw / 2.0, y, 32.0, 0.02, TEXT, Align::Center);
        y += 44.0;

        // PERFECT / GREAT / GOOD / MISS.
        let names = [("PERFECT", hex(0xff8fe6)), ("GREAT", hex(0x5fd3ff)), ("GOOD", hex(0x7dff9b)), ("MISS", CORAL)];
        let tw4 = (rw - 30.0) / 4.0;
        for (i, (n, c)) in names.iter().enumerate() {
            let r = Rect::new(rx + i as f32 * (tw4 + 10.0), y, tw4, 104.0);
            mui::card(r);
            draw_rectangle(r.x + 12.0, r.y, r.w - 24.0, 4.0, *c);
            draw::text_t(&ctx.gfx, F::Hero, n, r.center().x, r.y + 32.0, 20.0, 0.04, *c, Align::Center);
            draw::text_t(&ctx.gfx, F::Hero, &d.counts[i].to_string(), r.center().x, r.y + 72.0, 38.0, 0.0, WHITE, Align::Center);
        }
        y += 128.0;
        if let Some((m, c)) = self.upload_line() {
            mui::label(ctx, F::UiBold, &m, rx + rw / 2.0, y, 20.0, rw, c, Align::Center);
        }

        // RETRY / NEXT at the bottom.
        let bh = 120.0;
        let by = vh - bh - 32.0;
        let bw = (rw - 16.0) / 2.0;
        if !self.d.tutorial && mui::button(ctx, "m_retry", Rect::new(rx, by, bw, bh), t!("menus.retry"), false) {
            self.retry = true;
        }
        let nr = if self.d.tutorial { Rect::new(rx, by, rw, bh) } else { Rect::new(rx + bw + 16.0, by, bw, bh) };
        if mui::button(ctx, "m_next", nr, t!("menus.results.next"), true) {
            self.next_clicked = true;
        }
    }
}

/// A 0.4.1 card: a flat dark slanted plate with a solid line in `line` under it.
fn plate(r: Rect, k: f32, line: Color) {
    let pts = super::shell::slant(r, (r.h * 0.18).min(22.0));
    draw::poly(&pts.map(|p| p + vec2(5.0, 10.0)), alpha(BLACK, 0.28 * k));
    draw::poly(&pts, alpha(super::shell::PLATE, super::shell::PLATE.a * k));
    draw::poly(&[vec2(r.x + 8.0, r.y + r.h + 4.0), vec2(r.x + r.w * 0.7, r.y + r.h + 4.0), vec2(r.x + r.w * 0.7 - 2.0, r.y + r.h + 8.0), vec2(r.x + 6.0, r.y + r.h + 8.0)], alpha(line, k));
}
