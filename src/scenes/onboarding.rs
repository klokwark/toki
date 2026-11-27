//! The first-run setup (0.4.1), right after the intro's notices: language, account, sound
//! output, mouse sensitivity, timing, Discord, the tutorial. Seven short steps in the main
//! menu's look (scenes/home.rs): big thin titles, small caps labels behind a diamond, dark
//! slanted plates. Every element snaps in after the one before with a soft rising tick; a step
//! flies out before the next one comes in (from the right going on, from the left going back).
//!
//! The songs keep downloading behind it (a quiet line in the top-right corner). There's no
//! menu music: it starts when the setup ends, in the main menu (or the tutorial).
//!
//! It runs once (`Settings::onboarded`, missing in older settings files, so every install goes
//! through it once after updating) or with `--onboarding`. The login and calibration screens
//! open inside it (`Login::for_onboarding`, `Calibrate::for_onboarding`) and come back to it.
//!
//! Keys / controller: arrows move, Enter / Space choose, Esc / BACK go a step back.
//!
//! QA: `--shot onboarding` with `TOKI_ONB_STEP=1..7` (or `login`, `calibrate`, `wait`) picks
//! what shows; `--record` with `TOKI_REC_ONBOARDING=1` plays the whole setup by itself (`Demo`).

use std::sync::atomic::{AtomicBool, Ordering};

use super::calibrate::Calibrate;
use super::login::{self, Login};
use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::i18n::{self, Lang};
use crate::input::is_key_pressed;
use crate::online::Status;
use crate::sfx::Sfx;
use crate::song::DlPhase;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

static FORCE: AtomicBool = AtomicBool::new(false);

/// `--onboarding`: this start goes through the setup even when it's done.
pub fn force() {
    FORCE.store(true, Ordering::Relaxed);
}

/// Does the intro lead into the setup (instead of the boot screen)? Phones keep their own
/// first run (the tutorial question on the title screen).
pub fn wanted(ctx: &Ctx) -> bool {
    !crate::mobile::active() && (FORCE.load(Ordering::Relaxed) || !ctx.settings.onboarded)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Language,
    Account,
    Audio,
    Mouse,
    Timing,
    Discord,
    Tutorial,
}

const STEPS: [Step; 7] = [Step::Language, Step::Account, Step::Audio, Step::Mouse, Step::Timing, Step::Discord, Step::Tutorial];

impl Step {
    fn label(self) -> &'static str {
        match self {
            Step::Language => t!("core.onboarding.sec.language"),
            Step::Account => t!("core.onboarding.sec.account"),
            Step::Audio => t!("core.onboarding.sec.audio"),
            Step::Mouse => t!("core.onboarding.sec.mouse"),
            Step::Timing => t!("core.onboarding.sec.timing"),
            Step::Discord => t!("core.onboarding.sec.discord"),
            Step::Tutorial => t!("core.onboarding.sec.tutorial"),
        }
    }
}

/// The setup's colours (no song sets them yet): a calm teal and blue, as in the main menu.
const TEAL: Color = hex(0x43c9b8);
const BLUE: Color = hex(0x5b8cff);
const ORANGE: Color = hex(0xf0a640);
const SLATE: Color = hex(0x8f9bb3);
const GREEN: Color = hex(0x3fbf8f);
/// Body text and quiet labels: neutral greys (the theme's dim text leans violet).
const DIM: Color = hex(0xa9adba);
const FAINT: Color = hex(0x6a6e7c);
/// The main menu's plates (home.rs): the slant and the flat, cool near-black.
const SKEW: f32 = 40.0;
const PLATE: Color = Color { r: 0.085, g: 0.08, b: 0.12, a: 0.93 };
/// How far the mouse travels for the paddle to go edge to edge at 1.00x: the lane's width at
/// the paddle in a song (game.rs: 2 × FOCAL / CAM_BACK, in virtual units).
const SPAN: f32 = 2.0 * 760.0 / 1.75;
/// The mouse sensitivity slider (the same range as Settings → GAMEPLAY).
const SENS: (f32, f32, f32) = (0.5, 2.0, 0.05);
/// Device plates shown at once (the rest scroll).
const DEV_ROWS: usize = 5;
/// A step flying out, and a login / calibration screen sliding out.
const OUT: f32 = 0.34;
const SUB_IN: f32 = 0.4;
const SUB_OUT: f32 = 0.18;

/// TEST SOUND (here and in Settings → AUDIO): a chord on the left, then on the right, then a
/// lower one in the middle, so you hear which output plays and that both sides work. Its own
/// tones, straight to the mixer: the menu's sound effects are switched off until Toki's sound
/// pack is in (sfx.rs `silenced`), and a test has to be heard.
#[derive(Default)]
pub struct SoundTest {
    t: Option<f32>,
    /// The two chords (high, low), made once.
    tones: Option<[std::sync::Arc<crate::audio::SoundBuffer>; 2]>,
}

impl SoundTest {
    /// When the right side and the middle come in, and when it's over.
    const RIGHT: f32 = 0.55;
    const BOTH: f32 = 1.1;
    const END: f32 = 2.4;

    pub fn start(&mut self) {
        self.t = Some(0.0);
    }

    /// Seconds since it started, while it plays.
    pub fn at(&self) -> Option<f32> {
        self.t
    }

    /// Every frame: plays each part as its time comes.
    pub fn tick(&mut self, ctx: &Ctx) {
        let Some(before) = self.t else { return };
        let now = before + ctx.dt;
        let crossed = |at: f32| (before < at || (at == 0.0 && before == 0.0)) && now >= at;
        let [high, low] = self.tones.get_or_insert_with(|| {
            let rate = ctx.audio.out_rate;
            [std::sync::Arc::new(chord(&[523.25, 659.25, 783.99], 0.5, rate)), std::sync::Arc::new(chord(&[261.63, 392.0, 523.25], 0.9, rate))]
        });
        let vol = 0.7;
        if crossed(0.0) {
            ctx.audio.play_sfx(high, vol, -0.9, 1.0);
        }
        if crossed(Self::RIGHT) {
            ctx.audio.play_sfx(high, vol, 0.9, 1.0);
        }
        if crossed(Self::BOTH) {
            ctx.audio.play_sfx(low, vol, 0.0, 1.0);
        }
        self.t = (now < Self::END).then_some(now);
    }
}

/// A soft bell-like chord: `freqs` together, a quick attack and a long fade.
fn chord(freqs: &[f32], len: f32, rate: u32) -> crate::audio::SoundBuffer {
    let n = (len * rate as f32) as usize;
    let mut samples = Vec::with_capacity(n * 2);
    let tau = std::f32::consts::TAU;
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let env = (1.0 - (-t * 400.0).exp()) * (-t * 5.0).exp() * clamp01((len - t) / 0.05);
        let v: f32 = freqs.iter().map(|f| (t * f * tau).sin() + 0.25 * (t * f * 2.0 * tau).sin()).sum::<f32>() * env * 0.22;
        samples.push(v);
        samples.push(v);
    }
    crate::audio::SoundBuffer { samples, rate }
}

/// What a plate does.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Choice {
    Lang(Lang),
    Continue,
    LogIn,
    Guest,
    Switch,
    /// 0 = the system default, then the devices in list order.
    Device(usize),
    Test,
    Calibrate,
    Skip,
    Again,
    Yes,
    No,
}

/// A slanted plate (home.rs' look): where it sits, its title and small caps line.
struct Plate {
    choice: Choice,
    r: Rect,
    title: String,
    sub: String,
    size: f32,
    /// The solid line underneath.
    edge: Color,
    /// In use (the language, the device): a small filled diamond at its right end.
    mark: bool,
    /// Faded out of a scrolling list (0..1 visible).
    vis: f32,
}

/// What comes when the current step has flown out.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Next {
    Step(usize),
    Login,
    Calibrate,
    Finish { tutorial: bool },
}

/// A full screen running inside the setup.
enum Sub {
    Login(Box<Login>),
    Calibrate(Box<Calibrate>),
}

pub struct Onboarding {
    step: usize,
    /// Time since the step started coming in.
    t: f32,
    /// Time since the setup opened (the top bar and the step diamonds drop in once).
    life: f32,
    /// Leaving the step: (time, direction: 1 on, -1 back, what then).
    exit: Option<(f32, f32, Next)>,
    /// Which way the step came in (1 from the right, -1 from the left).
    dir: f32,
    /// Entrance ticks played.
    ticks: usize,
    /// Elements on the step (label, title, text, plates, the panel's parts).
    elems: usize,
    sel: usize,
    anim: Vec<f32>,
    press: Vec<f32>,
    /// Plate hit areas from the last draw (index, rect).
    hits: Vec<(usize, Rect)>,
    hot: Option<usize>,
    back_click: bool,
    /// Since the language last changed: the texts ripple in again.
    relang: f32,
    /// The system's language (its plate says so).
    sys_lang: Lang,
    /// Account step: which version shows (0 guest, 1 checking, 2 logged in); a change snaps it in again.
    account_kind: u8,
    /// Sound outputs (audio.rs `device_list`), first scroll row, the last switch's message.
    devices: Option<(Vec<String>, Option<String>)>,
    dev_scroll: f32,
    dev_target: f32,
    audio_msg: Option<(String, Color)>,
    /// TEST SOUND (left, right, both).
    test: SoundTest,
    /// Mouse step: the paddle (-1..1), the slider being dragged, the lane edges lighting up.
    paddle: f32,
    drag: bool,
    edge: [f32; 2],
    /// The offset the calibration set.
    calibrated: Option<f32>,
    /// Tutorial: said yes while its song is still downloading; it couldn't be had.
    tut_wait: bool,
    tut_failed: bool,
    sub: Option<Sub>,
    sub_t: f32,
    sub_exit: Option<f32>,
    /// Where the setup goes when the screen inside it closes, and which way.
    after_sub: (Next, f32),
    /// The step-diamonds row eases to the current step.
    dots: f32,
    /// Seconds since the song download finished (its corner line fades out).
    dl_done_t: f32,
    /// Handed the next scene over (the transition keeps updating this one).
    left: bool,
    prefetched: bool,
    /// QA (`TOKI_ONB_STEP=wait`): the tutorial song counts as still downloading.
    qa_no_tutorial: bool,
    demo: Option<Demo>,
}

/// The left column's top-left (the small caps label).
fn origin(vh: f32) -> Vec2 {
    vec2(150.0, vh / 2.0 - 330.0)
}

/// The right column's left edge.
fn right_x(vw: f32) -> f32 {
    vw - 860.0
}

/// The mouse step's lane: centre x, far and near edge y.
fn lane(vw: f32, vh: f32) -> (f32, f32, f32) {
    let o = origin(vh);
    (vw / 2.0, o.y + 278.0, o.y + 532.0)
}

/// The mouse step's slider track.
fn slider_rect(vw: f32, vh: f32) -> Rect {
    let (cx, _, near) = lane(vw, vh);
    Rect::new(cx - 300.0, near + 146.0, 600.0, 0.0)
}

fn acct_kind(ctx: &Ctx) -> u8 {
    match ctx.account.status {
        Status::Online | Status::Offline => 2,
        Status::Checking => 1,
        Status::Idle | Status::LoggedOut => 0,
    }
}

impl Onboarding {
    pub fn new(ctx: &mut Ctx) -> Onboarding {
        // The language list shows 日本語: the Japanese faces now, not on the first frame.
        ctx.gfx.fonts.warm_jp();
        if ctx.settings.language.is_empty() {
            i18n::set(i18n::detect());
        }
        // No song plays yet: the menu's calm colours instead of the stage's default.
        ctx.stage.snap_colors(TEAL, BLUE);
        // The output list takes a moment on some systems: start looking now.
        crate::audio::device_list(false);
        ctx.account.start_check();
        let mut o = Onboarding::base(ctx, 0);
        o.sel = o.default_sel(ctx);
        // QA: TOKI_ONB_STEP=1..7 opens that step (login / calibrate: those screens; wait: the
        // tutorial waiting for its song).
        match std::env::var("TOKI_ONB_STEP").ok().as_deref() {
            Some("login") => o.open_sub(ctx, Next::Login),
            Some("calibrate") => o.open_sub(ctx, Next::Calibrate),
            Some("wait") => {
                o.goto(ctx, 6, 1.0);
                o.tut_wait = true;
                o.qa_no_tutorial = true;
            }
            Some(n) => {
                if let Ok(n) = n.parse::<usize>() {
                    o.goto(ctx, n.clamp(1, STEPS.len()) - 1, 1.0);
                }
            }
            None => {}
        }
        o
    }

    /// Step `step` with nothing chosen yet (no side effects).
    fn base(ctx: &Ctx, step: usize) -> Onboarding {
        Onboarding {
            step,
            t: 0.0,
            life: 0.0,
            exit: None,
            dir: 1.0,
            ticks: 0,
            elems: 1,
            sel: 0,
            anim: Vec::new(),
            press: Vec::new(),
            hits: Vec::new(),
            hot: None,
            back_click: false,
            relang: 10.0,
            sys_lang: i18n::detect(),
            account_kind: acct_kind(ctx),
            devices: crate::audio::device_list(false),
            dev_scroll: 0.0,
            dev_target: 0.0,
            audio_msg: None,
            test: SoundTest::default(),
            paddle: 0.0,
            drag: false,
            edge: [0.0; 2],
            calibrated: None,
            tut_wait: false,
            tut_failed: false,
            sub: None,
            sub_t: 0.0,
            sub_exit: None,
            after_sub: (Next::Step(0), 1.0),
            dots: 0.0,
            dl_done_t: 0.0,
            left: false,
            prefetched: false,
            qa_no_tutorial: false,
            demo: None,
        }
    }

    /// The recording's version: it plays itself through (`Demo`).
    pub fn demo(ctx: &mut Ctx) -> Onboarding {
        let mut o = Onboarding::new(ctx);
        o.demo = Some(Demo::default());
        o
    }

    fn cur(&self) -> Step {
        STEPS[self.step.min(STEPS.len() - 1)]
    }

    /// Entrance of element `i` (in order of appearance): 0..1, and back down while leaving.
    fn enter(&self, i: usize) -> f32 {
        let k = clamp01((self.t - 0.06 - i as f32 * 0.055) / 0.42);
        match self.exit {
            // Out one after the other too, all gone by the time the next step comes.
            Some((e, _, _)) => {
                let stagger = (0.12 / self.elems.max(1) as f32).min(0.025);
                k.min(1.0 - ease_in_cubic(clamp01((e - i as f32 * stagger) / 0.2)))
            }
            None => k,
        }
    }

    /// Sideways offset of an element at entrance `k`: in from the side the step comes from,
    /// out to the side it leaves to.
    fn slide(&self, k: f32) -> f32 {
        let e = 1.0 - ease_out_back(k);
        match self.exit {
            Some((_, d, _)) => -e * 120.0 * d,
            None => e * 90.0 * self.dir,
        }
    }

    /// The texts ripple in again after a language change: (alpha, x offset) for element `i`.
    fn ripple(&self, i: usize) -> (f32, f32) {
        let x = self.relang - i as f32 * 0.035;
        (clamp01(x / 0.18), (1.0 - ease_out_back(clamp01(x / 0.34))) * 26.0)
    }

    fn default_sel(&self, ctx: &Ctx) -> usize {
        let plates = self.plates(ctx);
        match self.cur() {
            Step::Language => plates.iter().position(|p| p.choice == Choice::Lang(i18n::current())).unwrap_or(0),
            Step::Audio => plates.iter().position(|p| p.mark).unwrap_or(0),
            _ => 0,
        }
    }

    /// Show step `i`, coming in from `dir`.
    fn goto(&mut self, ctx: &Ctx, i: usize, dir: f32) {
        self.step = i.min(STEPS.len() - 1);
        self.t = 0.0;
        self.ticks = 0;
        self.dir = dir;
        self.exit = None;
        self.anim.clear();
        self.press.clear();
        self.hits.clear();
        self.hot = None;
        self.drag = false;
        self.test = SoundTest::default();
        self.account_kind = acct_kind(ctx);
        if self.cur() == Step::Audio {
            // Headphones plugged in since the start show up too.
            crate::audio::device_list(true);
        }
        if self.cur() != Step::Tutorial {
            self.tut_wait = false;
            self.tut_failed = false;
        }
        self.sel = self.default_sel(ctx);
    }

    /// Leave the step: it flies out, then `next` comes.
    fn leave(&mut self, ctx: &Ctx, next: Next, dir: f32) {
        if self.exit.is_some() {
            return;
        }
        if dir > 0.0 {
            ctx.play(Sfx::UiSelect);
            ctx.play(Sfx::UiSwipe);
        } else {
            ctx.play_v(Sfx::UiSwipe, 0.7);
        }
        self.exit = Some((0.0, dir, next));
    }

    fn forward(&mut self, ctx: &mut Ctx) {
        ctx.settings.save();
        self.leave(ctx, Next::Step(self.step + 1), 1.0);
    }

    fn back(&mut self, ctx: &Ctx, sound: bool) {
        if self.step == 0 || self.exit.is_some() {
            return;
        }
        if sound {
            ctx.play(Sfx::UiBack);
        }
        self.leave(ctx, Next::Step(self.step - 1), -1.0);
    }

    fn open_sub(&mut self, ctx: &mut Ctx, what: Next) {
        self.sub = match what {
            Next::Login => Some(Sub::Login(Box::new(Login::for_onboarding(ctx)))),
            Next::Calibrate => Some(Sub::Calibrate(Box::new(Calibrate::for_onboarding(ctx)))),
            _ => None,
        };
        self.sub_t = 0.0;
        self.sub_exit = None;
    }

    // ------------------------------------------------------------------ the plates

    fn plates(&self, ctx: &Ctx) -> Vec<Plate> {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let o = origin(vh);
        let acc = ctx.stage.accent;
        let plate = |choice, x: f32, y: f32, w: f32, h: f32, size: f32, title: &str, sub: String, edge: Color| Plate {
            choice,
            r: Rect::new(o.x + x, o.y + y, w, h),
            title: title.to_string(),
            sub,
            size,
            edge,
            mark: false,
            vis: 1.0,
        };
        let mut v = Vec::new();
        match self.cur() {
            Step::Language => {
                let cur = i18n::current();
                for (i, l) in Lang::ALL.iter().enumerate() {
                    let (col, row) = ((i % 2) as f32, (i / 2) as f32);
                    let sub = if *l == self.sys_lang { t!("core.onboarding.lang.system").to_string() } else { String::new() };
                    let mut p = plate(Choice::Lang(*l), 34.0 + col * 392.0 - row * 10.0, 236.0 + row * 96.0, 372.0, 82.0, 36.0, l.native(), sub, if *l == cur { acc } else { SLATE });
                    p.mark = *l == cur;
                    v.push(p);
                }
                v.push(plate(Choice::Continue, -6.0, 640.0, 560.0, 104.0, 52.0, t!("core.onboarding.continue"), i18n::upper(i18n::current().native()), acc));
            }
            Step::Account => {
                if acct_kind(ctx) == 2 {
                    let name = ctx.account.user.as_ref().map(|u| u.username.clone()).or_else(|| ctx.settings.account_name.clone()).unwrap_or_default();
                    v.push(plate(Choice::Continue, 60.0, 300.0, 640.0, 132.0, 64.0, t!("core.onboarding.continue"), i18n::upper(&name), acc));
                    v.push(plate(Choice::Switch, 0.0, 472.0, 640.0, 112.0, 46.0, t!("core.onboarding.account.switch"), t!("core.onboarding.account.switch_sub").into(), SLATE));
                } else {
                    v.push(plate(Choice::LogIn, 60.0, 300.0, 640.0, 132.0, 64.0, t!("core.onboarding.account.log_in"), t!("core.onboarding.account.log_in_sub").into(), acc));
                    v.push(plate(Choice::Guest, 0.0, 472.0, 640.0, 112.0, 46.0, t!("core.onboarding.account.guest"), t!("core.onboarding.account.guest_sub").into(), SLATE));
                }
            }
            Step::Audio => {
                v.push(plate(Choice::Test, 60.0, 300.0, 560.0, 112.0, 46.0, t!("core.onboarding.audio.test"), t!("core.onboarding.audio.test_sub").into(), ORANGE));
                v.push(plate(Choice::Continue, 0.0, 452.0, 600.0, 124.0, 56.0, t!("core.onboarding.continue"), String::new(), acc));
                // The outputs, on the right: SYSTEM DEFAULT first.
                let (list, default) = self.devices.clone().unwrap_or_default();
                let rx = right_x(vw);
                let using = ctx.audio.device.clone();
                let mut names: Vec<(String, String)> = vec![(
                    t!("core.onboarding.audio.default").to_string(),
                    match &default {
                        Some(d) => t!("core.onboarding.audio.default_now", device = i18n::upper(d)),
                        None => t!("core.onboarding.audio.default_sub").to_string(),
                    },
                )];
                names.extend(list.iter().map(|n| (n.clone(), String::new())));
                for (i, (name, sub)) in names.iter().enumerate() {
                    let row = i as f32 - self.dev_scroll;
                    let vis = clamp01(1.0 - (-row).max(row - (DEV_ROWS as f32 - 1.0)).max(0.0) * 1.6);
                    let x = rx - row * 8.0;
                    let mut p = Plate {
                        choice: Choice::Device(i),
                        r: Rect::new(x, o.y + 300.0 + row * 80.0, 700.0, 66.0),
                        title: name.clone(),
                        sub: sub.clone(),
                        size: 30.0,
                        edge: if i == 0 { acc } else { BLUE },
                        mark: if i == 0 { using.is_empty() } else { using == *name },
                        vis,
                    };
                    if !p.mark {
                        p.edge = alpha(p.edge, 0.55);
                    }
                    v.push(p);
                }
            }
            Step::Mouse => {
                let (_, _, near) = lane(vw, vh);
                let mut p = plate(Choice::Continue, 0.0, 0.0, 440.0, 104.0, 50.0, t!("core.onboarding.continue"), format!("{:.2}x", ctx.settings.mouse_sensitivity), acc);
                p.r.y = near + 82.0;
                v.push(p);
            }
            Step::Timing => {
                if self.calibrated.is_some() {
                    v.push(plate(Choice::Continue, 60.0, 300.0, 640.0, 132.0, 64.0, t!("core.onboarding.continue"), t!("core.calibrate.current", ms = format!("{:+.0}", ctx.settings.audio_offset_ms)), acc));
                    v.push(plate(Choice::Again, 0.0, 472.0, 640.0, 112.0, 46.0, t!("core.onboarding.timing.again"), t!("core.onboarding.timing.again_sub").into(), SLATE));
                } else {
                    v.push(plate(Choice::Calibrate, 60.0, 300.0, 640.0, 132.0, 64.0, t!("core.onboarding.timing.calibrate"), tn!("core.onboarding.timing.calibrate_sub", 20), acc));
                    v.push(plate(Choice::Skip, 0.0, 472.0, 640.0, 112.0, 46.0, t!("core.onboarding.timing.skip"), t!("core.onboarding.timing.skip_sub").into(), SLATE));
                }
            }
            Step::Discord => {
                v.push(plate(Choice::Yes, 60.0, 300.0, 640.0, 132.0, 64.0, t!("core.onboarding.discord.yes"), t!("core.onboarding.discord.yes_sub").into(), BLUE));
                v.push(plate(Choice::No, 0.0, 472.0, 640.0, 112.0, 46.0, t!("core.onboarding.discord.no"), t!("core.onboarding.discord.no_sub").into(), SLATE));
            }
            Step::Tutorial => {
                let tut = ctx.lib.songs.iter().find(|s| s.has_tutorial());
                let yes_sub = if self.tut_wait {
                    format!("{:.0}%", corner_download(ctx).fraction() * 100.0)
                } else {
                    match tut {
                        Some(e) => tn!("core.onboarding.tutorial.length", ((e.meta.duration / 60.0).ceil() as i64).max(1)),
                        None => t!("core.onboarding.tutorial.yes_sub").to_string(),
                    }
                };
                let yes = if self.tut_wait { t!("core.onboarding.tutorial.getting") } else { t!("core.onboarding.tutorial.yes") };
                v.push(plate(Choice::Yes, 60.0, 300.0, 640.0, 132.0, 64.0, yes, yes_sub, acc));
                v.push(plate(Choice::No, 0.0, 472.0, 640.0, 112.0, 46.0, t!("core.onboarding.tutorial.no"), t!("core.onboarding.tutorial.no_sub").into(), SLATE));
            }
        }
        v
    }

    /// Elements after the plates (their entrance order and ticks).
    fn panel_items(&self, ctx: &Ctx) -> usize {
        match self.cur() {
            Step::Account if acct_kind(ctx) != 2 => 7,
            Step::Mouse => 3,
            _ => 1,
        }
    }

    /// The plate nearest to the selected one in direction (dx, dy).
    fn nav(&self, plates: &[Plate], dx: f32, dy: f32) -> Option<usize> {
        let cur = plates.get(self.sel)?.r.center();
        let mut best: Option<(f32, usize)> = None;
        for (i, p) in plates.iter().enumerate() {
            if i == self.sel {
                continue;
            }
            let d = p.r.center() - cur;
            let along = d.x * dx + d.y * dy;
            if along <= 1.0 {
                continue;
            }
            let score = along + (d.x * dy - d.y * dx).abs() * 2.5;
            if best.is_none_or(|(s, _)| score < s) {
                best = Some((score, i));
            }
        }
        best.map(|(_, i)| i)
    }

    // ------------------------------------------------------------------ choosing

    fn choose(&mut self, ctx: &mut Ctx, i: usize, plates: &[Plate]) {
        let Some(p) = plates.get(i) else { return };
        if let Some(x) = self.press.get_mut(i) {
            *x = 1.0;
        }
        match (self.cur(), p.choice) {
            (_, Choice::Lang(l)) => {
                ctx.play(Sfx::UiSelect);
                if l != i18n::current() {
                    i18n::set(l);
                    self.relang = 0.0;
                }
                // Enter again goes on.
                self.sel = plates.iter().position(|p| p.choice == Choice::Continue).unwrap_or(self.sel);
            }
            (Step::Language, Choice::Continue) => {
                ctx.settings.language = i18n::current().code().to_string();
                self.forward(ctx);
            }
            (Step::Account, Choice::LogIn | Choice::Switch) => self.leave(ctx, Next::Login, 1.0),
            (Step::Account, Choice::Guest | Choice::Continue) => self.forward(ctx),
            (Step::Audio, Choice::Device(d)) => self.pick_device(ctx, d),
            (Step::Audio, Choice::Test) => self.test.start(),
            (Step::Timing, Choice::Calibrate | Choice::Again) => self.leave(ctx, Next::Calibrate, 1.0),
            (Step::Discord, Choice::Yes | Choice::No) => {
                ctx.settings.discord_presence = p.choice == Choice::Yes;
                self.forward(ctx);
            }
            (Step::Tutorial, Choice::Yes) => self.tutorial_yes(ctx),
            (Step::Tutorial, Choice::No) => {
                ctx.play(Sfx::UiSelect);
                self.tut_wait = false;
                self.leave(ctx, Next::Finish { tutorial: false }, 1.0);
            }
            (_, Choice::Continue | Choice::Skip) => self.forward(ctx),
            _ => {}
        }
    }

    /// Play on output `d` (0 = the system default): right away when the stream can move,
    /// else from the next start.
    fn pick_device(&mut self, ctx: &mut Ctx, d: usize) {
        let name = if d == 0 { String::new() } else { self.devices.as_ref().and_then(|(l, _)| l.get(d - 1).cloned()).unwrap_or_default() };
        let shown = if name.is_empty() { t!("core.onboarding.audio.default").to_string() } else { name.clone() };
        ctx.settings.audio_device = name.clone();
        ctx.settings.save();
        if ctx.audio.available && name == ctx.audio.device {
            ctx.play(Sfx::UiSelect);
            return;
        }
        match ctx.audio.set_device(&name) {
            Ok(()) => {
                self.audio_msg = Some((t!("core.onboarding.audio.switched", device = i18n::upper(&shown)), GREEN));
                // Hear where it plays now.
                self.test.start();
            }
            Err(e) => {
                elog!("[onboarding] output {shown}: {e}");
                ctx.play(Sfx::UiError);
                self.audio_msg = Some((t!("core.onboarding.audio.restart", device = i18n::upper(&shown)), AMBER));
            }
        }
    }

    /// The tutorial's song is on disk (QA's `wait` pretends it isn't yet).
    fn tutorial_ready(&self, ctx: &Ctx) -> bool {
        !self.qa_no_tutorial && ctx.lib.songs.iter().any(|s| s.has_tutorial())
    }

    fn tutorial_yes(&mut self, ctx: &mut Ctx) {
        if self.tut_wait {
            return;
        }
        if self.tutorial_ready(ctx) {
            self.leave(ctx, Next::Finish { tutorial: true }, 1.0);
        } else if corner_download(ctx).active() {
            ctx.play(Sfx::UiSelect);
            self.tut_wait = true;
        } else {
            ctx.play(Sfx::UiError);
            self.tut_failed = true;
        }
    }

    /// The end: settings saved, the music starts, the main menu (or the tutorial) comes.
    fn finish(&mut self, ctx: &mut Ctx, tutorial: bool) -> Option<Box<dyn Scene>> {
        self.left = true;
        ctx.settings.onboarded = true;
        // The tutorial question was this setup's last step.
        ctx.settings.first_run = false;
        ctx.settings.save();
        FORCE.store(false, Ordering::Relaxed);
        if tutorial {
            if let Some(l) = super::game::LoadThenPlay::tutorial(ctx) {
                return Some(Box::new(l));
            }
        }
        // The music starts here, with the song the boot screen plays.
        if let Some(e) = ctx.lib.find(crate::song::INTRO_SONG).cloned() {
            ctx.preview(&e);
        }
        Some(Box::new(super::title::Title::new(ctx)))
    }

    // ------------------------------------------------------------------ the screens inside

    fn update_sub(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.sub_t += ctx.dt;
        if let Some(e) = &mut self.sub_exit {
            *e += ctx.dt;
            if *e >= SUB_OUT {
                self.sub = None;
                self.sub_exit = None;
                let (next, dir) = self.after_sub;
                if let Next::Step(i) = next {
                    self.goto(ctx, i, dir);
                }
            }
            return None;
        }
        if let Some(d) = self.demo.as_mut() {
            d.sub(ctx);
        }
        let mut close: Option<(Next, f32)> = None;
        match self.sub.as_mut() {
            Some(Sub::Login(l)) => {
                let _ = l.update(ctx);
                close = match l.done {
                    Some(login::Done::LoggedIn | login::Done::Guest) => Some((Next::Step(2), 1.0)),
                    Some(login::Done::Back) => Some((Next::Step(1), -1.0)),
                    None => None,
                };
            }
            Some(Sub::Calibrate(c)) => {
                let _ = c.update(ctx);
                if c.done {
                    if let Some(ms) = c.applied() {
                        self.calibrated = Some(ms);
                    }
                    close = Some((Next::Step(4), -1.0));
                }
            }
            None => {}
        }
        if let Some(c) = close {
            self.after_sub = c;
            self.sub_exit = Some(0.0);
            // The login's text fields must not keep the keyboard.
            ctx.ui.focus = 0;
            if c.1 > 0.0 {
                ctx.play(Sfx::UiSwipe);
            }
        }
        None
    }

    fn draw_sub(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        // The menus' slide (app.rs): in from the right, out to the side it goes.
        let (off, dark) = match self.sub_exit {
            Some(e) => {
                let k = ease_in_cubic(clamp01(e / SUB_OUT));
                (-self.after_sub.1 * 90.0 * k, 0.7 * k)
            }
            None => {
                let k = 1.0 - (1.0 - clamp01(self.sub_t / SUB_IN)).powi(5);
                (90.0 * (1.0 - k), 0.7 * (1.0 - k).powf(1.5))
            }
        };
        ctx.gfx.ui_offset.x += off;
        ctx.gfx.resume_scene();
        match self.sub.as_mut() {
            Some(Sub::Login(l)) => l.draw(ctx),
            Some(Sub::Calibrate(c)) => c.draw(ctx),
            None => {}
        }
        ctx.gfx.ui_offset.x -= off;
        ctx.gfx.resume_scene();
        // The login screen gets the menus' BACK tab: back to the account step.
        if self.sub_exit.is_none() {
            if let Some(Sub::Login(l)) = self.sub.as_mut() {
                let vis = clamp01(self.sub_t / SUB_IN);
                if super::shell::back_button(ctx, vis) && l.done.is_none() {
                    l.done = Some(login::Done::Back);
                }
            }
        }
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, dark));
    }
}

impl Scene for Onboarding {
    fn name(&self) -> &'static str {
        "onboarding"
    }

    /// Nothing on Discord until the player said yes to it (its own step).
    fn presence(&self, _ctx: &Ctx) -> Option<crate::presence::State> {
        None
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        if self.left {
            return None;
        }
        let dt = ctx.dt;
        self.life += dt;
        if corner_download(ctx).active() {
            self.dl_done_t = 0.0;
        } else {
            self.dl_done_t += dt;
        }
        self.devices = crate::audio::device_list(false).or(self.devices.take());
        self.test.tick(ctx);
        // The end's music, decoded ahead.
        if !self.prefetched && self.step >= 4 {
            self.prefetched = true;
            if let Some(e) = ctx.lib.find(crate::song::INTRO_SONG).cloned() {
                ctx.prefetch(&e);
            }
        }
        if self.sub.is_some() {
            return self.update_sub(ctx);
        }
        // Coming out of the intro: the step snaps in once the wipe has gone.
        if ctx.transition.active && self.life < 1.5 && self.t == 0.0 {
            return None;
        }
        self.t += dt;
        self.relang += dt;
        self.dots = damp(self.dots, self.step as f32, 10.0, dt);
        if let Some(d) = self.demo.as_mut() {
            d.step(ctx, self.step, self.t, self.calibrated.is_some());
        }
        let plates = self.plates(ctx);
        let n = plates.len();
        self.anim.resize(n, 0.0);
        self.press.resize(n, 0.0);
        self.sel = self.sel.min(n.saturating_sub(1));
        for i in 0..n {
            self.anim[i] = damp(self.anim[i], if i == self.sel { 1.0 } else { 0.0 }, 18.0, dt);
            self.press[i] = (self.press[i] - dt * 5.0).max(0.0);
        }
        // Entrance ticks: a soft rising tick as each element lands.
        let total = 3 + n + self.panel_items(ctx);
        self.elems = total;
        while self.ticks < total && self.t >= 0.26 + self.ticks as f32 * 0.055 {
            ctx.hover_sfx(self.ticks);
            self.ticks += 1;
        }
        for e in self.edge.iter_mut() {
            *e = (*e - dt * 3.0).max(0.0);
        }

        // ---- leaving
        if let Some((e, _, next)) = &mut self.exit {
            *e += dt;
            if *e < OUT {
                return None;
            }
            let (next, dir) = (*next, self.exit.map(|x| x.1).unwrap_or(1.0));
            self.exit = None;
            match next {
                Next::Step(i) => self.goto(ctx, i, dir),
                Next::Login | Next::Calibrate => self.open_sub(ctx, next),
                Next::Finish { tutorial } => return self.finish(ctx, tutorial),
            }
            return None;
        }

        // ---- step state
        let step = self.cur();
        if step == Step::Account && acct_kind(ctx) != self.account_kind {
            // The account check came back: the step shows its other version.
            let was = self.account_kind;
            self.account_kind = acct_kind(ctx);
            if was == 2 || self.account_kind == 2 {
                self.goto(ctx, self.step, self.dir);
                return None;
            }
        }
        if step == Step::Tutorial && self.tut_wait {
            if self.tutorial_ready(ctx) {
                self.tut_wait = false;
                self.leave(ctx, Next::Finish { tutorial: true }, 1.0);
                return None;
            }
            if !corner_download(ctx).active() {
                self.tut_wait = false;
                self.tut_failed = true;
                ctx.play(Sfx::UiError);
            }
        }
        if step == Step::Audio {
            self.dev_scroll = damp(self.dev_scroll, self.dev_target, 14.0, dt);
        }
        if step == Step::Mouse {
            self.update_mouse(ctx);
        }

        // ---- keys
        let ready = self.t > 0.3;
        let back = std::mem::take(&mut self.back_click);
        if back {
            self.back(ctx, false);
            return None;
        }
        if ready && is_key_pressed(KeyCode::Escape) {
            if self.tut_wait {
                ctx.play(Sfx::UiBack);
                self.tut_wait = false;
            } else {
                self.back(ctx, true);
            }
            return None;
        }
        let before = self.sel;
        if ready && step != Step::Mouse {
            let dirs = [
                (is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S), 0.0, 1.0),
                (is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W), 0.0, -1.0),
                (is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D), 1.0, 0.0),
                (is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A), -1.0, 0.0),
            ];
            for (on, dx, dy) in dirs {
                if on {
                    if let Some(i) = self.nav(&plates, dx, dy) {
                        self.sel = i;
                    }
                }
            }
        }
        if self.sel != before {
            ctx.hover_sfx(self.sel);
            // Keep the output picked with the keys in view.
            if let Some(Choice::Device(d)) = plates.get(self.sel).map(|p| p.choice) {
                let devs = plates.iter().filter(|p| matches!(p.choice, Choice::Device(_))).count();
                let top = self.dev_target.round() as usize;
                let want = if d < top { d } else if d >= top + DEV_ROWS { d + 1 - DEV_ROWS } else { top };
                self.dev_target = want.min(devs.saturating_sub(DEV_ROWS)) as f32;
            }
        }
        if ready && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::KpEnter)) {
            self.choose(ctx, self.sel, &plates);
            return None;
        }

        // ---- mouse (hit areas from the last draw)
        let hot = if ready { self.hits.iter().rev().find(|(_, r)| r.contains(ctx.ui.mouse)).map(|(i, _)| *i) } else { None };
        if hot != self.hot {
            if let (Some(h), true) = (hot, ctx.ui.mouse_moved) {
                self.sel = h;
                ctx.hover_sfx(h);
            }
            self.hot = hot;
        }
        if let Some(h) = hot {
            if ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.sel = h;
                self.choose(ctx, h, &plates);
            }
        }
        // The device list scrolls with the wheel.
        if step == Step::Audio && ctx.ui.wheel != 0.0 && ctx.ui.mouse.x > right_x(ctx.gfx.vw) - 60.0 {
            let devs = plates.iter().filter(|p| matches!(p.choice, Choice::Device(_))).count();
            self.dev_target = (self.dev_target - ctx.ui.wheel.signum()).clamp(0.0, devs.saturating_sub(DEV_ROWS) as f32);
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = super::menu_look(ctx, 0);
        ctx.stage.draw(&ctx.gfx, &look);
        super::shell::decor(ctx, 0.9);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        super::world::veil(vw, vh);
        if self.sub.is_some() {
            self.draw_sub(ctx);
            return;
        }
        let chrome = ease_out_cubic(clamp01((self.life - 0.1) / 0.5));
        self.draw_top(ctx, chrome);
        self.hits.clear();
        let plates = self.plates(ctx);
        self.draw_texts(ctx);
        for (i, p) in plates.iter().enumerate() {
            let k = self.enter(3 + i) * p.vis;
            self.draw_plate(ctx, i, p, k);
        }
        self.draw_panel(ctx, 3 + plates.len());
        self.draw_dots(ctx, chrome);
        if self.step > 0 && super::shell::back_button(ctx, chrome) && self.exit.is_none() && self.t > 0.3 {
            self.back_click = true;
        }
        let hints: Vec<(&str, &str)> = match self.cur() {
            Step::Mouse => vec![("← →", t!("core.onboarding.hint_adjust")), ("ENTER", t!("core.onboarding.continue_short"))],
            _ => vec![("↑ ↓", t!("core.onboarding.hint_choose")), ("ENTER", t!("core.onboarding.hint_ok"))],
        };
        let mut hints = hints;
        if self.step > 0 {
            hints.push(("ESC", t!("core.common.back")));
        }
        if chrome > 0.5 {
            crate::ui::hint_bar(&ctx.gfx, vw - 60.0, vh - 34.0, &hints);
        }
    }
}

// ---------------------------------------------------------------------- drawing

impl Onboarding {
    /// Top left: Toki's mark and WELCOME on a floating island (the menus' top bar). Top right:
    /// the song download, quietly.
    fn draw_top(&mut self, ctx: &mut Ctx, vis: f32) {
        if vis <= 0.0 {
            return;
        }
        let g = &ctx.gfx;
        let vw = g.vw;
        let dy = -(1.0 - ease_out_back(vis)) * 110.0;
        let sec = i18n::upper(t!("core.onboarding.welcome"));
        let sw = draw::measure(g, F::UiBold, &sec, 14.0, 0.3);
        let r = Rect::new(40.0, super::shell::BAR_Y + dy, 26.0 + 34.0 + 16.0 + 92.0 + 26.0 + sw + 30.0, super::shell::BAR_ISLAND_H);
        island(r, vis);
        let lc = vec2(r.x + 26.0 + 17.0, r.y + r.h / 2.0);
        crate::logo::orb_ring(g, lc, 17.0, ctx.time * 0.2, vis);
        super::shell::circle(lc, 6.5, alpha(WHITE, vis));
        draw::text_t(g, F::UiBold, "TOKI", lc.x + 30.0, lc.y, 25.0, 0.34, alpha(TEXT, vis), Align::Left);
        let sx = lc.x + 30.0 + 92.0 + 8.0;
        draw_line(sx, lc.y - 15.0, sx, lc.y + 15.0, 1.0, alpha(WHITE, 0.14 * vis));
        draw::text_t(g, F::UiBold, &sec, sx + 18.0, lc.y, 14.0, 0.3, alpha(DIM, vis), Align::Left);

        // The download: what, how far, a hairline of progress.
        let dl = &corner_download(ctx);
        let failed = matches!(dl.phase, DlPhase::Failed(_));
        let a = vis * if dl.active() || failed { 1.0 } else { 1.0 - clamp01((self.dl_done_t - 4.0) / 0.8) };
        if a <= 0.01 {
            return;
        }
        let x = vw - 56.0;
        let y = super::shell::BAR_Y + 22.0 + dy;
        let (line, col) = if failed {
            (dl.headline(), CORAL)
        } else if dl.active() {
            (dl.headline(), DIM)
        } else {
            (tn!("core.onboarding.dl_ready", ctx.lib.songs.len()), DIM)
        };
        let lw = draw::measure(g, F::UiBold, &line, 13.0, 0.26);
        draw::diamond(vec2(x - lw - 16.0, y), 4.0, alpha(if failed { CORAL } else { ctx.stage.accent }, a));
        draw::text_t(g, F::UiBold, &line, x, y, 13.0, 0.26, alpha(col, a), Align::Right);
        let bw = 300.0;
        draw_rectangle(x - bw, y + 16.0, bw, 2.0, alpha(WHITE, 0.1 * a));
        let p = if dl.active() { dl.fraction() } else { 1.0 };
        draw_rectangle(x - bw, y + 16.0, bw * p, 2.0, alpha(if failed { CORAL } else { ctx.stage.accent }, a));
        if dl.active() && dl.bytes_total > 0 {
            draw::text_t(g, F::Mono, &dl.bytes_line(), x, y + 34.0, 12.0, 0.0, alpha(FAINT, a), Align::Right);
        }
    }

    /// The label (◆ SECTION  2 / 7), the big thin title, the line under it and the step's
    /// status line.
    fn draw_texts(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let o = origin(vh);
        let acc = ctx.stage.accent;
        let step = self.cur();
        let (title, body) = self.words(ctx);
        let body_w = if step == Step::Mouse { 760.0 } else { 860.0 };
        let status = self.status(ctx);
        let g = &ctx.gfx;
        // Label.
        let k = self.enter(0);
        if k > 0.0 {
            let (ra, rx) = self.ripple(0);
            let a = clamp01(k * 2.0) * ra;
            let x = o.x + self.slide(k) + rx;
            draw::diamond(vec2(x + 5.0, o.y), 5.0, alpha(acc, a));
            let label = step.label();
            draw::text_t(g, F::UiBold, label, x + 22.0, o.y, 15.0, 0.38, alpha(acc, a), Align::Left);
            let lw = draw::measure(g, F::UiBold, label, 15.0, 0.38);
            let n = format!("{} / {}", self.step + 1, STEPS.len());
            draw::text_t(g, F::UiBold, &n, x + 22.0 + lw + 24.0, o.y, 15.0, 0.3, alpha(FAINT, a), Align::Left);
        }
        // Title.
        let k = self.enter(1);
        if k > 0.0 {
            let (ra, rx) = self.ripple(1);
            let size = fit_size(g, F::Light, &title, 78.0, 900.0);
            draw::text_t(g, F::Light, &title, o.x - 4.0 + self.slide(k) + rx, o.y + 64.0, size, 0.0, alpha(WHITE, clamp01(k * 2.0) * ra), Align::Left);
        }
        // The line under it, wrapped.
        let k = self.enter(2);
        let lines = crate::ui::wrap_text(g, F::Ui, &body, 22.0, 0.01, body_w);
        if k > 0.0 {
            let (ra, rx) = self.ripple(2);
            let a = clamp01(k * 2.0) * ra;
            for (i, l) in lines.iter().take(4).enumerate() {
                draw::text_t(g, F::Ui, l, o.x + self.slide(k) + rx, o.y + 140.0 + i as f32 * 33.0, 22.0, 0.01, alpha(DIM, a), Align::Left);
            }
        }
        // Status: a switch, a result, a download.
        if let Some((text, col, bar)) = status {
            let k = self.enter(2);
            let y = o.y + 140.0 + lines.len().min(4) as f32 * 33.0 + 12.0;
            let a = clamp01(k * 2.0);
            let x = o.x + self.slide(k);
            draw::diamond(vec2(x + 5.0, y), 4.0, alpha(col, a));
            let s = draw::fit(g, F::UiBold, &text, 14.0, 0.2, body_w - 30.0);
            draw::text_t(g, F::UiBold, &s, x + 20.0, y, 14.0, 0.2, alpha(col, a), Align::Left);
            if let Some(p) = bar {
                draw_rectangle(x + 20.0, y + 16.0, 420.0, 2.0, alpha(WHITE, 0.1 * a));
                draw_rectangle(x + 20.0, y + 16.0, 420.0 * p, 2.0, alpha(col, a));
            }
        }
        let _ = vw;
    }

    /// The step's title and the line under it, in the current language.
    fn words(&self, ctx: &Ctx) -> (String, String) {
        let name = ctx.account.user.as_ref().map(|u| u.username.clone()).or_else(|| ctx.settings.account_name.clone()).unwrap_or_default();
        let (title, body): (&str, String) = match self.cur() {
            Step::Language => (t!("core.onboarding.lang.title"), tn!("core.onboarding.lang.body", Lang::ALL.len())),
            Step::Account => match ctx.account.status {
                Status::Online => (t!("core.onboarding.account.in_title"), t!("core.onboarding.account.in_body", name = &name)),
                Status::Offline => (t!("core.onboarding.account.in_title"), t!("core.onboarding.account.offline_body", name = &name)),
                _ => (t!("core.onboarding.account.title"), t!("core.onboarding.account.body").to_string()),
            },
            Step::Audio => (t!("core.onboarding.audio.title"), t!("core.onboarding.audio.body").to_string()),
            Step::Mouse => (t!("core.onboarding.mouse.title"), t!("core.onboarding.mouse.body").to_string()),
            Step::Timing => (t!("core.onboarding.timing.title"), t!("core.onboarding.timing.body").to_string()),
            Step::Discord => (t!("core.onboarding.discord.title"), t!("core.onboarding.discord.body").to_string()),
            Step::Tutorial => (t!("core.onboarding.tutorial.title"), t!("core.onboarding.tutorial.body").to_string()),
        };
        (title.to_string(), body)
    }

    /// The small line under the text: (words, colour, progress).
    fn status(&self, ctx: &Ctx) -> Option<(String, Color, Option<f32>)> {
        match self.cur() {
            Step::Account if ctx.account.status == Status::Checking => {
                let dots = ".".repeat(1 + (ctx.time * 3.0) as usize % 3);
                Some((format!("{}{dots}", t!("core.onboarding.account.checking")), DIM, None))
            }
            // (Not with QA's made-up devices: screenshots run without a sound card.)
            Step::Audio if !ctx.audio.available && ctx.audio.offline.is_none() && std::env::var("TOKI_QA_AUDIO_DEVICES").is_err() => Some((t!("core.onboarding.audio.no_sound").into(), AMBER, None)),
            Step::Audio => self.audio_msg.as_ref().map(|(m, c)| (m.clone(), *c, None)),
            Step::Timing => self.calibrated.map(|ms| (t!("core.onboarding.timing.done", ms = format!("{ms:+.0}")), GREEN, None)),
            Step::Tutorial if self.tut_wait => {
                let dl = &corner_download(ctx);
                let mb = format!("{} / {} MB", crate::song::fmt_mb(dl.bytes_done), crate::song::fmt_mb(dl.bytes_total));
                Some((format!("{}  ·  {mb}", t!("core.onboarding.tutorial.waiting")), ctx.stage.accent, Some(dl.fraction())))
            }
            Step::Tutorial if self.tut_failed => Some((t!("core.onboarding.tutorial.failed").into(), CORAL, None)),
            _ => None,
        }
    }

    /// A plate the way the main menu draws its own (home.rs): in from the side, leaning on
    /// hover, a squash on a press, an outline and a diamond when it's the one selected.
    fn draw_plate(&mut self, ctx: &mut Ctx, i: usize, p: &Plate, k: f32) {
        if k <= 0.01 {
            return;
        }
        let acc = ctx.stage.accent;
        let a = self.anim.get(i).copied().unwrap_or(0.0);
        let press = self.press.get(i).copied().unwrap_or(0.0);
        let sc = 1.0 - 0.035 * (press * PI).sin();
        let sk = SKEW.min(p.r.h * 0.36);
        let x = p.r.x + self.slide(k) + 16.0 * ease_out_cubic(a);
        let (w, h) = (p.r.w * sc, p.r.h * sc);
        let (x, y) = (x + (p.r.w - w) / 2.0, p.r.y + (p.r.h - h) / 2.0);
        let al = clamp01(k * 2.0);
        if k > 0.9 && p.vis > 0.9 && self.exit.is_none() {
            self.hits.push((i, Rect::new(x, y, w, h)));
        }
        let pts = [vec2(x + sk, y), vec2(x + w, y), vec2(x + w - sk, y + h), vec2(x, y + h)];
        draw::poly(&pts.map(|q| q + vec2(6.0, 14.0)), alpha(BLACK, 0.3 * al));
        draw::poly(&pts, alpha(mix(PLATE, mix(PLATE, acc, 0.14), a), PLATE.a * al));
        draw::poly(&[pts[0], pts[1], vec2(x + w - sk * 0.15, y + h * 0.15), vec2(x + sk * 0.85, y + h * 0.15)], alpha(WHITE, (0.03 + 0.04 * a) * al));
        if a > 0.01 {
            draw::outline(&pts, 2.0, alpha(WHITE, 0.6 * a * al), true);
            let c = vec2(x - 26.0, y + h / 2.0);
            ctx.gfx.additive(true);
            draw::glow_raw(&ctx.gfx, c, 30.0, alpha(WHITE, 0.4 * a * al));
            ctx.gfx.additive(false);
            draw::diamond(c, 8.0 * a, alpha(WHITE, al));
        }
        // The colour line underneath.
        let ec = p.edge;
        draw::poly(&[vec2(x + 14.0, y + h + 6.0), vec2(x + w - sk - 10.0, y + h + 6.0), vec2(x + w - sk - 12.0, y + h + 11.0), vec2(x + 12.0, y + h + 11.0)], alpha(ec, (0.75 + 0.25 * a) * ec.a * al));
        // In use: a filled diamond at the right end.
        if p.mark {
            let c = vec2(x + w - sk * 0.5 - 34.0, y + h / 2.0);
            draw::diamond(c, 10.0, alpha(WHITE, 0.9 * al));
            draw::diamond(c, 7.0, alpha(acc, al));
        }
        // Title and the small caps line.
        let g = &ctx.gfx;
        let (ra, rx) = self.ripple(3 + i);
        let tx = x + sk * 0.6 + p.size * 0.25 + 20.0 + rx;
        let title_y = if p.sub.is_empty() { y + h * 0.5 } else { y + h * 0.42 };
        let max_w = w - (tx - x) - sk - if p.mark { 60.0 } else { 20.0 };
        let size = fit_size(g, F::Light, &p.title, p.size, max_w);
        let title = draw::fit(g, F::Light, &p.title, size, 0.0, max_w);
        draw::text_t(g, F::Light, &title, tx, title_y, size, 0.0, alpha(WHITE, al * ra), Align::Left);
        if !p.sub.is_empty() {
            let small = p.r.h < 90.0;
            let (ss, tr) = if small { (11.0, 0.2) } else { (14.0, 0.26) };
            let sy = y + h - if small { 15.0 } else { 24.0 };
            draw::diamond(vec2(tx + 5.0, sy), if small { 3.0 } else { 4.0 }, alpha(WHITE, 0.6 * al * ra));
            let s = draw::fit(g, F::UiBold, &p.sub, ss, tr, w - (tx - x) - sk - 34.0);
            draw::text_t(g, F::UiBold, &s, tx + 16.0, sy, ss, tr, alpha(WHITE, 0.62 * al * ra), Align::Left);
        }
        if p.choice == Choice::Test {
            self.draw_test_lights(ctx, x + w - sk - 120.0, y + h * 0.42, al);
        }
    }

    /// TEST SOUND's two speakers, lighting up as the sound goes left, right, both.
    fn draw_test_lights(&self, ctx: &Ctx, x: f32, y: f32, al: f32) {
        let g = &ctx.gfx;
        let tt = self.test.at().unwrap_or(-1.0);
        let lit = |from: f32, to: f32| if tt >= from && tt < to { 1.0 - clamp01((tt - from) / (to - from)) * 0.5 } else { 0.0 };
        let both = lit(SoundTest::BOTH, SoundTest::END);
        for (i, (l, on)) in [("L", lit(0.0, SoundTest::RIGHT).max(both)), ("R", lit(SoundTest::RIGHT, SoundTest::BOTH).max(both))].iter().enumerate() {
            let c = vec2(x + i as f32 * 52.0, y);
            if *on > 0.0 {
                g.additive(true);
                draw::glow_raw(g, c, 34.0, alpha(ORANGE, 0.5 * on * al));
                g.additive(false);
                // Rings going out.
                let ph = (tt * 2.5).fract();
                draw::diamond_line(c, 16.0 + ph * 16.0, 1.5, alpha(ORANGE, (1.0 - ph) * on * al));
            }
            draw::diamond(c, 15.0, alpha(mix(PLATE, ORANGE, *on), al));
            draw::diamond_line(c, 15.0, 1.2, alpha(WHITE, (0.35 + 0.5 * on) * al));
            draw::text_t(g, F::UiBold, l, c.x, c.y + 1.0, 12.0, 0.0, alpha(WHITE, (0.6 + 0.4 * on) * al), Align::Center);
        }
    }

    /// The row of small diamonds at the bottom: done, here, still to come.
    fn draw_dots(&self, ctx: &Ctx, vis: f32) {
        if vis <= 0.0 {
            return;
        }
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let n = STEPS.len();
        let gap = 34.0;
        let y = vh - 62.0 + (1.0 - ease_out_back(vis)) * 60.0;
        let x0 = vw / 2.0 - (n as f32 - 1.0) * gap / 2.0;
        draw_line(x0, y, x0 + (n as f32 - 1.0) * gap, y, 1.0, alpha(WHITE, 0.08 * vis));
        draw_line(x0, y, x0 + self.dots * gap, y, 1.0, alpha(acc, 0.5 * vis));
        for i in 0..n {
            let c = vec2(x0 + i as f32 * gap, y);
            let near = clamp01(1.0 - (self.dots - i as f32).abs());
            if (i as f32) < self.dots - 0.5 {
                draw::diamond(c, 4.5, alpha(WHITE, 0.7 * vis));
            } else {
                draw::diamond(c, 4.5, alpha(BG0, vis));
                draw::diamond_line(c, 4.5, 1.2, alpha(DIM, 0.7 * vis));
            }
            if near > 0.0 {
                draw::diamond(c, 4.5 + 3.5 * near, alpha(acc, near * vis));
                draw::diamond_line(c, 12.0 * near, 1.2, alpha(acc, 0.45 * near * vis));
            }
        }
    }

    /// The right side of each step.
    fn draw_panel(&mut self, ctx: &mut Ctx, first: usize) {
        match self.cur() {
            Step::Language => self.panel_language(ctx, first),
            Step::Account => self.panel_account(ctx, first),
            Step::Audio => self.panel_audio(ctx, first),
            Step::Mouse => self.panel_mouse(ctx, first),
            Step::Timing => self.panel_timing(ctx, first),
            Step::Discord => self.panel_discord(ctx, first),
            Step::Tutorial => self.panel_tutorial(ctx, first),
        }
    }

    /// The panel's centre on the right.
    fn panel_c(ctx: &Ctx) -> Vec2 {
        let o = origin(ctx.gfx.vh);
        vec2(right_x(ctx.gfx.vw) + 380.0, o.y + 430.0)
    }

    /// A big diamond turning in (the CONTINUE diamond's entrance in home.rs): its corners.
    fn big_diamond(&self, c: Vec2, r: f32, k: f32) -> [Vec2; 4] {
        let spin = (1.0 - ease_out_cubic(k)) * 0.6 * self.dir;
        [0.0f32, 1.0, 2.0, 3.0].map(|i| c + Vec2::from_angle(spin - FRAC_PI_2 + i * FRAC_PI_2) * r)
    }

    /// Language: "Hello" in the chosen language in a big diamond.
    fn panel_language(&self, ctx: &Ctx, first: usize) {
        let k = self.enter(first);
        if k <= 0.01 {
            return;
        }
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        let c = Self::panel_c(ctx) + vec2(self.slide(k), -40.0);
        let r = 240.0 * ease_out_back(k);
        let al = clamp01(k * 2.0);
        let pts = self.big_diamond(c, r, k);
        draw::poly(&self.big_diamond(c + vec2(8.0, 18.0), r + 6.0, k), alpha(BLACK, 0.3 * al));
        draw::poly(&self.big_diamond(c, r + 5.0, k), alpha(WHITE, 0.9 * al));
        draw::poly(&pts, alpha(PLATE, al));
        draw::outline(&self.big_diamond(c, r + 28.0, k), 1.5, alpha(acc, 0.35 * al), true);
        // Sparkles around it.
        for i in 0..4 {
            let a = ctx.time * 0.15 + i as f32 * FRAC_PI_2 + 0.4;
            let p = c + Vec2::from_angle(a) * (r + 70.0 + 10.0 * (ctx.time * 0.7 + i as f32).sin());
            draw::sparkle(p, 9.0, ctx.time * 0.5 + i as f32, alpha(brighten(acc, 0.4), 0.6 * al));
        }
        let (ra, rx) = self.ripple(first);
        let hello = t!("core.onboarding.lang.hello");
        let size = fit_size(g, F::Light, hello, 84.0, r * 1.15);
        draw::text_t(g, F::Light, hello, c.x + rx, c.y - 6.0, size, 0.0, alpha(WHITE, al * ra), Align::Center);
        let name = i18n::upper(i18n::current().native());
        draw::text_t(g, F::UiBold, &name, c.x + rx, c.y + 62.0, 14.0, 0.4, alpha(acc, al * ra), Align::Center);
    }

    /// Account: what a guest can do and what needs an account, or who's logged in.
    fn panel_account(&self, ctx: &Ctx, first: usize) {
        let g = &ctx.gfx;
        let o = origin(ctx.gfx.vh);
        let rx = right_x(ctx.gfx.vw) + 40.0;
        if acct_kind(ctx) == 2 {
            let k = self.enter(first);
            if k <= 0.01 {
                return;
            }
            let al = clamp01(k * 2.0);
            let c = vec2(rx + 120.0 + self.slide(k), o.y + 380.0);
            let (name, (status, col)) = match ctx.account.status {
                Status::Online => (ctx.account.user.as_ref().map(|u| u.username.clone()).unwrap_or_default(), (t!("ui.bar.online"), GREEN)),
                _ => (ctx.settings.account_name.clone().unwrap_or_default(), (t!("ui.bar.offline"), AMBER)),
            };
            let r = 96.0 * ease_out_back(k);
            draw::diamond(c + vec2(6.0, 14.0), r + 4.0, alpha(BLACK, 0.3 * al));
            draw::diamond(c, r + 4.0, alpha(ctx.stage.accent, al));
            draw::diamond(c, r, alpha(Color::new(0.12, 0.11, 0.17, 1.0), al));
            let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
            draw::text_t(g, F::Light, &initial, c.x, c.y + 2.0, 72.0, 0.0, alpha(WHITE, al), Align::Center);
            let n = draw::fit(g, F::Light, &name, 54.0, 0.0, 440.0);
            draw::text_t(g, F::Light, &n, c.x + 140.0, c.y - 16.0, 54.0, 0.0, alpha(WHITE, al), Align::Left);
            draw::diamond(vec2(c.x + 146.0, c.y + 34.0), 4.0, alpha(col, al));
            draw::text_t(g, F::UiBold, status, c.x + 160.0, c.y + 34.0, 14.0, 0.3, alpha(col, al), Align::Left);
            return;
        }
        let groups: [(&str, Color, &[&str], bool); 2] = [
            (t!("core.onboarding.account.works"), ctx.stage.accent, &[t!("core.onboarding.account.works_1"), t!("core.onboarding.account.works_2")], true),
            (t!("core.onboarding.account.needs"), ORANGE, &[t!("core.onboarding.account.needs_1"), t!("core.onboarding.account.needs_2"), t!("core.onboarding.account.needs_3")], false),
        ];
        let mut y = o.y + 266.0;
        let mut i = first;
        let top = y - 24.0;
        for (label, col, rows, can) in groups {
            let k = self.enter(i);
            let (ra, dx) = self.ripple(i);
            i += 1;
            if k > 0.01 {
                let al = clamp01(k * 2.0) * ra;
                let x = rx + self.slide(k) + dx;
                draw::diamond(vec2(x + 5.0, y), 5.0, alpha(col, al));
                draw::text_t(g, F::UiBold, label, x + 22.0, y, 14.0, 0.34, alpha(col, al), Align::Left);
            }
            y += 46.0;
            for row in rows.iter() {
                let k = self.enter(i);
                let (ra, dx) = self.ripple(i);
                i += 1;
                if k > 0.01 {
                    let al = clamp01(k * 2.0) * ra;
                    let x = rx + 22.0 + self.slide(k) + dx;
                    if can {
                        draw::diamond(vec2(x + 6.0, y), 6.0, alpha(col, al));
                    } else {
                        draw::diamond_line(vec2(x + 6.0, y), 6.0, 1.5, alpha(col, al));
                    }
                    let s = draw::fit(g, F::UiSemi, row, 23.0, 0.0, 700.0);
                    draw::text_t(g, F::UiSemi, &s, x + 26.0, y, 23.0, 0.0, alpha(if can { TEXT } else { DIM }, al), Align::Left);
                }
                y += 42.0;
            }
            y += 34.0;
        }
        // A solid line down the panel's left side.
        let k = self.enter(first);
        draw_rectangle(rx - 18.0, top, 2.0, (y - 34.0 - top) * ease_out_cubic(k), alpha(WHITE, 0.12 * clamp01(k * 2.0)));
    }

    /// Audio: the list's heading (the outputs are plates).
    fn panel_audio(&self, ctx: &Ctx, first: usize) {
        let g = &ctx.gfx;
        let o = origin(ctx.gfx.vh);
        let rx = right_x(ctx.gfx.vw);
        let k = self.enter(first.min(3));
        if k <= 0.01 {
            return;
        }
        let al = clamp01(k * 2.0);
        let x = rx + 20.0 + self.slide(k);
        let y = o.y + 262.0;
        let acc = ctx.stage.accent;
        let label = match &self.devices {
            Some((l, _)) => tn!("core.onboarding.audio.found", l.len().max(1)),
            None => t!("core.onboarding.audio.listing").to_string(),
        };
        draw::diamond(vec2(x + 5.0, y), 5.0, alpha(acc, al));
        draw::text_t(g, F::UiBold, &label, x + 22.0, y, 14.0, 0.34, alpha(acc, al), Align::Left);
        if self.devices.is_none() {
            let lw = draw::measure(g, F::UiBold, &label, 14.0, 0.34);
            for i in 0..3 {
                let a = ctx.time * 6.0 - i as f32 * 0.5;
                draw::diamond(vec2(x + 44.0 + lw + i as f32 * 16.0, y), 3.0 + 1.5 * (0.5 + 0.5 * a.sin()), alpha(acc, (0.4 + 0.6 * (0.5 + 0.5 * a.sin())) * al));
            }
        }
        // More below / above.
        let n = self.devices.as_ref().map(|(l, _)| l.len() + 1).unwrap_or(0);
        if n > DEV_ROWS {
            let bottom = o.y + 300.0 + DEV_ROWS as f32 * 80.0 + 6.0;
            if self.dev_scroll < (n - DEV_ROWS) as f32 - 0.1 {
                draw::text_t(g, F::UiBold, "▼", rx + 350.0, bottom, 12.0, 0.0, alpha(DIM, al), Align::Center);
            }
        }
    }

    /// Mouse: the lane with a live paddle, how far the mouse goes edge to edge, the slider.
    fn panel_mouse(&self, ctx: &Ctx, first: usize) {
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let acc = ctx.stage.accent;
        let (cx, far, near) = lane(vw, vh);
        let sens = ctx.settings.mouse_sensitivity;
        let half = SPAN / 2.0;
        let hf = half * 0.4;
        // The lane.
        let k = self.enter(first);
        if k > 0.01 {
            let al = clamp01(k * 2.0);
            let dx = self.slide(k);
            let lift = (1.0 - ease_out_back(k)) * 40.0;
            let (fy, ny) = (far + lift, near + lift);
            let body = [vec2(cx - hf + dx, fy), vec2(cx + hf + dx, fy), vec2(cx + half + dx, ny), vec2(cx - half + dx, ny)];
            draw::poly(&body.map(|p| p + vec2(8.0, 16.0)), alpha(BLACK, 0.3 * al));
            draw::poly(&body, alpha(PLATE, PLATE.a * al));
            // Rungs coming toward you, and the lane's three lines.
            for i in 0..8 {
                let z = ((i as f32 + ctx.time * 0.8) / 8.0).fract();
                let zz = z * z;
                let y = fy + (ny - fy) * zz;
                let w = hf + (half - hf) * zz;
                draw_line(cx - w + dx, y, cx + w + dx, y, 1.0, alpha(LINE, 0.5 * zz * al));
            }
            for f in [-0.5f32, 0.0, 0.5] {
                draw_line(cx + hf * f + dx, fy, cx + half * f + dx, ny, 1.0, alpha(WHITE, 0.07 * al));
            }
            for (side, e) in [(-1.0f32, self.edge[0]), (1.0, self.edge[1])] {
                let col = mix(alpha(acc, 0.55), WHITE, e);
                draw::aa_line(vec2(cx + side * hf + dx, fy), vec2(cx + side * half + dx, ny), 2.0 + 3.0 * e, alpha(col, al));
                if e > 0.0 {
                    g.additive(true);
                    draw::glow_raw(g, vec2(cx + side * half + dx, ny - 30.0), 110.0 * e, alpha(acc, 0.5 * e * al));
                    g.additive(false);
                }
            }
            draw_rectangle(cx - half + dx, ny - 1.5, half * 2.0, 3.0, alpha(acc, 0.8 * al));
            // The paddle, one to one with the mouse at 1.00x.
            let px = cx + self.paddle * half + dx;
            let py = ny - 34.0;
            g.additive(true);
            draw::glow_raw(g, vec2(px, py + 8.0), 110.0, alpha(acc, 0.28 * al));
            g.additive(false);
            draw::skew(Rect::new(px - 72.0, py, 144.0, 18.0), 7.0, alpha(acc, al));
            draw::skew(Rect::new(px - 72.0, py, 144.0, 5.0), 2.0, alpha(WHITE, 0.5 * al));
        }
        // How far the mouse goes for edge to edge.
        let k = self.enter(first + 1);
        if k > 0.01 {
            let al = clamp01(k * 2.0);
            let dx = self.slide(k);
            let y = near + 34.0;
            let reach = half / sens;
            let w = reach * ease_out_cubic(k);
            draw_rectangle(cx - w + dx, y - 1.0, w * 2.0, 2.0, alpha(WHITE, 0.25 * al));
            for s in [-1.0f32, 1.0] {
                draw::diamond(vec2(cx + s * w + dx, y), 6.0, alpha(acc, al));
            }
            let mx = ctx.ui.mouse.x.clamp(cx - reach, cx + reach) + dx;
            draw::poly(&[vec2(mx, y - 3.0), vec2(mx + 7.0, y - 13.0), vec2(mx - 7.0, y - 13.0)], alpha(WHITE, 0.9 * al));
            let (ra, rx) = self.ripple(first + 1);
            draw::text_t(g, F::UiBold, t!("core.onboarding.mouse.edge"), cx + dx + rx, y + 24.0, 12.0, 0.34, alpha(DIM, al * ra), Align::Center);
        }
        // The slider.
        let k = self.enter(first + 2);
        if k > 0.01 {
            let al = clamp01(k * 2.0);
            let s = slider_rect(vw, vh);
            let dx = self.slide(k);
            let y = s.y;
            let f = (sens - SENS.0) / (SENS.1 - SENS.0);
            draw_rectangle(s.x + dx, y - 1.5, s.w, 3.0, alpha(WHITE, 0.12 * al));
            draw_rectangle(s.x + dx, y - 1.5, s.w * f, 3.0, alpha(acc, al));
            // 1.00x, the default.
            let d = s.x + s.w * (1.0 - SENS.0) / (SENS.1 - SENS.0) + dx;
            draw_line(d, y - 9.0, d, y + 9.0, 1.0, alpha(WHITE, 0.3 * al));
            let kx = s.x + s.w * f + dx;
            let hot = self.drag || (ctx.ui.mouse - vec2(kx, y)).length() < 26.0;
            draw::diamond(vec2(kx, y), if hot { 15.0 } else { 13.0 }, alpha(WHITE, al));
            draw::diamond(vec2(kx, y), 7.0, alpha(acc, al));
            let v = format!("{sens:.2}x");
            draw::text_t(g, F::Light, &v, kx, y - 40.0, 38.0, 0.0, alpha(WHITE, al), Align::Center);
            let (ra, rx) = self.ripple(first + 2);
            draw::text_t(g, F::UiBold, t!("core.onboarding.mouse.slower"), s.x + dx + rx, y + 30.0, 12.0, 0.3, alpha(DIM, al * ra), Align::Left);
            draw::text_t(g, F::UiBold, t!("core.onboarding.mouse.faster"), s.x + s.w + dx + rx, y + 30.0, 12.0, 0.3, alpha(DIM, al * ra), Align::Right);
        }
    }

    /// Timing: a silent metronome (the calibration's ring as diamonds) and the offset.
    fn panel_timing(&self, ctx: &Ctx, first: usize) {
        let k = self.enter(first);
        if k <= 0.01 {
            return;
        }
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        let al = clamp01(k * 2.0);
        let c = Self::panel_c(ctx) + vec2(self.slide(k), -50.0);
        let beat = ctx.time as f64 * 100.0 / 60.0;
        let ph = beat.fract() as f32;
        let bi = beat.floor() as i64;
        let pulse = (-ph * 6.0).exp();
        let r = 200.0 * ease_out_back(k);
        draw::poly(&self.big_diamond(c + vec2(8.0, 18.0), r, k), alpha(BLACK, 0.25 * al));
        draw::poly(&self.big_diamond(c, r, k), alpha(PLATE, al));
        draw::outline(&self.big_diamond(c, r, k), 1.5, alpha(WHITE, 0.25 * al), true);
        let corners = self.big_diamond(c, r, k);
        for (i, p) in corners.iter().enumerate() {
            let on = bi.rem_euclid(4) == i as i64;
            let s = if on { 14.0 + 6.0 * pulse } else { 8.0 };
            draw::diamond(*p, s, alpha(if on { if i == 0 { WHITE } else { acc } } else { DIM }, al));
        }
        g.additive(true);
        draw::glow_raw(g, c, 150.0 + 40.0 * pulse, alpha(acc, (0.1 + 0.25 * pulse) * al));
        g.additive(false);
        draw::diamond(c, 26.0 + 20.0 * pulse, alpha(WHITE, (0.35 + 0.5 * pulse) * al));
        let ms = format!("{:+.0} ms", ctx.settings.audio_offset_ms);
        draw::text_t(g, F::Light, &ms, c.x, c.y + r + 66.0, 54.0, 0.0, alpha(WHITE, al), Align::Center);
        let (ra, rx) = self.ripple(first);
        draw::text_t(g, F::UiBold, t!("core.onboarding.timing.offset"), c.x + rx, c.y + r + 112.0, 13.0, 0.36, alpha(DIM, al * ra), Align::Center);
    }

    /// Discord: a profile card the way it'll look, dimmed while NO is picked.
    fn panel_discord(&self, ctx: &Ctx, first: usize) {
        use crate::presence::{shown, SongInfo, State};
        let k = self.enter(first);
        if k <= 0.01 {
            return;
        }
        let g = &ctx.gfx;
        let o = origin(ctx.gfx.vh);
        let no = self.anim.get(1).copied().unwrap_or(0.0);
        let al = clamp01(k * 2.0) * (1.0 - 0.6 * no);
        let r = Rect::new(right_x(ctx.gfx.vw) + 40.0 + self.slide(k), o.y + 300.0 - (1.0 - ease_out_back(k)) * 30.0, 700.0, 270.0);
        // A sample song for the lines Discord would show.
        let e = ctx.lib.find(crate::song::INTRO_SONG).or_else(|| ctx.lib.songs.iter().find(|s| !s.player));
        let song = SongInfo { title: e.map(|e| e.meta.title.clone()).unwrap_or_else(|| "Feel the Rush".into()), artist: e.map(|e| e.meta.artist.clone()).unwrap_or_default(), custom: false };
        let now = crate::presence::now_ms();
        let st = State::Playing { song, diff: crate::chart::Difficulty::Hard, auto: false, practice: false, start: now - 74_000, end: Some(now + 133_000) };
        let s = shown(&st, false, now);
        let sk = 26.0;
        let pts = [vec2(r.x + sk, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w - sk, r.y + r.h), vec2(r.x, r.y + r.h)];
        draw::poly(&pts.map(|q| q + vec2(8.0, 16.0)), alpha(BLACK, 0.3 * al));
        draw::poly(&pts, alpha(PLATE, PLATE.a * al));
        draw::outline(&pts, 1.5, alpha(BLUE, 0.6 * al), true);
        draw::text_t(g, F::UiBold, t!("core.onboarding.discord.card"), r.x + 52.0, r.y + 40.0, 13.0, 0.34, alpha(DIM, al), Align::Left);
        // The big image: Toki's mark, flat (the ball-O in a diamond).
        let ic = vec2(r.x + 112.0, r.y + 150.0);
        draw::diamond(ic, 66.0, alpha(WHITE, 0.9 * al));
        draw::diamond(ic, 62.0, alpha(Color::new(0.05, 0.05, 0.08, 1.0), al));
        draw::aa_ring(ic, 24.0, 7.0, alpha(BLUE, al));
        super::shell::circle(ic, 9.0, alpha(WHITE, al));
        let tx = r.x + 206.0;
        let tw = r.w - 250.0;
        draw::text_t(g, F::UiBold, "Toki", tx, r.y + 104.0, 26.0, 0.02, alpha(WHITE, al), Align::Left);
        let d = draw::fit(g, F::UiSemi, &s.details, 19.0, 0.0, tw);
        draw::text_t(g, F::UiSemi, &d, tx, r.y + 140.0, 19.0, 0.0, alpha(TEXT, al), Align::Left);
        if let Some(state) = &s.state {
            let st = draw::fit(g, F::Ui, state, 19.0, 0.0, tw);
            draw::text_t(g, F::Ui, &st, tx, r.y + 170.0, 19.0, 0.0, alpha(DIM, al), Align::Left);
        }
        draw::text_t(g, F::Mono, &t!("core.onboarding.discord.left", time = "02:13"), tx, r.y + 200.0, 16.0, 0.0, alpha(DIM, al), Align::Left);
        // NO: the card goes quiet, struck through.
        if no > 0.01 {
            let y = r.y + r.h / 2.0;
            draw_rectangle(r.x + 30.0, y - 1.5, (r.w - 60.0) * ease_out_cubic(no), 3.0, alpha(SLATE, 0.8 * no * clamp01(k * 2.0)));
        }
    }

    /// Tutorial: its song's cover in a big diamond (the main menu's CONTINUE).
    fn panel_tutorial(&self, ctx: &mut Ctx, first: usize) {
        let k = self.enter(first);
        if k <= 0.01 {
            return;
        }
        let e = ctx.lib.songs.iter().find(|s| s.has_tutorial()).cloned();
        let cover = e.as_ref().and_then(|e| ctx.cover(e));
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        let al = clamp01(k * 2.0);
        let c = Self::panel_c(ctx) + vec2(self.slide(k), -30.0);
        let a = self.anim.first().copied().unwrap_or(0.0);
        let r = 200.0 * ease_out_back(k) * (1.0 + 0.04 * a);
        let pts = self.big_diamond(c, r, k);
        draw::poly(&self.big_diamond(c + vec2(8.0, 18.0), r + 6.0, k), alpha(BLACK, 0.35 * al));
        draw::poly(&self.big_diamond(c, r + 5.0, k), alpha(WHITE, 0.92 * al));
        draw::poly(&pts, alpha(PLATE, al));
        if let Some(t) = cover {
            use macroquad::models::{draw_mesh, Mesh, Vertex};
            let uv = [vec2(0.5, 0.0), vec2(1.0, 0.5), vec2(0.5, 1.0), vec2(0.0, 0.5)];
            let col = alpha(Color::new(0.82, 0.82, 0.86, 1.0), al);
            let dark = alpha(Color::new(0.35, 0.33, 0.4, 1.0), al);
            let cols = [col, col, dark, col];
            let vertices: Vec<Vertex> = (0..4).map(|i| Vertex::new(pts[i].x, pts[i].y, 0.0, uv[i].x, uv[i].y, cols[i])).collect();
            draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(t) });
        } else {
            // Still downloading: how far, around the diamond.
            let p = corner_download(ctx).fraction();
            let n = 64;
            for i in 0..n {
                let f = i as f32 / n as f32;
                if f > p {
                    break;
                }
                let q0 = diamond_at(&pts, f);
                let q1 = diamond_at(&pts, (i + 1) as f32 / n as f32);
                draw::aa_line(q0, q1, 3.0, alpha(acc, al));
            }
        }
        if a > 0.01 {
            draw::outline(&self.big_diamond(c, r + 5.0, k), 3.0, alpha(acc, a * al), true);
        }
        let (ra, rx) = self.ripple(first);
        let label = t!("core.onboarding.tutorial.label");
        let size = fit_size(g, F::Light, label, 46.0, r * 1.15);
        draw::text_stroke(g, F::Light, label, c.x + rx, c.y + 24.0, size, 0.0, alpha(WHITE, al * ra), alpha(BLACK, 0.45 * al * ra), 2.0, Align::Center);
        if let Some(e) = &e {
            let line = i18n::upper(&format!("{} · {}", e.meta.title, crate::chart::Difficulty::Easy.name()));
            let s = draw::fit(g, F::UiBold, &line, 13.0, 0.24, r);
            draw::text_t(g, F::UiBold, &s, c.x + rx, c.y + 64.0, 13.0, 0.24, alpha(WHITE, 0.8 * al * ra), Align::Center);
        }
    }

    // ------------------------------------------------------------------ the mouse step

    fn update_mouse(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let before = ctx.settings.mouse_sensitivity;
        let mut sens = before;
        // ← → nudge the slider.
        if self.t > 0.3 && self.exit.is_none() {
            if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) {
                sens -= SENS.2;
            }
            if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) {
                sens += SENS.2;
            }
            // Drag the knob (or click on the track).
            let s = slider_rect(vw, vh);
            let m = ctx.ui.mouse;
            let on = m.x > s.x - 24.0 && m.x < s.x + s.w + 24.0 && (m.y - s.y).abs() < 26.0;
            if ctx.ui.pressed && !ctx.ui.consumed && on {
                ctx.ui.consumed = true;
                self.drag = true;
            }
            if !ctx.ui.down {
                self.drag = false;
            }
            if self.drag {
                sens = SENS.0 + clamp01((m.x - s.x) / s.w) * (SENS.1 - SENS.0);
            }
        }
        let sens = ((sens / SENS.2).round() * SENS.2).clamp(SENS.0, SENS.1);
        ctx.settings.mouse_sensitivity = sens;
        if (sens - before).abs() > 0.001 {
            ctx.tick_sfx((sens - SENS.0) / (SENS.1 - SENS.0));
        }
        // The paddle follows the mouse the way it does in a song (game.rs): one to one at 1.00x.
        let p = ((ctx.ui.mouse.x - vw / 2.0) / (SPAN / 2.0) * ctx.settings.mouse_sensitivity).clamp(-1.0, 1.0);
        for (side, at) in [(0usize, -1.0f32), (1, 1.0)] {
            let touching = (p - at).abs() < 0.001;
            let was = (self.paddle - at).abs() < 0.001;
            if touching && !was && ctx.ui.mouse.x > -1000.0 {
                self.edge[side] = 1.0;
                ctx.hover_sfx(if side == 0 { 0 } else { 4 });
            }
        }
        self.paddle = p;
    }
}

/// The song download the top-right corner shows. QA (screenshots, the recording, which run
/// without the song server): `TOKI_QA_DOWNLOAD=1` makes one up, going at about 3 MB/s.
fn corner_download(ctx: &Ctx) -> crate::song::Download {
    if std::env::var("TOKI_QA_DOWNLOAD").is_err() {
        return ctx.lib.download.clone();
    }
    let total = 238_500_000u64;
    let done = ((41_800_000.0 + ctx.time as f64 * 3_100_000.0) as u64).min(total);
    let songs_total = 18;
    let mut d = ctx.lib.download.clone();
    d.phase = if done < total { DlPhase::Downloading } else { DlPhase::Done };
    d.songs_total = songs_total;
    d.songs_done = (done as f64 / total as f64 * songs_total as f64) as usize;
    d.bytes_done = done;
    d.bytes_total = total;
    d.speed = 3_100_000.0;
    d
}

/// The largest size up to `size` at which `s` fits `max_w` (never below half).
fn fit_size(g: &crate::gfx::Gfx, f: F, s: &str, size: f32, max_w: f32) -> f32 {
    let w = draw::measure(g, f, s, size, 0.0);
    if w <= max_w {
        size
    } else {
        (size * max_w / w).max(size * 0.5)
    }
}

/// The point `f` (0..1) of the way around a diamond's outline, from the top, clockwise.
fn diamond_at(pts: &[Vec2; 4], f: f32) -> Vec2 {
    let f = f.clamp(0.0, 1.0) * 4.0;
    let i = (f.floor() as usize).min(3);
    let t = f - i as f32;
    pts[i] + (pts[(i + 1) % 4] - pts[i]) * t
}

/// A floating island like the menus' top bar (shell.rs): dark, two corners cut.
fn island(r: Rect, a: f32) {
    let c = 16.0;
    let pts = [vec2(r.x + c, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h - c), vec2(r.x + r.w - c, r.y + r.h), vec2(r.x, r.y + r.h), vec2(r.x, r.y + c)];
    draw::poly(&pts.map(|p| p + vec2(0.0, 10.0)), alpha(BLACK, 0.22 * a));
    draw::poly(&pts, alpha(Color::new(0.06, 0.055, 0.09, 1.0), 0.84 * a));
    draw::outline(&pts, 1.0, alpha(WHITE, 0.09 * a), true);
}

// ---------------------------------------------------------------------- the recording

/// The recording (`--record` with `TOKI_REC_ONBOARDING=1`): the setup plays itself through
/// like a player would, with natural pauses and a pointer that moves between the choices:
/// Deutsch and back to English, guest, the default output (and its test sound), a nudge of
/// the sensitivity, a few taps along the metronome, Discord yes, no tutorial, the main menu.
#[derive(Default)]
struct Demo {
    /// The pointer: where it is, where it's going (from, to, start, length), held down.
    mouse: Vec2,
    path: Option<(Vec2, Vec2, f32, f32)>,
    /// Sweeping side to side: (start, length, width, centre x).
    sweep: Option<(f32, f32, f32, f32)>,
    down: bool,
    /// Which step the actions below belong to, and how many already ran.
    at: Option<(usize, bool)>,
    done: usize,
    clock: f32,
    /// Calibration: taps so far and the last beat tapped.
    taps: usize,
    last_beat: i64,
    applied_at: Option<f32>,
}

/// One scripted thing at a time into the step.
#[derive(Clone, Copy)]
enum Act {
    /// Glide the pointer to a plate (its choice) or a point.
    To(Choice, f32),
    Point(Vec2, f32),
    Click,
    Press,
    Release,
    Sweep(f32, f32),
}

impl Demo {
    fn script(step: usize, calibrated: bool, vw: f32, vh: f32) -> Vec<(f32, Act)> {
        use Act::*;
        let s = slider_rect(vw, vh);
        let knob = |v: f32| vec2(s.x + s.w * (v - SENS.0) / (SENS.1 - SENS.0), s.y);
        match STEPS[step] {
            Step::Language => vec![
                (0.9, To(Choice::Lang(Lang::De), 0.7)),
                (2.0, Click),
                (3.6, To(Choice::Lang(Lang::Ja), 0.6)),
                (4.5, Click),
                (6.0, To(Choice::Lang(Lang::En), 0.6)),
                (6.9, Click),
                (8.0, To(Choice::Continue, 0.6)),
                (8.9, Click),
            ],
            Step::Account => vec![(1.0, To(Choice::LogIn, 0.6)), (2.3, To(Choice::Guest, 0.5)), (4.6, Click)],
            Step::Audio => vec![(1.0, To(Choice::Device(0), 0.8)), (2.4, To(Choice::Test, 0.7)), (3.3, Click), (6.0, To(Choice::Continue, 0.6)), (6.9, Click)],
            Step::Mouse => vec![
                (0.8, Point(vec2(vw / 2.0, vh / 2.0 + 40.0), 0.6)),
                (1.5, Sweep(3.4, 480.0)),
                (5.1, Point(knob(1.0), 0.7)),
                (6.0, Press),
                (6.1, Point(knob(1.35), 0.8)),
                (7.1, Release),
                (7.4, Point(vec2(vw / 2.0, vh / 2.0 + 40.0), 0.5)),
                (8.0, Sweep(3.0, 350.0)),
                (11.3, To(Choice::Continue, 0.8)),
                (12.4, Click),
            ],
            Step::Timing if calibrated => vec![(1.2, To(Choice::Continue, 0.6)), (2.2, Click)],
            Step::Timing => vec![(1.0, To(Choice::Calibrate, 0.6)), (2.0, Click)],
            Step::Discord => vec![(1.0, To(Choice::Yes, 0.6)), (2.1, Click)],
            Step::Tutorial => vec![(1.0, To(Choice::Yes, 0.6)), (2.0, To(Choice::No, 0.5)), (3.2, Click)],
        }
    }

    /// Run this frame's part of the script on the setup's step: pointer, clicks, keys.
    fn step(&mut self, ctx: &mut Ctx, step: usize, t: f32, calibrated: bool) {
        self.clock += ctx.dt;
        if self.at != Some((step, calibrated)) {
            self.at = Some((step, calibrated));
            self.done = 0;
        }
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let script = Self::script(step, calibrated, vw, vh);
        let mut click = false;
        let was_down = self.down;
        while self.done < script.len() && t >= script[self.done].0 {
            match script[self.done].1 {
                Act::To(choice, len) => {
                    // Aim a little left of the plate's middle, where the words are.
                    let o = Onboarding::plates_for(ctx, step, calibrated);
                    if let Some(p) = o.iter().find(|p| p.choice == choice) {
                        let target = vec2(p.r.x + p.r.w * 0.42, p.r.y + p.r.h * 0.55);
                        self.path = Some((self.mouse, target, self.clock, len));
                    }
                }
                Act::Point(p, len) => self.path = Some((self.mouse, p, self.clock, len)),
                Act::Click => click = true,
                Act::Press => self.down = true,
                Act::Release => self.down = false,
                Act::Sweep(len, w) => self.sweep = Some((self.clock, len, w, self.mouse.x)),
            }
            self.done += 1;
        }
        let before = self.mouse;
        if self.mouse == Vec2::ZERO {
            self.mouse = vec2(vw * 0.62, vh * 0.72);
        }
        if let Some((from, to, t0, len)) = self.path {
            let k = clamp01((self.clock - t0) / len.max(0.01));
            let e = k * k * (3.0 - 2.0 * k);
            // A slight arc, like a hand.
            let mid = (from + to) / 2.0 + vec2(0.0, -(to - from).length() * 0.08);
            let a = from.lerp(mid, e);
            let b = mid.lerp(to, e);
            self.mouse = a.lerp(b, e);
            if k >= 1.0 {
                self.path = None;
            }
        }
        if let Some((t0, len, w, x0)) = self.sweep {
            let k = (self.clock - t0) / len;
            if k >= 1.0 {
                self.sweep = None;
            } else {
                // Side to side and back, a bit past the edges, gently at the start and the end.
                let env = clamp01(k / 0.12).min(clamp01((1.0 - k) / 0.12));
                let env = env * env * (3.0 - 2.0 * env);
                self.mouse.x = x0 + (k * std::f32::consts::TAU * 1.5).sin() * w * env;
            }
        }
        ctx.ui.mouse = self.mouse;
        ctx.ui.mouse_moved = (self.mouse - before).length() > 0.5;
        ctx.ui.down = self.down || click;
        ctx.ui.pressed = click || (self.down && !was_down);
        ctx.ui.released = !self.down && was_down;
    }

    /// Inside the calibration: tap Space along the clicks (a little late, as people do), then
    /// apply.
    fn sub(&mut self, ctx: &mut Ctx) {
        self.clock += ctx.dt;
        ctx.ui.mouse = self.mouse;
        ctx.ui.mouse_moved = false;
        let Some(mt) = ctx.audio.music_time() else { return };
        const LATE: [f64; 8] = [0.024, 0.031, 0.017, 0.028, 0.022, 0.035, 0.019, 0.026];
        let j = LATE[self.taps % LATE.len()];
        let beat = ((mt - j) / 0.6).floor() as i64;
        if self.taps < 9 && beat >= 3 && beat > self.last_beat {
            self.last_beat = beat;
            self.taps += 1;
            crate::input::script_press(KeyCode::Space);
            if self.taps == 9 {
                self.applied_at = Some(self.clock + 1.4);
            }
        }
        if self.applied_at.is_some_and(|t| self.clock >= t) {
            self.applied_at = None;
            crate::input::script_press(KeyCode::Enter);
        }
    }
}

impl Onboarding {
    /// The plates of `step` without a setup at hand (the recording aims at them).
    fn plates_for(ctx: &Ctx, step: usize, calibrated: bool) -> Vec<Plate> {
        let mut o = Onboarding::base(ctx, step);
        if calibrated {
            o.calibrated = Some(ctx.settings.audio_offset_ms);
        }
        o.plates(ctx)
    }
}
