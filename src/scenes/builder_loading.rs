//! The Song Builder's start-up screen: choosing BUILDER boots TOKI STUDIO for 12–35 seconds (a
//! new length every time) before the explorer opens. The wordmark, a progress bar that stalls
//! and bursts the way real loading does, a log of steps that tick off with the library's real
//! numbers and names, a percentage. Not skippable (the quit shortcuts still work) and silent.
//!
//! The time isn't only for show: every song's cover art is decoded on a worker thread and
//! uploaded a couple per frame (covers that must be drawn first are queued the usual way), and
//! the song you last worked on is decoded and analysed on another, so the explorer shows every
//! cover at once and EDIT CHART opens that song straight away.

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::scenes::studio::icons::{self, Icon};
use crate::scenes::studio::kit::{self, HAIR, HAIR_HI, PANEL};
use crate::song::{load_async, LoadHandle, SongEntry};
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// The steps in the log, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Index,
    Charts,
    Covers,
    Waveforms,
    Whisper,
    Audio,
    Autosaves,
    Explorer,
}

impl Step {
    const ALL: [Step; 8] = [Step::Index, Step::Charts, Step::Covers, Step::Waveforms, Step::Whisper, Step::Audio, Step::Autosaves, Step::Explorer];

    fn label(self) -> &'static str {
        match self {
            Step::Index => t!("editor.load.index"),
            Step::Charts => t!("editor.load.charts"),
            Step::Covers => t!("editor.load.covers"),
            Step::Waveforms => t!("editor.load.waveforms"),
            Step::Whisper => t!("editor.load.whisper"),
            Step::Audio => t!("editor.load.audio"),
            Step::Autosaves => t!("editor.load.autosaves"),
            Step::Explorer => t!("editor.load.explorer"),
        }
    }

    /// (share of the bar, share of the time before the random spread).
    fn weight(self) -> (f32, f32) {
        match self {
            Step::Index => (0.06, 1.0),
            Step::Charts => (0.15, 1.6),
            Step::Covers => (0.12, 1.3),
            Step::Waveforms => (0.17, 2.0),
            Step::Whisper => (0.27, 3.4),
            Step::Audio => (0.08, 0.9),
            Step::Autosaves => (0.07, 0.9),
            Step::Explorer => (0.08, 0.8),
        }
    }
}

/// xorshift64*: small, seedable (QA shots repeat), plenty for a progress bar.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.max(1))
    }
    /// 0..1
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

/// The bar's course: keyframes (seconds, progress) from (0, 0) to (total, 1), eased between,
/// and where on the bar each step starts and ends.
struct Plan {
    keys: Vec<(f32, f32)>,
    steps: Vec<(f32, f32)>,
}

impl Plan {
    fn new(rng: &mut Rng, total: f32) -> Plan {
        let mut segs: Vec<(f32, f32)> = Vec::new();
        let mut steps = Vec::new();
        let mut p = 0.0;
        for s in Step::ALL {
            let (pw, tw) = s.weight();
            steps.push((p, p + pw));
            p += pw;
            let t_step = tw * rng.range(0.55, 1.6);
            // One to three pieces per step: one may stall (hardly moves for a while), one may
            // burst (a lot at once). Loading the model always stalls somewhere.
            let n = if s == Step::Whisper { 3 } else { 1 + (rng.next() * 2.999) as usize };
            let mut dp: Vec<f32> = (0..n).map(|_| rng.range(0.25, 1.0)).collect();
            let mut dt: Vec<f32> = (0..n).map(|_| rng.range(0.25, 1.0)).collect();
            if n > 1 && (s == Step::Whisper || rng.next() < 0.6) {
                let k = (rng.next() * n as f32) as usize % n;
                dp[k] = 0.02;
                dt[k] *= 2.2;
            }
            if n > 1 && rng.next() < 0.5 {
                let k = (rng.next() * n as f32) as usize % n;
                dt[k] *= 0.2;
                dp[k] = dp[k].max(0.3) * 1.8;
            }
            let (sp, st) = (dp.iter().sum::<f32>(), dt.iter().sum::<f32>());
            segs.extend(dp.iter().zip(&dt).map(|(a, b)| (b / st * t_step, a / sp * pw)));
        }
        let k = total / segs.iter().map(|s| s.0).sum::<f32>();
        let mut keys = vec![(0.0, 0.0)];
        let (mut t, mut p) = (0.0, 0.0);
        for (dt, dp) in segs {
            t += dt * k;
            p += dp;
            keys.push((t, p.min(1.0)));
        }
        if let Some(last) = keys.last_mut() {
            *last = (total, 1.0);
        }
        Plan { keys, steps }
    }

    /// Progress at `t` seconds: eased within each piece (it slows into every keyframe and
    /// picks up again), so it never moves at an even pace.
    fn at(&self, t: f32) -> f32 {
        for w in self.keys.windows(2) {
            let ((t0, p0), (t1, p1)) = (w[0], w[1]);
            if t < t1 {
                return p0 + (p1 - p0) * smoothstep(t0, t1, t);
            }
        }
        1.0
    }

    /// The step running at progress `p`, and how far into it (0..1).
    fn step(&self, p: f32) -> (usize, f32) {
        let i = self.steps.iter().position(|(_, b)| p < *b).unwrap_or(self.steps.len() - 1);
        let (a, b) = self.steps[i];
        (i, clamp01((p - a) / (b - a)))
    }
}

/// One song, as the log names it.
struct Song {
    id: String,
    title: String,
    folder: String,
}

pub struct BuilderLoading {
    t: f32,
    total: f32,
    plan: Plan,
    songs: Vec<Song>,
    packages: usize,
    charts: usize,
    hand: usize,
    /// Titles of the songs with a Studio autosave.
    autosaves: Vec<String>,
    /// The song decoded ahead (the one last worked on).
    warm: Option<(LoadHandle, String)>,
    warm_title: String,
    warm_done: bool,
    /// Covers coming from the worker thread (None: the song has no saved art to decode).
    covers: Option<Receiver<(SongEntry, Option<Image>)>>,
    left: bool,
}

impl BuilderLoading {
    pub fn new(ctx: &mut Ctx) -> BuilderLoading {
        let mut seed = [0u8; 8];
        let seed = if getrandom::fill(&mut seed).is_ok() { u64::from_le_bytes(seed) } else { now_unix() ^ 0x9e37_79b9 };
        BuilderLoading::with_seed(ctx, seed, 0.0)
    }

    fn with_seed(ctx: &mut Ctx, seed: u64, start: f32) -> BuilderLoading {
        let mut rng = Rng::new(seed);
        let total = rng.range(12.0, 35.0);
        let plan = Plan::new(&mut rng, total);
        let open: Vec<&SongEntry> = ctx.lib.songs.iter().filter(|e| !e.protected()).collect();
        let songs: Vec<Song> =
            open.iter().map(|e| Song { id: e.id.clone(), title: e.meta.title.clone(), folder: e.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }).collect();
        let charts = open.iter().map(|e| e.charts[..4].iter().filter(|c| c.is_some()).count()).sum();
        let hand = open.iter().map(|e| e.authors[..4].iter().filter(|a| a.is_some()).count()).sum();
        let autosaves = std::fs::read_dir(crate::song::data_dir().join("studio-autosave"))
            .map(|rd| rd.filter_map(|f| f.ok()?.path().file_stem().map(|s| s.to_string_lossy().to_string())).filter_map(|id| ctx.lib.find(&id).map(|e| e.meta.title.clone())).collect())
            .unwrap_or_default();
        // The song the explorer will select: its colours now, its audio decoded meanwhile.
        let last = ctx.settings.last_song.clone().and_then(|id| ctx.lib.find(&id).cloned()).filter(|e| !e.protected()).or_else(|| open.first().map(|e| (*e).clone()));
        let mut warm = None;
        let mut warm_title = String::new();
        let mut warm_done = false;
        if let Some(e) = &last {
            ctx.stage.set_colors(e.accent(), e.accent2());
            warm_title = e.meta.title.clone();
            warm_done = ctx.cached(&e.id).is_some();
            if !warm_done {
                warm = Some((load_async(e), e.id.clone()));
            }
        }
        let packages = ctx.lib.songs.len() - open.len();
        let todo: Vec<SongEntry> = open.into_iter().filter(|e| ctx.covers_get(&e.id).is_none()).cloned().collect();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for e in todo {
                let img = crate::gfx::cover::decode(&e);
                if tx.send((e, img)).is_err() {
                    return;
                }
            }
        });
        BuilderLoading { t: start, total, plan, songs, packages, charts, hand, autosaves, warm, warm_title, warm_done, covers: Some(rx), left: false }
    }

    /// What a finished step says it did.
    fn done_detail(&self, ctx: &Ctx, s: Step) -> String {
        let n = self.songs.len();
        match s {
            Step::Index if self.packages > 0 => format!("{} · {}", tn!("editor.ex.n_songs", n), tn!("editor.load.n_packages", self.packages)),
            Step::Index => tn!("editor.ex.n_songs", n),
            Step::Charts => tn!("editor.load.n_charts", self.charts, hand = self.hand),
            Step::Covers => tn!("editor.load.n_covers", n),
            Step::Waveforms if self.warm_done => t!("editor.load.ready_title", title = self.warm_title),
            Step::Waveforms => tn!("editor.ex.n_songs", n),
            Step::Whisper if crate::lyrics::model_bundled() => t!("editor.load.whisper_ready").into(),
            Step::Whisper => t!("editor.load.whisper_none").into(),
            Step::Audio => {
                let khz = ctx.audio.out_rate as f32 / 1000.0;
                format!("{} kHz · stereo", if khz.fract() == 0.0 { format!("{khz:.0}") } else { format!("{khz:.1}") })
            }
            Step::Autosaves => match self.autosaves.len() {
                0 => t!("editor.load.nothing").into(),
                1 => t!("editor.load.found_one", name = self.autosaves[0]),
                k => t!("editor.load.found", n = k),
            },
            Step::Explorer => String::new(),
        }
    }

    /// The running step's counter (right of its log line) and the line under the bar.
    fn live(&self, ctx: &Ctx, s: Step, u: f32) -> (String, String) {
        let n = self.songs.len().max(1);
        let song = |k: usize| self.songs.get(k.min(n - 1));
        match s {
            Step::Index => {
                let k = (u * n as f32) as usize;
                (format!("{} / {}", (k + 1).min(n), self.songs.len()), song(k).map(|x| format!("{}/song.json", x.folder)).unwrap_or_default())
            }
            Step::Charts => {
                let k = (u * (n * 4) as f32) as usize;
                let d = Difficulty::from_index(k % 4);
                (format!("{} / {}", (k * self.charts / (n * 4)).min(self.charts), self.charts), song(k / 4).map(|x| format!("{}/{}", x.folder, d.file())).unwrap_or_default())
            }
            Step::Covers => {
                let have = self.songs.iter().filter(|x| ctx.covers_get(&x.id).is_some()).count();
                let k = (u * n as f32) as usize;
                (format!("{have} / {}", self.songs.len()), song(k).map(|x| x.title.clone()).unwrap_or_default())
            }
            Step::Waveforms => match &self.warm {
                Some((h, _)) => (format!("{:.0}%", h.progress() * 100.0), t!("editor.load.decoding", title = self.warm_title)),
                None => ((if self.warm_done { t!("editor.load.ready") } else { "" }).into(), t!("editor.load.spectrum", title = self.warm_title)),
            },
            Step::Whisper => (String::new(), if crate::lyrics::model_bundled() { t!("editor.load.whisper_model").into() } else { t!("editor.load.whisper_missing").into() }),
            Step::Audio => (String::new(), t!("editor.load.output", hz = ctx.audio.out_rate)),
            Step::Autosaves => {
                let k = (u * self.autosaves.len() as f32) as usize;
                (String::new(), self.autosaves.get(k).map(|t| format!("studio-autosave · {t}")).unwrap_or_else(|| "studio-autosave".into()))
            }
            Step::Explorer => (String::new(), t!("editor.load.explorer_line").into()),
        }
    }
}

impl Scene for BuilderLoading {
    fn name(&self) -> &'static str {
        "builderload"
    }

    fn draw_bg(&mut self, _ctx: &mut Ctx) {
        clear_background(crate::scenes::studio::BG);
    }

    fn song_time(&self) -> Option<f64> {
        Some(self.t as f64)
    }

    fn presence(&self, _ctx: &Ctx) -> Option<crate::presence::State> {
        Some(crate::presence::State::Charting { song: None })
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        // Silent, like the Song Builder itself.
        if ctx.preview_active() {
            ctx.stop_preview(0.8);
        }
        self.t += ctx.dt;
        // Two covers a frame onto the GPU; art that has to be drawn goes into the usual queue.
        if let Some(rx) = &self.covers {
            for _ in 0..2 {
                match rx.try_recv() {
                    Ok((e, Some(img))) => ctx.put_cover(&e.id, &img),
                    Ok((e, None)) => {
                        ctx.cover(&e);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.covers = None;
                        break;
                    }
                }
            }
        }
        if let Some((h, _)) = &mut self.warm {
            if let Some(r) = h.poll().cloned() {
                if let Ok(s) = r {
                    ctx.put_cache(s);
                    self.warm_done = true;
                }
                self.warm = None;
            }
        }
        // Full bar, a beat to read it, then a quiet fade into the explorer.
        if self.t >= self.total + 0.45 && !self.left {
            self.left = true;
            let next = Box::new(super::editor::EditorHub::new(ctx));
            ctx.go_quiet(next);
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let a = clamp01(self.t / 0.6);
        let p = self.plan.at(self.t.min(self.total));
        let (cur, u) = self.plan.step(p);
        let cur = if p >= 1.0 { Step::ALL.len() } else { cur };
        let g = &ctx.gfx;
        let cx = vw / 2.0;
        // A low light behind the wordmark.
        g.additive(true);
        draw::glow_raw(g, vec2(cx, vh * 0.3), vh * 0.55, alpha(acc, 0.05 * a));
        g.additive(false);
        crate::logo::draw_logo(g, 0, vec2(cx, vh * 0.285), 0.4, clamp01(self.t / 1.4), ctx.time, 0.0, acc, ctx.stage.accent2);
        draw::text_t(g, F::UiBold, "STUDIO", cx, vh * 0.285 + 96.0, 22.0, 1.1, alpha(TEXT, a), Align::Center);
        let sub = format!("Song Builder · {}", env!("CARGO_PKG_VERSION"));
        draw::text_t(g, F::Ui, &sub, cx, vh * 0.285 + 128.0, 14.0, 0.04, alpha(TEXT_DIM, a), Align::Center);

        // The bar.
        let w = 760.0;
        let x0 = cx - w / 2.0;
        let by = vh * 0.5;
        let label = Step::ALL.get(cur).map(|s| format!("{}…", s.label())).unwrap_or_else(|| t!("editor.load.done").into());
        draw::text_t(g, F::UiSemi, &label, x0, by - 22.0, 17.0, 0.02, alpha(TEXT, a), Align::Left);
        draw::text_t(g, F::UiBold, &format!("{}%", (p * 100.0).floor() as u32), x0 + w, by - 22.0, 17.0, 0.04, alpha(TEXT, a), Align::Right);
        draw_rectangle(x0, by, w, 4.0, alpha(WHITE, 0.07 * a));
        draw_rectangle(x0, by, w * p, 4.0, alpha(acc, a));
        if p < 1.0 {
            // A sheen running along the filled part, and a bright head.
            let sx = x0 + (self.t * 0.6).fract() * (w * p + 160.0) - 80.0;
            let l = (sx - 60.0).max(x0);
            let r = (sx + 60.0).min(x0 + w * p);
            if r > l {
                draw::grad_h(Rect::new(l, by, (r - l) / 2.0, 4.0), alpha(WHITE, 0.0), alpha(WHITE, 0.35 * a));
                draw::grad_h(Rect::new(l + (r - l) / 2.0, by, (r - l) / 2.0, 4.0), alpha(WHITE, 0.35 * a), alpha(WHITE, 0.0));
            }
            g.additive(true);
            draw::glow_raw(g, vec2(x0 + w * p, by + 2.0), 18.0, alpha(acc, 0.5 * a));
            g.additive(false);
        }
        let step = Step::ALL.get(cur).copied();
        let line = step.map(|s| self.live(ctx, s, u).1).unwrap_or_default();
        let line = draw::fit(g, F::Mono, &line, 12.0, 0.0, w - 140.0);
        draw::text_t(g, F::Mono, &line, x0, by + 24.0, 12.0, 0.0, alpha(TEXT_DIM, a), Align::Left);
        let of = t!("editor.load.step", k = (cur + 1).min(Step::ALL.len()), n = Step::ALL.len());
        draw::text_t(g, F::Ui, &of, x0 + w, by + 24.0, 12.0, 0.0, alpha(TEXT_FAINT, a), Align::Right);

        // The log.
        let row = 34.0;
        let lr = Rect::new(x0, by + 56.0, w, row * Step::ALL.len() as f32 + 20.0);
        draw_rectangle(lr.x, lr.y, lr.w, lr.h, alpha(PANEL, 0.8 * a));
        kit::hair(lr, alpha(HAIR, a));
        for (i, s) in Step::ALL.iter().enumerate() {
            let cy = lr.y + 10.0 + row * (i as f32 + 0.5);
            let ix = lr.x + 26.0;
            let (lc, dc) = if i < cur {
                (TEXT_DIM, TEXT_DIM)
            } else if i == cur {
                (TEXT, TEXT)
            } else {
                (TEXT_FAINT, TEXT_FAINT)
            };
            if i < cur {
                icons::draw(Icon::Check, vec2(ix, cy), 15.0, alpha(MINT, 0.75 * a));
            } else if i == cur {
                let s0 = ctx.time * 5.0;
                draw::arc(vec2(ix, cy), 6.5, 2.0, s0, s0 + 4.4, alpha(acc, a), 24);
                draw_rectangle(lr.x + 1.0, cy - row / 2.0 + 2.0, 2.0, row - 4.0, alpha(acc, a));
            } else {
                draw::ring(vec2(ix, cy), 4.0, 1.2, alpha(HAIR_HI, a), 16);
            }
            draw::text_t(g, F::UiSemi, s.label(), lr.x + 46.0, cy + 1.0, 15.0, 0.02, alpha(lc, a), Align::Left);
            let detail = if i < cur {
                self.done_detail(ctx, *s)
            } else if i == cur {
                self.live(ctx, *s, u).0
            } else {
                String::new()
            };
            let detail = draw::fit(g, F::Ui, &detail, 13.0, 0.0, w * 0.45);
            draw::text_t(g, F::Ui, &detail, lr.x + lr.w - 18.0, cy + 1.0, 13.0, 0.0, alpha(dc, a), Align::Right);
        }
        // Build line, like any tool's splash.
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let foot = format!("toki {} · {} · {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, tn!("editor.load.threads", threads));
        draw::text_t(g, F::Mono, &foot, 28.0, vh - 28.0, 11.0, 0.0, alpha(TEXT_FAINT, a), Align::Left);
        draw::text_t(g, F::Mono, "tokigame.com", vw - 28.0, vh - 28.0, 11.0, 0.0, alpha(TEXT_FAINT, a), Align::Right);
    }
}

/// QA (`--shot builderload`): the loading screen. Env: TOKI_SHOT_START (seconds already gone,
/// default 0), TOKI_SHOT_SEED (the random course; default 7). With TOKI_SHOT_AT its clock is
/// the shot time.
pub fn debug_scene(ctx: &mut Ctx) -> Box<dyn Scene> {
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok());
    let seed = env("TOKI_SHOT_SEED").map(|v| v as u64).unwrap_or(7);
    let s = BuilderLoading::with_seed(ctx, seed, env("TOKI_SHOT_START").unwrap_or(0.0) as f32);
    if let Some(e) = ctx.settings.last_song.clone().and_then(|id| ctx.lib.find(&id).cloned()) {
        ctx.stage.snap_colors(e.accent(), e.accent2());
    }
    Box::new(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_last_as_long_as_asked_and_never_go_back() {
        for seed in 1..200u64 {
            let mut rng = Rng::new(seed);
            let total = rng.range(12.0, 35.0);
            assert!((12.0..=35.0).contains(&total));
            let plan = Plan::new(&mut rng, total);
            assert_eq!(plan.keys.last().copied(), Some((total, 1.0)));
            let mut last = 0.0;
            let mut t = 0.0;
            while t <= total + 0.1 {
                let p = plan.at(t);
                assert!(p >= last - 1e-6 && p <= 1.0, "seed {seed}: {p} after {last} at {t}");
                last = p;
                t += 0.05;
            }
            assert_eq!(plan.at(total + 1.0), 1.0);
        }
    }

    #[test]
    fn plans_are_uneven() {
        // Somewhere the bar crawls and somewhere it jumps: per second, the fastest stretch is
        // many times the slowest.
        let mut rng = Rng::new(42);
        let plan = Plan::new(&mut rng, 20.0);
        let speeds: Vec<f32> = plan.keys.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
        let (lo, hi) = speeds.iter().fold((f32::MAX, 0.0f32), |(l, h), s| (l.min(*s), h.max(*s)));
        assert!(hi > lo * 10.0, "{lo} .. {hi}");
    }

    #[test]
    fn steps_cover_the_bar() {
        let mut rng = Rng::new(3);
        let plan = Plan::new(&mut rng, 15.0);
        assert_eq!(plan.step(0.0).0, 0);
        assert_eq!(plan.step(0.999).0, Step::ALL.len() - 1);
        assert!((plan.steps.last().unwrap().1 - 1.0).abs() < 1e-4);
    }
}
