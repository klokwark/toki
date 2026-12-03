//! Results: the grade on a tall plate at the left (stamped in after the count-up), score,
//! accuracy bar and judgements on the right, a performance graph across the bottom.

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
    /// The performance graph (`performance_curve`).
    curve: Vec<f32>,
    /// Judgement columns that have played their tick.
    judge_ticks: u8,
    /// The worldwide rank's sting has played.
    rank_sfx: bool,
    /// UP NEXT: the song ENTER plays from here (same difficulty), decoding in the background.
    up_next: Option<crate::song::SongEntry>,
    next_load: Option<crate::song::LoadHandle>,
    up_next_go: bool,
    /// PLAY ALL: seconds until the next song starts by itself (None: waits for the player).
    auto_next: Option<f32>,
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
    if qa.split(',').any(|f| f.trim() == "queue") {
        ctx.play_queue = ctx.lib.songs.iter().filter(|s| s.id != id && !s.player).take(4).map(|s| s.id.clone()).collect();
        ctx.queue_total = ctx.play_queue.len() + 3;
    }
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
    let qa_runs = qa.clone();
    for f in qa_runs.split(',') {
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
    r.curve = performance_curve(&r.d.timeline);
    Box::new(r)
}

impl Results {
    pub fn new(ctx: &mut Ctx, d: ResultData) -> Results {
        Results::build(ctx, d, true)
    }

    fn build(ctx: &mut Ctx, d: ResultData, may_upload: bool) -> Results {
        let e = d.entry.clone();
        // The song's loop (its prepared loop.ogg, else the preview stretch) plays under the
        // results, looping; the song itself doesn't run on.
        if ctx.music.song_id.as_deref() != Some(e.id.as_str()) || !e.has_loop() {
            ctx.music.song_id = None;
            ctx.music.pending = None;
        }
        ctx.preview(&e);
        let (upload, upload_job) = Self::start_upload(ctx, &d, may_upload);
        let share = crate::share::Share::new(ctx);
        let curve = performance_curve(&d.timeline);
        // PLAY ALL: the list's next song (moving on by itself); otherwise a suggestion.
        while ctx.play_queue.front().is_some_and(|id| ctx.lib.find(id).is_none()) {
            ctx.play_queue.pop_front();
        }
        let queued = ctx.play_queue.front().and_then(|id| ctx.lib.find(id)).cloned();
        let auto_next = queued.as_ref().map(|_| 8.0f32);
        let up_next = queued.or_else(|| pick_next(ctx, &d));
        let next_load = up_next.as_ref().filter(|e| ctx.cached(&e.id).is_none()).map(crate::song::load_async);
        Results { d, upload, upload_job, upload_t: 0.0, t: 0.0, shown: 0.0, stamped: false, next_clicked: false, retry: false, sfx_step: 0, share, left: false, curve, judge_ticks: 0, rank_sfx: false, up_next, next_load, up_next_go: false, auto_next }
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
        let handed_over = d.entry.player && d.entry.protected() && crate::level::is_imported(&d.entry.id);
        if handed_over || (!d.entry.player && ctx.online.studio_known(&d.entry.id) == Some(false)) {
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
        // The score counting up ticks, rising in pitch as it climbs.
        if self.t > 0.45 && k < 0.999 && self.t < STAMP_T {
            ctx.sfx.tick(&ctx.audio, k as f32, ctx.time as f64);
        }
        // Each judgement column lands with a click, a step higher each.
        while self.judge_ticks < 4 && self.t > 0.55 + self.judge_ticks as f32 * 0.12 {
            let i = self.judge_ticks as f32;
            ctx.sfx.play_ex(&ctx.audio, Sfx::UiToggle, 0.8, -0.3 + i * 0.2, 1.0 + i * 0.09);
            self.judge_ticks += 1;
        }
        // A worldwide rank coming back from the server.
        if !self.rank_sfx && self.t > STAMP_T {
            if let Upload::Done(Outcome::Uploaded(r)) = &self.upload {
                self.rank_sfx = true;
                if r.rank.is_some() {
                    ctx.sfx.play_ex(&ctx.audio, Sfx::UiSting, 0.9, 0.0, 1.25);
                }
            }
        }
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
            ctx.play(Sfx::UiSelect);
            // The centre of the grade plate (see `draw`).
            let c = vec2(90.0 + 215.0, 196.0 + 450.0 * 0.47);
            let gc = super::grade_color(&self.d.grade);
            ctx.fx.burst(c, 60, gc, 1100.0, 0.8, 5.0);
            ctx.fx.stars(c, 14, WHITE, 900.0);
            ctx.fx.ring(c, 80.0, 560.0, 0.8, WHITE, 8.0);
            ctx.fx.shake(0.3);
        }
        if let Some(h) = &mut self.next_load {
            if let Some(r) = h.poll().cloned() {
                if let Ok(song) = r {
                    ctx.put_cache(song);
                }
                self.next_load = None;
            }
        }
        if self.left {
            return None;
        }
        // PLAY ALL: the next song starts by itself, unless the player does anything here.
        if let Some(left) = &mut self.auto_next {
            let touched = get_last_key_pressed().is_some_and(|k| k != KeyCode::Enter && k != KeyCode::KpEnter) || is_mouse_button_pressed(MouseButton::Left) || mouse_delta_position().length() > 0.002;
            if touched && self.t > 0.5 {
                self.auto_next = None;
            } else if self.t > STAMP_T + 0.5 {
                *left -= ctx.dt;
                if *left <= 0.0 {
                    self.up_next_go = true;
                }
            }
        }
        // UP NEXT: ENTER (or a click on its card) plays it straight away.
        let enter = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter);
        if (enter || std::mem::take(&mut self.up_next_go)) && self.t >= STAMP_T {
            if let Some(e) = self.up_next.clone() {
                if let Some(next) = self.play_next(ctx, e) {
                    self.left = true;
                    return Some(next);
                }
            }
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
            ctx.play_queue.clear();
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
        let gc = super::grade_color(&self.d.grade);
        let t = self.t;
        // Everything eases in from the side it sits on, then settles.
        let ease = |delay: f32| ease_out_expo(clamp01((t - delay) / 0.6));
        let fade = |delay: f32| clamp01((t - delay) / 0.3);
        let x0 = 90.0;
        let (gx, gy, gw, gh) = (x0, 196.0, 430.0, 450.0);
        let rx = gx + gw + 70.0;
        let rw = vw - x0 - rx;

        // ---- song strip (top)
        {
            let k = ease(0.0);
            let x = x0 - (1.0 - k) * 300.0;
            let y = 70.0;
            if let Some(c) = &cover {
                draw_texture_ex(c, x, y, alpha(WHITE, k), DrawTextureParams { dest_size: Some(vec2(76.0, 76.0)), ..Default::default() });
            }
            let label = if self.d.tutorial { t!("menus.title.tutorial").to_string() } else { self.d.diff.name().to_string() };
            let pw = draw::measure(g, F::HeroB, &label, 16.0, 0.06) + 30.0;
            draw::poly(&super::shell::slant(Rect::new(x + 98.0, y + 2.0, pw, 26.0), 8.0), alpha(self.d.diff.color(), k));
            draw::text_t(g, F::HeroB, &label, x + 98.0 + pw / 2.0 + 3.0, y + 15.0, 16.0, 0.06, alpha(BG0, k), Align::Center);
            let mut mx = x + 98.0 + pw + 14.0;
            for m in self.mod_labels() {
                let w = draw::measure(g, F::UiBold, &m, 13.0, 0.2) + 22.0;
                let pts = super::shell::slant(Rect::new(mx, y + 2.0, w, 26.0), 8.0);
                draw::outline(&pts, 1.5, alpha(AMBER, 0.8 * k), true);
                draw::text_t(g, F::UiBold, &m, mx + w / 2.0 + 2.0, y + 15.0, 13.0, 0.2, alpha(AMBER, k), Align::Center);
                mx += w + 8.0;
            }
            let title = draw::fit(g, F::Light, &self.d.entry.meta.title, 40.0, 0.0, vw * 0.55);
            draw::text_t(g, F::Light, &title, x + 98.0, y + 54.0, 40.0, 0.0, alpha(WHITE, k), Align::Left);
            let tw = draw::measure(g, F::Light, &title, 40.0, 0.0);
            draw::text_t(g, F::UiBold, &crate::i18n::upper(&self.d.entry.meta.artist), x + 98.0 + tw + 18.0, y + 58.0, 16.0, 0.2, alpha(TEXT_DIM, k), Align::Left);
        }

        // ---- grade plate (left): the letter, the verdict under it, the online rank below
        {
            let k = ease(0.08);
            let r = Rect::new(gx - (1.0 - k) * 520.0, gy, gw, gh);
            let pts = super::shell::slant(r, 40.0);
            draw::poly(&pts.map(|p| p + vec2(8.0, 14.0)), alpha(BLACK, 0.3 * k));
            draw::poly(&pts, alpha(super::shell::PLATE, super::shell::PLATE.a * k));
            let stamped = clamp01((t - STAMP_T) / 0.28);
            // The plate floods with the grade's colour from the bottom once it lands.
            if stamped > 0.0 {
                let fill = ease_out_cubic(clamp01((t - STAMP_T) / 0.6));
                let top = r.y + r.h * (1.0 - 0.62 * fill);
                draw::quad(
                    [vec2(r.x + 40.0 * (top - r.y) / r.h, top), vec2(r.x + r.w, top), vec2(r.x + r.w - 40.0, r.y + r.h), vec2(r.x, r.y + r.h)].map(|p| p),
                    [alpha(gc, 0.0), alpha(gc, 0.0), alpha(gc, 0.34 * k), alpha(gc, 0.34 * k)],
                );
            }
            draw::outline(&pts, 1.5, alpha(if stamped > 0.0 { gc } else { WHITE }, (0.12 + 0.5 * stamped) * k), true);
            // Corner ticks.
            for (i, c) in [vec2(r.x + 52.0, r.y + 18.0), vec2(r.x + r.w - 30.0, r.y + 18.0)].iter().enumerate() {
                let sgn = if i == 0 { 1.0 } else { -1.0 };
                draw_line(c.x, c.y, c.x + 18.0 * sgn, c.y, 2.0, alpha(WHITE, 0.4 * k));
                draw_line(c.x, c.y, c.x, c.y + 18.0, 2.0, alpha(WHITE, 0.4 * k));
            }
            draw::text_t(g, F::UiBold, t!("menus.results.rank"), r.x + 52.0, r.y + 54.0, 14.0, 0.5, alpha(TEXT_DIM, k), Align::Left);
            let gcen = vec2(r.x + r.w / 2.0, r.y + r.h * 0.47);
            if stamped > 0.0 {
                let s = lerp(1.9, 1.0, ease_out_back(stamped));
                g.additive(true);
                draw::glow_raw(g, gcen, 260.0, alpha(gc, 0.2 * stamped));
                g.additive(false);
                draw::grade(g, &self.d.grade, gcen, 230.0 * s, stamped);
                // The verdict bar along the plate's foot.
                let summary = self.summary();
                let bar = Rect::new(r.x - 10.0, r.y + r.h - 74.0, r.w * ease_out_expo(clamp01((t - STAMP_T - 0.1) / 0.4)), 52.0);
                draw::poly(&super::shell::slant(bar, 14.0), if self.d.failed { CORAL } else { gc });
                if bar.w > r.w * 0.6 {
                    let sz = (24.0 * (r.w - 60.0) / draw::measure(g, F::UiBold, summary, 24.0, 0.3)).min(24.0);
                    draw::text_t(g, F::UiBold, summary, r.x + r.w / 2.0, bar.y + 26.0, sz, 0.3, BG0, Align::Center);
                }
            } else {
                // Before the stamp: a slow pulse where the letter will land.
                let p = 0.5 + 0.5 * (t * 9.0).sin();
                draw::ring(gcen, 90.0 + 10.0 * p, 2.0, alpha(WHITE, 0.15 * k), 64);
            }
            self.draw_upload(g, r.x + r.w / 2.0, r.y + r.h + 48.0, fade(STAMP_T));
        }

        // ---- score (right column)
        {
            let k = ease(0.14);
            let x = rx + (1.0 - k) * 400.0;
            draw::text_t(g, F::UiBold, t!("menus.results.score"), x, gy + 14.0, 16.0, 0.5, alpha(TEXT_DIM, k), Align::Left);
            let st = thousands(self.shown.round() as u64);
            draw::text_t(g, F::Light, &st, x - 6.0, gy + 98.0, 136.0, 0.0, alpha(WHITE, k), Align::Left);
            let prev = self.d.prev_best.as_ref().map(|b| b.score);
            let (line, col) = match prev {
                Some(p) if self.d.score > p => (format!("{}  {}   +{}", t!("menus.select.best"), thousands(p), thousands(self.d.score - p)), MINT),
                Some(p) => (format!("{}  {}", t!("menus.select.best"), thousands(p)), TEXT_DIM),
                None => (t!("menus.results.first_clear").to_string(), TEXT_DIM),
            };
            draw::text_t(g, F::UiBold, &line, x, gy + 178.0, 17.0, 0.14, alpha(col, k * fade(1.9)), Align::Left);
            let online_best = matches!(&self.upload, Upload::Done(Outcome::Uploaded(r)) if r.new_best);
            if (self.d.new_best || online_best) && !self.d.mods.auto && t > STAMP_T {
                let kk = ease_out_back(clamp01((t - STAMP_T - 0.15) / 0.3));
                let tw = draw::measure(g, F::Hero, t!("menus.results.new_best"), 26.0, 0.02) + 44.0;
                let tag = Rect::new(rx + rw - tw, gy - 4.0, tw * kk, 46.0);
                draw::poly(&super::shell::slant(tag, 12.0), FUCHSIA);
                if kk > 0.6 {
                    draw::text_t(g, F::Hero, t!("menus.results.new_best"), tag.x + tag.w / 2.0 + 4.0, tag.y + 23.0, 26.0, 0.02, WHITE, Align::Center);
                }
            }
        }

        // ---- accuracy: a long bar, the value riding at its end
        let ay = gy + 236.0;
        {
            let k = ease(0.3);
            let x = rx + (1.0 - k) * 400.0;
            let a = self.d.accuracy * ease_out_cubic(clamp01((t - 0.6) / 1.2));
            draw::text_t(g, F::UiBold, t!("menus.results.accuracy"), x, ay, 16.0, 0.5, alpha(TEXT_DIM, k), Align::Left);
            draw::text_t(g, F::Light, &format!("{:.2}%", a * 100.0), x + rw, ay - 6.0, 44.0, 0.0, alpha(WHITE, k), Align::Right);
            let bar = Rect::new(x, ay + 28.0, rw, 10.0);
            draw::poly(&super::shell::slant(bar, 4.0), alpha(WHITE, 0.08 * k));
            draw::poly(&super::shell::slant(Rect::new(bar.x, bar.y, bar.w * a, bar.h), 4.0), alpha(acc, k));
            // Where the grades start.
            for (cut, l) in [(0.8, "B"), (0.9, "A"), (0.95, "S")] {
                let px = bar.x + bar.w * cut;
                draw_line(px, bar.y - 6.0, px, bar.y + bar.h + 6.0, 1.5, alpha(WHITE, 0.35 * k));
                draw::text_t(g, F::UiBold, l, px, bar.y + bar.h + 20.0, 12.0, 0.1, alpha(TEXT_DIM, 0.8 * k), Align::Center);
            }
        }

        // ---- judgements: one stacked bar, the four counts under it
        let jy = ay + 104.0;
        {
            let k = ease(0.42);
            let x = rx + (1.0 - k) * 400.0;
            let total = self.d.counts.iter().sum::<u32>().max(1) as f32;
            let grow = ease_out_cubic(clamp01((t - 0.7) / 1.0));
            let mut bx = x;
            for (i, n) in self.d.counts.iter().enumerate() {
                let w = rw * (*n as f32 / total) * grow;
                if w > 0.5 {
                    draw_rectangle(bx, jy, (w - 3.0).max(1.0), 16.0, alpha(judge_color(i), k));
                }
                bx += w;
            }
            let cw = rw / 4.0;
            let judges = [Judge::Perfect, Judge::Great, Judge::Good, Judge::Miss];
            for (i, j) in judges.iter().enumerate() {
                let d = 0.55 + i as f32 * 0.12;
                let kk = fade(d) * k;
                let cx = x + cw * i as f32;
                let c = judge_color(i);
                draw_rectangle(cx, jy + 36.0, 3.0, 64.0, alpha(c, kk));
                draw::text_t(g, F::UiBold, j.label(), cx + 16.0, jy + 50.0, 14.0, 0.36, alpha(brighten(c, 0.25), kk), Align::Left);
                let count = ((self.d.counts[i] as f32) * ease_out_cubic(clamp01((t - d) / 0.9))).round() as u32;
                draw::text_t(g, F::Light, &count.to_string(), cx + 14.0, jy + 86.0, 48.0, 0.0, alpha(WHITE, kk), Align::Left);
            }
        }

        // ---- the rest, as one quiet line
        let ey = jy + 150.0;
        {
            let k = fade(0.9);
            let e = &self.d.extra;
            let mut chips: Vec<(String, String)> = vec![(t!("menus.results.max_combo").into(), self.d.max_combo.to_string()), ("SMASH".into(), self.d.smashes.to_string())];
            if e.chain_total > 0 {
                chips.push(("CHAINS".into(), format!("{}/{}", e.chain_hit, e.chain_total)));
            }
            if e.dodge_total > 0 {
                chips.push((t!("menus.results.dodges").into(), format!("{}/{}", e.dodge_ok, e.dodge_total)));
            }
            if e.slide_total > 0 {
                chips.push(("SLIDES".into(), format!("{}/{}", e.slide_ok, e.slide_total)));
            }
            let cw = rw / chips.len().max(1) as f32;
            for (i, (label, val)) in chips.iter().enumerate() {
                let x = rx + cw * i as f32;
                if i > 0 {
                    draw_line(x - 14.0, ey - 4.0, x - 14.0, ey + 40.0, 1.0, alpha(LINE, 0.8 * k));
                }
                let label = draw::fit(g, F::UiBold, label, 12.0, 0.3, cw - 24.0);
                draw::text_t(g, F::UiBold, &label, x, ey + 4.0, 12.0, 0.3, alpha(TEXT_DIM, k), Align::Left);
                draw::text_t(g, F::Light, val, x, ey + 30.0, 30.0, 0.0, alpha(WHITE, k), Align::Left);
            }
        }

        // ---- performance graph (full width): how well each stretch of the song went
        {
            let k = fade(0.95);
            let r = Rect::new(x0, (vh - 300.0).max(ey + 76.0), vw - x0 * 2.0, 150.0);
            draw::text_t(g, F::UiBold, t!("menus.results.performance"), r.x, r.y - 16.0, 14.0, 0.4, alpha(TEXT_DIM, k), Align::Left);
            draw::poly(&super::shell::slant(r, 18.0), alpha(super::shell::PLATE, super::shell::PLATE.a * 0.8 * k));
            for f in [0.25, 0.5, 0.75] {
                let y = r.y + r.h * f;
                draw_line(r.x + 18.0, y, r.x + r.w - 4.0, y, 1.0, alpha(WHITE, 0.05 * k));
            }
            let reveal = clamp01((t - 0.95) / 1.15);
            let n = self.curve.len();
            if n > 1 {
                let pad = 24.0;
                let pt = |i: usize| -> Vec2 {
                    // Zoom on the range that matters: 40% and below sits on the floor.
                    let v = clamp01((self.curve[i] - 0.4) / 0.6);
                    vec2(r.x + pad + (r.w - pad * 2.0) * i as f32 / (STEPS - 1) as f32, r.y + r.h - 12.0 - (r.h - 30.0) * v)
                };
                let last = (((STEPS - 1) as f32 * reveal) as usize).min(n - 1);
                for i in 0..last {
                    let (a, b) = (pt(i), pt(i + 1));
                    let base = r.y + r.h - 6.0;
                    draw::quad([a, b, vec2(b.x, base), vec2(a.x, base)], [alpha(acc, 0.32 * k), alpha(acc, 0.32 * k), alpha(acc, 0.0), alpha(acc, 0.0)]);
                    draw_line(a.x, a.y, b.x, b.y, 3.0, alpha(brighten(acc, 0.3), k));
                }
                if last < n - 1 && reveal > 0.0 {
                    let p = pt(last);
                    draw_circle(p.x, p.y, 5.0, WHITE);
                }
                // Misses: red marks along the foot.
                for (x, j) in &self.d.timeline {
                    if matches!(j, Judge::Miss) && *x <= reveal {
                        let px = r.x + pad + (r.w - pad * 2.0) * x;
                        draw_rectangle(px - 1.5, r.y + r.h - 22.0, 3.0, 14.0, alpha(CORAL, k));
                    }
                }
                // A failed run stops where the player went down.
                if self.d.failed {
                    if let Some((x, _)) = self.d.timeline.last() {
                        let px = r.x + pad + (r.w - pad * 2.0) * x;
                        draw_line(px, r.y + 8.0, px, r.y + r.h - 8.0, 2.0, alpha(CORAL, k * fade(2.1)));
                    }
                }
            }
        }

        self.draw_up_next(ctx);
        // ---- buttons
        if ui::next_button(&mut ctx.ui, &ctx.gfx, t!("menus.results.next"), acc) {
            self.next_clicked = true;
        }
        let next_x = vw - 44.0 - (draw::measure(&ctx.gfx, F::Hero, t!("menus.results.next"), 30.0, 0.1) + 120.0);
        let by = vh - 90.0;
        let retry_x = next_x - 220.0;
        let sx = if self.d.tutorial { next_x - 330.0 } else { retry_x - 320.0 };
        if !crate::testbuild::ACTIVE {
            self.share.draw(ctx, Rect::new(sx, by, 300.0, 52.0));
        }
        if !self.d.tutorial {
            if ctx.ui.plate_chip(&ctx.gfx, "res_retry", Rect::new(retry_x, by, 196.0, 52.0), t!("menus.retry"), false, acc) {
                self.retry = true;
            }
        } else {
            draw::text_t(&ctx.gfx, F::UiSemi, t!("menus.results.tut_keys"), vw / 2.0, vh - 40.0, 16.0, 0.16, TEXT_DIM, Align::Center);
        }
    }
}

/// PERFECT / GREAT / GOOD / MISS colours.
fn judge_color(i: usize) -> Color {
    [hex(0xff8fe6), hex(0x5ab8ff), hex(0x7ee36a), hex(0xff4d6a)][i.min(3)]
}

/// Steps across the whole song in the performance graph.
const STEPS: usize = 140;

/// How well each stretch of the song went (0..1 per step), for the performance graph (shorter
/// than `STEPS` when the run failed part-way).
fn performance_curve(timeline: &[(f32, Judge)]) -> Vec<f32> {
    const WIN: f32 = 0.035;
    let mut out = Vec::with_capacity(STEPS);
    let mut prev = 1.0;
    for i in 0..STEPS {
        let x = i as f32 / (STEPS - 1) as f32;
        let (mut sum, mut w) = (0.0, 0.0);
        for (tx, j) in timeline {
            let d = (tx - x).abs();
            if d < WIN {
                let wt = 1.0 - d / WIN;
                let v = match j {
                    Judge::Perfect => 1.0,
                    Judge::Great => 0.75,
                    Judge::Good => 0.45,
                    Judge::Miss => 0.0,
                };
                sum += v * wt;
                w += wt;
            }
        }
        let v = if w > 0.0 { sum / w } else { prev };
        out.push(v);
        prev = v;
    }
    // Past the last note of a failed run there is nothing to draw.
    if let Some((end, _)) = timeline.last() {
        let keep = ((end * (STEPS - 1) as f32).ceil() as usize + 1).min(STEPS);
        out.truncate(keep.max(2));
    }
    out
}

impl Results {
    /// TRACK CLEAR / FULL COMBO / ALL PERFECT / FAILED / TUTORIAL CLEAR.
    fn summary(&self) -> &'static str {
        if self.d.failed {
            t!("menus.results.failed")
        } else if self.d.full_combo && self.d.counts[1] == 0 && self.d.counts[2] == 0 {
            t!("menus.results.all_perfect")
        } else if self.d.full_combo {
            t!("menus.full_combo")
        } else if self.d.tutorial {
            t!("menus.results.tutorial_clear")
        } else {
            t!("menus.results.track_clear")
        }
    }

    /// The mods this run had on, as chips next to the difficulty.
    fn mod_labels(&self) -> Vec<String> {
        let m = &self.d.mods;
        let mut v = Vec::new();
        if m.auto {
            v.push(t!("menus.mods.auto").to_string());
        }
        if m.practice > 0 {
            v.push(t!("menus.mods.practice_pct", p = m.practice).to_string());
        } else if m.no_fail {
            v.push(t!("menus.mods.no_fail").to_string());
        }
        if m.mirror {
            v.push(t!("menus.mods.mirror").to_string());
        }
        v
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

/// The song UP NEXT offers after `d`: an official song with this difficulty, one not played
/// on it yet if there is any, the closest in tempo.
fn pick_next(ctx: &Ctx, d: &ResultData) -> Option<crate::song::SongEntry> {
    if d.tutorial {
        return None;
    }
    let di = d.diff.index();
    let cands: Vec<&crate::song::SongEntry> = ctx.lib.songs.iter().filter(|e| e.id != d.entry.id && !e.player && e.charts.get(di).is_some_and(|c| c.is_some())).collect();
    let played = |e: &crate::song::SongEntry| {
        let pre = format!("{}|{}|", e.id, di);
        ctx.scores.records.keys().any(|k| k.starts_with(&pre))
    };
    let fresh: Vec<&crate::song::SongEntry> = cands.iter().copied().filter(|e| !played(e)).collect();
    let pool = if fresh.is_empty() { cands } else { fresh };
    let bpm = d.entry.meta.bpm;
    pool.into_iter().min_by(|a, b| (a.meta.bpm - bpm).abs().partial_cmp(&(b.meta.bpm - bpm).abs()).unwrap_or(std::cmp::Ordering::Equal)).cloned()
}

impl Results {
    /// Start the UP NEXT song: at once when it's decoded, else through the loading card.
    fn play_next(&mut self, ctx: &mut Ctx, e: crate::song::SongEntry) -> Option<Box<dyn Scene>> {
        let d = self.d.diff;
        if ctx.play_queue.front() == Some(&e.id) {
            ctx.play_queue.pop_front();
        } else {
            ctx.play_queue.clear();
        }
        ctx.stop_preview(0.2);
        ctx.settings.last_song = Some(e.id.clone());
        ctx.settings.last_difficulty = d.index();
        ctx.settings.save();
        if let (Some(song), Some(chart)) = (ctx.cached(&e.id), e.load_chart(d)) {
            ctx.audio.set_lowpass(900.0, 0.4);
            return Some(Box::new(Game::new(ctx, Launch { entry: e, diff: d, chart, song, mods: self.d.mods, start_at: 0.0, return_to: None, tutorial: false })));
        }
        ctx.start_loading_music();
        super::game::LoadThenPlay::song(ctx, &e, d).map(|l| Box::new(l) as Box<dyn Scene>)
    }

    /// The UP NEXT card, bottom left (click = play).
    fn draw_up_next(&mut self, ctx: &mut Ctx) {
        let Some(e) = self.up_next.clone() else { return };
        let k = clamp01((self.t - STAMP_T - 0.3) / 0.4);
        if k <= 0.0 {
            return;
        }
        let cover = ctx.cover(&e);
        let g = &ctx.gfx;
        let r = Rect::new(90.0 - (1.0 - ease_out_cubic(k)) * 60.0, g.vh - 140.0, 560.0, 64.0);
        let over = r.contains(ctx.ui.mouse);
        let pts = super::shell::slant(r, 14.0);
        draw::poly(&pts, alpha(super::shell::PLATE, super::shell::PLATE.a * k));
        draw::outline(&pts, 1.5, alpha(e.accent(), (if over { 0.9 } else { 0.45 }) * k), true);
        if let Some(c) = &cover {
            draw_texture_ex(c, r.x + 16.0, r.y + 8.0, alpha(WHITE, k), DrawTextureParams { dest_size: Some(vec2(48.0, 48.0)), ..Default::default() });
        }
        let ready = ctx.cached(&e.id).is_some();
        let queued = ctx.play_queue.front() == Some(&e.id);
        let label = if queued {
            let i = ctx.queue_total.saturating_sub(ctx.play_queue.len()) + 1;
            t!("menus.results.up_next_queue", i = i, n = ctx.queue_total)
        } else {
            t!("menus.results.up_next").to_string()
        };
        draw::text_t(g, F::UiBold, &label, r.x + 78.0, r.y + 18.0, 12.0, 0.4, alpha(if ready { e.accent() } else { TEXT_DIM }, k), Align::Left);
        if let Some(left) = self.auto_next {
            let s = t!("menus.results.next_in", s = left.ceil().max(0.0) as u32);
            draw::text_t(g, F::UiBold, &s, r.x + r.w - 96.0, r.y + 18.0, 11.0, 0.3, alpha(TEXT_DIM, k), Align::Right);
            let f = clamp01(left / 8.0);
            draw_rectangle(r.x + 12.0, r.y + r.h - 4.0, (r.w - 40.0) * f, 3.0, alpha(e.accent(), 0.9 * k));
        }
        let title = draw::fit(g, F::UiBold, &format!("{} — {}", e.meta.title, e.meta.artist), 20.0, 0.02, r.w - 170.0);
        draw::text_t(g, F::UiBold, &title, r.x + 78.0, r.y + 42.0, 20.0, 0.02, alpha(WHITE, k), Align::Left);
        draw::keycap(g, r.x + r.w - 56.0, r.y + 32.0, "ENTER", 13.0, alpha(WHITE, 0.8 * k));
        if over && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            self.up_next_go = true;
        }
    }
}
