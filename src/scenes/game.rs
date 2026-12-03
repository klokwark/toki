//! Gameplay: one paddle on a lit 3D court; balls launched from a stadium
//! screen arrive exactly on the beat. Six note types, spring-driven camera
//! and paddle, sample-accurate hit sounds.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::analysis::BANDS;
use crate::app::{Ctx, Scene};
use crate::audio::MusicOpts;
use crate::chart::{flight_pos, flights, Chart, Difficulty, Flight, Note, NoteKind, DASH_SPEED, PADDLE_SPEED};
use crate::gfx::balls;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::stage::StageLook;
use crate::gfx::Gfx;
use crate::settings::{ScoreRecord, Scores};
use crate::keybinds::Action;
use crate::show::{Fx, Section, Show};
use crate::sfx::Sfx;
use crate::song::{LoadedSong, SongEntry};
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

// ------------------------------------------------------------------ world layout

/// Court depth: balls spawn at z = LEN and land on the paddle line at z = 0.
const LEN: f32 = 3.3;
/// RESUME, RESTART, SETTINGS, QUIT.
const PAUSE_ITEMS: usize = 4;
/// The giant LED stage screen behind the court (same framing as the 2D original).
const WALL_Z: f32 = LEN + 0.15;
const CATCH_DELAY: f64 = 0.006;
// Classic court projection (the original look): eye 1.3 up, 1.75 behind the paddle line.
const FOCAL: f32 = 760.0;
const CAM_H: f32 = 1.30;
const CAM_BACK: f32 = 1.75;
const HORIZON: f32 = 300.0;

thread_local! {
    /// Horizon height on screen: lower on a portrait (9:16) screen so the court sits in the
    /// lower half and the sky above it holds the visuals.
    static HORIZON_Y: std::cell::Cell<f32> = const { std::cell::Cell::new(HORIZON) };
    /// Theme camera move on top of the classic court view: (yaw, lift, dolly).
    static COURT_CAM: std::cell::Cell<(f32, f32, f32)> = const { std::cell::Cell::new((0.0, 0.0, 0.0)) };
}

/// Pivot of the court yaw (middle of the court).
const YAW_PIVOT: f32 = LEN * 0.45;

fn set_horizon(vh: f32) {
    HORIZON_Y.with(|h| h.set(HORIZON + (vh - 1080.0).max(0.0) * 0.6));
}

/// Project a court point (x across, y height, z depth) to virtual screen space.
fn proj2d(cx: f32, p: Vec3) -> (Vec2, f32) {
    let (q, s, _) = proj_cam(cx, HORIZON_Y.with(|h| h.get()), COURT_CAM.with(|c| c.get()), p);
    (q, s)
}

/// [`proj2d`] for a given horizon height and theme camera move (yaw, lift, dolly); also returns
/// the point's depth in front of the eye (the drawing clamps it at 0.35).
pub(crate) fn proj_cam(cx: f32, horizon: f32, (yaw, lift, dolly): (f32, f32, f32), p: Vec3) -> (Vec2, f32, f32) {
    let p = if yaw != 0.0 {
        let (sn, cs) = yaw.sin_cos();
        let dz = p.z - YAW_PIVOT;
        vec3(p.x * cs - dz * sn, p.y, YAW_PIVOT + p.x * sn + dz * cs)
    } else {
        p
    };
    let depth = p.z + CAM_BACK + dolly;
    let s = FOCAL / depth.max(0.35);
    (vec2(cx + p.x * s, horizon + (CAM_H + lift - p.y) * s), s, depth)
}

/// The Studio preview's frame: virtual units, 16:9, whatever the texture's pixel size.
pub const FRAME: Vec2 = vec2(1920.0, 1080.0);

/// A ball in the Studio's preview, in frame units ([`FRAME`]).
#[derive(Clone, Debug)]
pub struct BallMark {
    /// Index in the chart's notes.
    pub src: usize,
    pub kind: NoteKind,
    /// The ball's centre now (in the air), or its centre at landing when it isn't in the air.
    pub pos: Vec2,
    /// Its on-screen radius.
    pub r: f32,
    /// Its landing spot on the paddle line (on the floor: `studio_lane_at(_, 0.0)` inverts it).
    pub land: Vec2,
    /// Its launch spot at the far wall (on the floor: `studio_lane_at(_, studio_court_len())`
    /// inverts it). Prism shards: the group's.
    pub far: Vec2,
    /// 24 samples of the ball's centre over its whole flight, far wall to paddle line.
    pub path: Vec<Vec2>,
}

/// The camera of the Studio preview's last rendered frame (what [`BallMark`]s map through).
#[derive(Clone, Copy)]
struct StudioView {
    shake: Vec2,
    zoom: f32,
    /// Roll in degrees.
    rot: f32,
    flip: f32,
    court: (f32, f32, f32),
    /// Visual song time of the frame.
    tj: f64,
}

impl Default for StudioView {
    fn default() -> Self {
        StudioView { shake: Vec2::ZERO, zoom: 1.0, rot: 0.0, flip: 1.0, court: (0.0, 0.0, 0.0), tj: 0.0 }
    }
}

/// [`proj2d`] with the court camera at rest (song select draws the level worlds with it).
pub fn rest_proj(cx: f32, vh: f32, p: Vec3) -> (Vec2, f32) {
    let z = (p.z + CAM_BACK).max(0.35);
    let s = FOCAL / z;
    (vec2(cx + p.x * s, HORIZON + (vh - 1080.0).max(0.0) * 0.6 + (CAM_H - p.y) * s), s)
}

/// The level-complete screen: the title band's height on screen (share of the height) and how
/// long it holds before the results (s after the slam).
const CLEAR_Y: f32 = 0.40;
const CLEAR_HOLD: f32 = 2.7;

/// The HIDE UI button on the start screen (bottom right).
fn hide_ui_btn(vw: f32, vh: f32) -> Rect {
    if crate::mobile::active() && vw > vh {
        // Sideways phone: the bottom belongs to the slider and BOUNCE.
        return Rect::new(40.0, 150.0, 190.0, 44.0);
    }
    Rect::new(vw - 230.0, vh - 84.0 - crate::mobile::hud_lift(vw, vh), 190.0, 44.0)
}

/// Where the court floor ends toward the camera: just in front of the eye, so its near edge
/// is never on screen however the theme camera moves (yawed corners included).
fn court_near() -> f32 {
    let (yaw, _, dolly) = COURT_CAM.with(|c| c.get());
    let (sn, cs) = yaw.sin_cos();
    let dz = (0.45 - CAM_BACK - dolly - YAW_PIVOT + 1.08 * sn.abs()) / cs.max(0.3);
    ((YAW_PIVOT + dz) / LEN).min(-0.18)
}

/// Set the theme's court camera move for this frame (zero for every other song).
fn set_court_cam(c: (f32, f32, f32)) {
    COURT_CAM.with(|x| x.set(c));
}
const SMASH_WIN: f64 = 0.13;
/// Seconds a tick stays on the hit-error bar.
const ERR_LIFE: f32 = 4.0;
/// Half height of the perfect-zone ticks (paddle and landing guides share it).
const TICK_H: f32 = 6.0;
/// Smash balls are always hot pink so they read against any song colour.
const SMASH_COL: Color = Color { r: 1.0, g: 0.24, b: 0.52, a: 1.0 };
const SPIKE_COL: Color = Color { r: 1.0, g: 0.16, b: 0.2, a: 1.0 };
/// Comets burn white-hot orange; eclipses wear a pale gold corona.
const COMET_COL: Color = Color { r: 1.0, g: 0.62, b: 0.22, a: 1.0 };
const CLASSIC_COMET: [Color; 4] = [COMET_COL, hex(0xffd890), hex(0xfff4d0), hex(0xff2a10)];

/// The classic HUD look (every song without a themed skin).
fn classic_skin() -> super::visualizer::Skin {
    super::visualizer::Skin {
        digits: F::Hero,
        digit_scale: 1.0,
        label: F::UiBold,
        title: F::Hero,
        judge: F::Hero,
        judge_scale: 1.0,
        streak: t!("menus.game.streak"),
        life: t!("menus.game.life"),
        drive: "DRIVE",
        top: WHITE,
        bottom: WHITE,
        shade: BLACK,
        bar: WHITE,
        bar_off: alpha(WHITE, 0.1),
        drive_col: AMBER,
        perfect: (Judge::Perfect.color(), Judge::Perfect.color()),
        great: Judge::Great.color(),
        good: Judge::Good.color(),
        miss: Judge::Miss.color(),
    }
}
const CORONA_COL: Color = Color { r: 1.0, g: 0.93, b: 0.76, a: 1.0 };
const ECLIPSE_WHITE: Color = Color { r: 0.92, g: 0.95, b: 1.0, a: 1.0 };
/// How far beyond the court a comet waits before it streaks in.
const COMET_Z: f32 = LEN * 4.2;

/// Spectrum colours of prism shards (by shard index).
fn prism_col(idx: u8, n: u8) -> Color {
    let hues = if n <= 2 { [0.95f32, 0.52, 0.52] } else { [0.95f32, 0.14, 0.55] };
    hsv(hues[(idx as usize).min(2)], 0.78, 1.0)
}

fn ball_r(k: NoteKind) -> f32 {
    match k {
        NoteKind::Tap | NoteKind::Curve => 0.062,
        NoteKind::Smash => 0.08,
        NoteKind::Chain => 0.036,
        NoteKind::Spike => 0.07,
        NoteKind::Slide => 0.066,
        NoteKind::Prism => 0.06,
        NoteKind::Comet => 0.078,
        NoteKind::Eclipse => 0.08,
    }
}

/// A prism group: one white ball that splits on a beat into coloured shards.
#[derive(Clone, Copy)]
struct PrismGrp {
    idx: u8,
    n: u8,
    /// Landing time of the first shard, split time, split position.
    t_first: f64,
    ts: f64,
    xs: f32,
    x_far: f32,
}

/// The darkness an eclipse ball brings: from its spawn until `end`.
#[derive(Clone, Copy)]
struct EclipseRt {
    note: usize,
    spawn: f64,
    end: f64,
}

#[derive(Clone, Copy, Default)]
pub struct Mods {
    /// Practice at this speed in percent (0 = not practice): no fail, nothing saved or
    /// uploaded, A-B section loop.
    pub practice: u8,
    pub no_fail: bool,
    pub auto: bool,
    pub mirror: bool,
    /// A human-like player (for video exports): real judging, small misses, ~97% accuracy.
    pub bot: bool,
    /// The dev console's bot styles (perfect, full combo, a mix…): with `bot`, every ball's
    /// judgement is drawn from these shares of PERFECT / GREAT / GOOD / MISS (per ball, the
    /// same each run) instead of the paddle's real position. None = the human-like bot.
    pub bot_mix: Option<[f32; 4]>,
    /// Start with the HUD hidden (H shows / hides it during the song).
    pub hide_ui: bool,
}

pub struct Launch {
    pub entry: SongEntry,
    pub diff: Difficulty,
    pub chart: Chart,
    pub song: Arc<LoadedSong>,
    pub mods: Mods,
    /// Song time to start from (editor test play).
    pub start_at: f64,
    /// Scene to return to instead of results (editor).
    pub return_to: Option<Box<dyn Scene>>,
    pub tutorial: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Judge {
    Perfect,
    Great,
    Good,
    Miss,
}

impl Judge {
    pub fn color(self) -> Color {
        match self {
            Judge::Perfect => hex(0xfff4c2),
            Judge::Great => hex(0x5ad1ff),
            Judge::Good => hex(0x8dff6a),
            Judge::Miss => hex(0xff4d6a),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Judge::Perfect => "PERFECT",
            Judge::Great => "GREAT",
            Judge::Good => "GOOD",
            Judge::Miss => "MISS",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum NState {
    Pending,
    /// Smash caught by position, waiting for a late button press.
    Caught,
    /// Slide head caught; riding the paddle.
    Sliding,
    Hit,
    Missed,
    Dodged,
}

#[derive(Clone)]
struct NoteRt {
    n: Note,
    /// The ball's index in the chart it was built from (`chart.notes`).
    src: usize,
    /// Its flight: launch point, path shape, seconds in the air (chart::flights).
    f: Flight,
    state: NState,
    press: Option<f64>,
    judged_at: f64,
    smashed: bool,
    out_x: f32,
    hit_u: f32,
    sound: Option<u64>,
    slide_lost: f32,
    slide_tick: f64,
    prism: Option<PrismGrp>,
    /// One-shot visual event done (prism split / comet impact).
    fired: bool,
}

struct Popup {
    text: &'static str,
    color: Color,
    world: Vec3,
    t: f32,
    rainbow: bool,
    big: bool,
    jitter: f32,
}

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Ready(f32),
    Playing,
    Paused,
    Countdown(f32),
    Failed(f32),
    Cleared(f32),
}

#[derive(Clone, Copy, Default)]
pub struct Extra {
    pub chain_hit: u32,
    pub chain_total: u32,
    pub dodge_ok: u32,
    pub dodge_total: u32,
    pub slide_ok: u32,
    pub slide_total: u32,
}

pub struct ResultData {
    pub entry: SongEntry,
    pub diff: Difficulty,
    pub chart: Chart,
    pub song: Arc<LoadedSong>,
    pub mods: Mods,
    pub score: u64,
    pub accuracy: f32,
    pub counts: [u32; 4],
    pub smashes: u32,
    pub max_combo: u32,
    pub failed: bool,
    pub full_combo: bool,
    pub timeline: Vec<(f32, Judge)>,
    pub new_best: bool,
    pub prev_best: Option<ScoreRecord>,
    pub grade: String,
    pub tutorial: bool,
    pub extra: Extra,
    /// Random id for this run, sent with the score (and kept in the offline queue) so the
    /// server stores it once even if an upload is retried.
    pub run_id: String,
}

/// How long a PERFECT SECTION moment lasts (s).
const PERFECT_MOMENT: f64 = 0.75;

#[derive(Clone, Copy, PartialEq)]
enum Exit {
    Quit,
    Restart,
}

enum Ev {
    Catch(Judge, bool, NoteKind),
    Miss(NoteKind),
    Chain(bool),
    Spike(bool),
    SlideTick,
    SlideEnd(bool),
}

pub struct Game {
    entry: SongEntry,
    diff: Difficulty,
    chart: Chart,
    song: Arc<LoadedSong>,
    mods: Mods,
    tutorial: bool,
    return_to: Option<Box<dyn Scene>>,
    start_at: f64,

    t: f64,
    started: bool,
    approach: f64,
    /// The longest flight of any ball (seconds): how far ahead of a ball's landing to look.
    max_fly: f64,
    beat_len: f64,
    end_time: f64,

    paddle: f32,
    paddle_v: f32,
    half_w: f32,
    hist: VecDeque<(f64, f32)>,
    trail: VecDeque<(f32, f32)>,
    using_mouse: bool,
    /// The controller's stick drove the paddle this frame.
    stick: bool,
    last_mouse: Vec2,

    notes: Vec<NoteRt>,
    /// The notes as they were at the start (practice loops re-arm them).
    notes_init: Vec<NoteRt>,
    first: usize,
    /// Practice: the looped section (song time of A and B).
    loop_a: Option<f64>,
    loop_b: Option<f64>,
    /// Hit-error bar: recent smash timing errors (ms, age) and all of this run's errors.
    errors: VecDeque<(f32, f32)>,
    smash_errs: Vec<f32>,
    /// Settings → REDUCE FLASHING (mirrored each update for the draw code).
    calm: bool,
    /// Seconds left before the clock follows the music again after a practice seek.
    seek_hold: f32,
    /// Paddle / trail styles for this run (Settings → STYLE, if unlocked).
    paddle_style: &'static str,
    trail_style: &'static str,
    /// The run has been handed to the results. This scene keeps getting `update()` while the
    /// transition covers it and the end-of-song timers stay past their mark, so everything that
    /// ends a run (local best, offset data, the score upload) must happen only once. A restart
    /// builds a fresh `Game`, so this starts unset for every play.
    finished: bool,
    /// Discord: when the song started (unix ms, at the current speed), kept while paused.
    presence_start: std::cell::Cell<Option<i64>>,

    score: u64,
    shown_score: f64,
    combo: u32,
    max_combo: u32,
    counts: [u32; 4],
    extra: Extra,
    smashes: u32,
    acc_sum: f32,
    judged: u32,
    health: f32,
    shown_health: f32,
    od: f32,
    od_until: f64,
    timeline: Vec<(f32, Judge)>,

    phase: Phase,
    pause_sel: usize,
    /// Time in the pause menu (its plates snap in one after the other), and the entrance ticks.
    pause_t: f32,
    pause_ticks: super::style::Ticks,
    /// SETTINGS from the pause menu.
    settings: Option<Box<super::settings::SettingsScene>>,
    popups: Vec<Popup>,
    wall_hits: Vec<(f32, f32)>,
    rail_pulses: Vec<f32>,
    peaks: [f32; 40],
    spectrum: [f32; BANDS],

    // Springs & feel.
    cam_kick: Spring2,
    cam_zoom: Spring,
    cam_roll: Spring,
    cam_intro: f32,
    pad_sq: Spring,
    pad_rec: Spring,
    pad_flash: f32,
    combo_bump: Spring,
    /// Per-digit bump of the score (7 digits, more for scores past 9,999,999).
    digit_bump: [Spring; SCORE_DIGITS_MAX],
    last_digits: [u8; SCORE_DIGITS_MAX],
    hud_in: f32,
    /// HUD hidden (H): it slides out; judgements and toasts stay off.
    hud_hidden: bool,
    flash: f32,
    flash_color: Color,
    impact: f32,
    wall_flash: f32,
    key_flash: f32,
    banner: Option<(String, f32, Color)>,
    want_exit: Option<Exit>,
    show: Show,
    show_t: f64,
    /// Hue offset driven by the song's sections (smoothed).
    hue_shift: f32,
    /// The song's prepared loop took over the music at the CLEAR slam (it carries on into
    /// the results screen).
    loop_started: bool,
    /// Seconds into the clear phase when the CLEAR band starts (synced to the whoosh).
    clear_at: f32,
    eclipses: Vec<EclipseRt>,
    /// Current eclipse darkness 0..1 (smoothed).
    dark: f32,
    /// Burn marks left on the floor by comets: (x, age).
    scorches: Vec<(f32, f32)>,
    /// Background video (the song's own, or the default from settings).
    video: Option<crate::video::Video>,
    /// Phones: the paddle slider, tap-to-smash and the pause button (mobile.rs).
    touch: crate::mobile::Controls,
    /// Visualizer theme (songs marked "visualizer"): B&W level, visualizer sky, karaoke lyrics.
    viz: Option<super::visualizer::Viz>,
    /// The level's signed script (docs/SCRIPTS.md): its decorations, drawn behind and in front
    /// of the court. None without one, or when it isn't signed by both Toki keys.
    script: Option<crate::script::Script>,
    /// Last catch (song time) for the script's `hit`.
    script_hit_t: f64,
    /// Perfect sections: the part being played (index into show.parts), its PERFECT count and
    /// whether everything in it was PERFECT so far.
    psec: (usize, u32, bool),
    /// The last PERFECT SECTION moment (song time) and whether the camera may swing (no ball
    /// lands during it).
    pmoment: (f64, bool),
    /// Comet colours: glow, core, trail head, trail end (themes may cool the fire down).
    comet: [Color; 4],
    /// The theme's HUD look.
    skin: super::visualizer::Skin,
    /// Song time up to which sung words have triggered camera hits.
    lyric_t: f64,
    // Screen-space juice: shockwave ripples (screen pos, age, strength), zoom blur,
    // impact frames, prism rainbow, catch light pillars, floor waves.
    ripples: Vec<(Vec2, f32, f32)>,
    zoom_k: f32,
    zoom_at: Vec2,
    impact_t: f32,
    rainbow: f32,
    spin: f32,
    prism_chroma: f32,
    /// Glass shatter lens burst (screen pos, 1 -> 0).
    lens_burst: (Vec2, f32),
    pillars: Vec<(f32, f32, Color, f32)>,
    floor_waves: Vec<(f32, Color, bool)>,
    last_sec: Option<Section>,
    last_bar: i64,
    last_lp: f32,
    lyrics: Vec<(f64, String)>,
    /// The Studio's live preview (`for_studio`): no READY card, results or pause menu, the bot
    /// plays, and the clock only runs while the Studio plays.
    studio: bool,
    studio_playing: bool,
    /// The main menu's backdrop (`for_menu`): no balls, no paddle, the clock set from outside.
    menu_bg: bool,
    /// Studio preview playback speed.
    studio_rate: f64,
    /// Hit sounds to cancel on the next update (a chart hot-reload has no audio at hand).
    stale_sounds: Vec<u64>,
    /// The Studio preview's last frame: its camera and time (studio_balls & co. map onto it).
    view: StudioView,
    /// The Studio asked for the HUD over its preview.
    studio_hud: bool,
    /// Virtual size of the last frame drawn (the Studio preview's FRAME, or the window's).
    drawn_size: Vec2,
}

/// The chart's balls, ready to fly: mirrored if asked, with their flights (chart::flights: the
/// seeded launch points, banks and curves, or the chart's own flight controls) and prism groups
/// (each group splits on the beat nearest mid-flight and flies at its first ball's speed). Balls
/// before `start_at` are left out; the flights are always those of the whole chart, so a ball
/// flies the same way however far into the song a run starts.
fn build_notes(entry: &SongEntry, diff: Difficulty, chart: &Chart, mods: &Mods, approach: f64, start_at: f64) -> Vec<NoteRt> {
    let mut all = chart.notes.clone();
    if mods.mirror {
        for n in all.iter_mut() {
            n.mirror();
        }
    }
    let fl = flights(&entry.id, diff, &all, approach);
    let mut notes: Vec<NoteRt> = Vec::new();
    for (src, (n, f)) in all.into_iter().zip(fl).enumerate() {
        if n.t < start_at - 0.01 {
            continue;
        }
        notes.push(NoteRt {
            n,
            src,
            f,
            state: NState::Pending,
            press: None,
            judged_at: 0.0,
            smashed: false,
            out_x: 0.0,
            hit_u: 0.0,
            sound: None,
            slide_lost: 0.0,
            slide_tick: 0.0,
            prism: None,
            fired: false,
        });
    }
    let beat_len = 60.0 / entry.meta.bpm.max(30.0);
    // Group consecutive prism notes; each group splits on the beat nearest mid-flight.
    let mut i = 0;
    while i < notes.len() {
        if notes[i].n.kind != NoteKind::Prism {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < notes.len() && j - i < 3 && notes[j].n.kind == NoteKind::Prism && notes[j].n.t - notes[j - 1].n.t <= beat_len * 1.1 {
            j += 1;
        }
        let t_first = notes[i].n.t;
        let off = entry.meta.offset;
        // The whole group flies at its first ball's speed.
        let fly = notes[i].f.time;
        // Split on the last beat that still leaves time to read the shards.
        let latest = t_first - (fly * 0.45).max(0.42);
        let grid = beat_len / 2.0;
        let mut ts = off + ((latest - off) / grid).floor() * grid;
        if ts < t_first - fly * 0.85 {
            ts = latest;
        }
        let mean = notes[i..j].iter().map(|n| n.n.x).sum::<f32>() / (j - i) as f32;
        let x_far = notes[i].f.x_far;
        let p_s = (1.0 - (t_first - ts) / fly) as f32;
        let xs = lerp(x_far, mean, p_s.clamp(0.0, 1.0));
        let arc = notes[i].f.arc;
        for k in i..j {
            notes[k].prism = Some(PrismGrp { idx: (k - i) as u8, n: (j - i) as u8, t_first, ts, xs, x_far });
            notes[k].f = Flight { x_far, bank: 0.0, curve: 0.0, swing: 0.0, arc, time: fly };
        }
        i = j;
    }
    notes
}

/// Eclipses ("black holes"): the darkness is ended by the next comet's impact; without one, by
/// the next build / drop (if close) or after two bars.
fn build_eclipses(notes: &[NoteRt], show: &Show, beat_len: f64) -> Vec<EclipseRt> {
    let mut eclipses = Vec::new();
    for (k, n) in notes.iter().enumerate() {
        if n.n.kind != NoteKind::Eclipse {
            continue;
        }
        let comet = notes.iter().skip(k + 1).find(|c| c.n.kind == NoteKind::Comet).map(|c| c.n.t).filter(|t| t - n.n.t < beat_len * 48.0);
        let next = show.parts.iter().find(|p| p.t > n.n.t + beat_len && matches!(p.section, Section::Build | Section::Drop)).map(|p| p.t);
        let end = match (comet, next) {
            (Some(t), _) => t,
            (None, Some(t)) if t - n.n.t < beat_len * 26.0 => t,
            _ => n.n.t + beat_len * 8.0,
        };
        eclipses.push(EclipseRt { note: k, spawn: n.n.t - n.f.time, end });
    }
    eclipses
}

/// Video export: the whole song, played by the bot, from the intro push-in.
pub fn record_game(ctx: &mut Ctx, song_id: &str, diff: usize) -> Box<dyn Scene> {
    let e = ctx.lib.find(song_id).cloned().or_else(|| ctx.lib.songs.first().cloned()).expect("no songs");
    assert!(!e.protected(), "level packages can't be recorded");
    let (buf, _) = e.decode_audio().expect("decode");
    let a = crate::analysis::analyze(&buf, &|_| {});
    let song = Arc::new(LoadedSong { id: e.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(a) });
    ctx.put_cache(song.clone());
    let d = Difficulty::from_index(diff);
    let chart = e.load_chart(d).expect("chart");
    let mut g = Game::new(
        ctx,
        Launch { entry: e, diff: d, chart, song, mods: Mods { bot: true, ..Default::default() }, start_at: std::env::var("TOKI_REC_START").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0), return_to: None, tutorial: false },
    );
    g.phase = Phase::Playing;
    g.cam_intro = 0.0;
    g.hud_in = 0.0;
    Box::new(g)
}

/// `toki --play <song folder | level.toki> [--diff 0-4] [--at seconds]`: straight into the
/// level as a practice run (nothing saved or uploaded). The Toki Editor's "Play in Euphonia".
pub fn play_direct(ctx: &mut Ctx, e: SongEntry, diff: Difficulty, at: f64) -> Box<dyn Scene> {
    let (buf, _) = e.decode_audio().unwrap_or_else(|err| panic!("--play: {err}"));
    let a = crate::analysis::analyze(&buf, &|_| {});
    let song = Arc::new(LoadedSong { id: e.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(a) });
    ctx.put_cache(song.clone());
    let (diff, chart) = std::iter::once(diff)
        .chain(Difficulty::WITH_ULTRA)
        .find_map(|d| e.load_chart(d).map(|c| (d, c)))
        .unwrap_or_else(|| panic!("--play: {} has no chart", e.id));
    if ctx.lib.find(&e.id).is_none() {
        ctx.lib.songs.push(e.clone());
    }
    let mods = Mods { practice: 100, ..Default::default() };
    Box::new(Game::new(ctx, Launch { entry: e, diff, chart, song, mods, start_at: at.max(0.0), return_to: None, tutorial: false }))
}

/// Debug entry used by `--shot game`.
pub fn debug_game(ctx: &mut Ctx, at: f64) -> Box<dyn Scene> {
    // QA: TOKI_SHOT_SONG=<id>, TOKI_SHOT_DIFF=0..3 (default: pretend, expert).
    let want = std::env::var("TOKI_SHOT_SONG").unwrap_or_else(|_| "rezadead-pretend".into());
    let diff = Difficulty::from_index(std::env::var("TOKI_SHOT_DIFF").ok().and_then(|v| v.parse().ok()).unwrap_or(3));
    let e = ctx.lib.find(&want).cloned().or_else(|| ctx.lib.songs.first().cloned()).expect("no songs");
    // QA: TOKI_SHOT_STUDIO=1 takes the Studio's preview path instead (a seek to the start time,
    // then playing), to check that scrubbing lands on what a player sees.
    if std::env::var("TOKI_SHOT_STUDIO").is_ok() {
        let mut g = Game::for_studio(ctx, &e, diff);
        g.studio_seek(ctx, at);
        g.studio_play(ctx, true);
        return Box::new(g);
    }
    let (buf, _) = e.decode_audio().expect("decode");
    let a = crate::analysis::analyze(&buf, &|_| {});
    let song = Arc::new(LoadedSong { id: e.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(a) });
    let chart = e.load_chart(diff).expect("chart");
    let mut g = Game::new(
        ctx,
        Launch { entry: e, diff, chart, song, mods: Mods { auto: true, ..Default::default() }, start_at: at, return_to: None, tutorial: false },
    );
    g.phase = Phase::Playing;
    // QA: TOKI_SHOT_PAUSED=<menu row> opens the pause menu on that row.
    if let Some(sel) = std::env::var("TOKI_SHOT_PAUSED").ok().and_then(|v| v.parse().ok()) {
        g.phase = Phase::Paused;
        g.pause_sel = sel;
        if std::env::var("TOKI_SHOT_SETTINGS").is_ok() {
            g.settings = Some(Box::new(super::settings::SettingsScene::overlay(ctx)));
        }
    }
    // QA: TOKI_SHOT_READY=1 shows the start card; TOKI_SHOT_CLEAR=<fc|ap|any> the song's
    // ending (TRACK CLEAR / FULL COMBO / ALL PERFECT) a moment after it lands.
    if std::env::var("TOKI_SHOT_READY").is_ok() {
        g.phase = Phase::Ready(0.0);
    }
    if let Ok(v) = std::env::var("TOKI_SHOT_CLEAR") {
        g.counts = match v.as_str() {
            "ap" => [300, 0, 0, 0],
            "fc" => [260, 30, 10, 0],
            _ => [250, 30, 10, 10],
        };
        g.judged = g.notes.len() as u32;
        g.phase = Phase::Cleared(-0.5);
    }
    g.cam_intro = 10.0;
    g.hud_in = 1.0;
    if world_only() {
        // Every ball far in the future: none flies, nothing is hit.
        for n in g.notes.iter_mut() {
            n.n.t += 1.0e6;
        }
    }
    Box::new(g)
}

/// QA: TOKI_SHOT_WORLD=1 draws just the level's world (no balls, no paddle), for key art and
/// menu backdrops.
fn world_only() -> bool {
    static W: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *W.get_or_init(|| std::env::var("TOKI_SHOT_WORLD").is_ok())
}

/// QA: TOKI_SHOT_CLEAN=1 hides the AUTO tag on the HUD (store / website screenshots).
fn shot_clean() -> bool {
    static C: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *C.get_or_init(|| std::env::var("TOKI_SHOT_CLEAN").is_ok())
}

/// QA: `--shot gamestudio <out.png>` takes the Studio's preview path: the game at
/// TOKI_SHOT_START (TOKI_SHOT_SONG / TOKI_SHOT_DIFF as for `game`; TOKI_SHOT_PLAY=1 plays on from
/// there) rendered with `studio_render` into a smaller viewport with a border, a circle on every
/// `studio_balls` mark, its path, landing and launch points, and every kind's `ball_icon`. The
/// circles must sit on the balls.
pub fn debug_game_studio(ctx: &mut Ctx, at: f64) -> Box<dyn Scene> {
    let want = std::env::var("TOKI_SHOT_SONG").unwrap_or_else(|_| "rezadead-pretend".into());
    let diff = Difficulty::from_index(std::env::var("TOKI_SHOT_DIFF").ok().and_then(|v| v.parse().ok()).unwrap_or(3));
    let e = ctx.lib.find(&want).cloned().or_else(|| ctx.lib.songs.first().cloned()).expect("no songs");
    let mut game = Game::for_studio(ctx, &e, diff);
    game.studio_seek(ctx, at);
    if std::env::var("TOKI_SHOT_PLAY").is_ok() {
        game.studio_play(ctx, true);
    }
    Box::new(StudioShot { game, tex: None })
}

/// The `gamestudio` QA scene: a stand-in for the Studio's viewport.
struct StudioShot {
    game: Game,
    tex: Option<Texture2D>,
}

impl StudioShot {
    /// The viewport (virtual units of the window).
    fn rect(g: &Gfx) -> Rect {
        let w = (g.vw * 0.66).round();
        let h = (w * 9.0 / 16.0).round();
        Rect::new(60.0, ((g.vh - h) / 2.0).round(), w, h)
    }
}

impl Scene for StudioShot {
    fn name(&self) -> &'static str {
        "gamestudio"
    }
    fn song_time(&self) -> Option<f64> {
        Some(self.game.studio_time())
    }
    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let _ = self.game.update(ctx);
        None
    }
    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        draw_rectangle(0.0, 0.0, vw, vh, hex(0x14121e));
        let r = Self::rect(&ctx.gfx);
        let k = ctx.gfx.fb_h / vh;
        self.tex = self.game.studio_render(ctx, ((r.w * k).round() as u32, (r.h * k).round() as u32));
        // Drawn after the preview in the outer frame's world layer: it must land where it would
        // have without the preview in between (an amber frame just outside the viewport).
        let o = 10.0;
        draw_rectangle_lines(r.x - o, r.y - o, r.w + 2.0 * o, r.h + 2.0 * o, 4.0, AMBER);
    }
    fn draw(&mut self, ctx: &mut Ctx) {
        let g = &ctx.gfx;
        let r = Self::rect(g);
        draw_rectangle(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0, WHITE);
        if let Some(t) = &self.tex {
            draw_texture_ex(t, r.x, r.y, WHITE, DrawTextureParams { dest_size: Some(r.size()), ..Default::default() });
        }
        let to = |p: Vec2| vec2(r.x + p.x / FRAME.x * r.w, r.y + p.y / FRAME.y * r.h);
        let k = r.w / FRAME.x;
        let marks = self.game.studio_balls();
        for m in &marks {
            for w in m.path.windows(2) {
                let (a, b) = (to(w[0]), to(w[1]));
                draw_line(a.x, a.y, b.x, b.y, 1.5, alpha(hex(0x40e0ff), 0.8));
            }
            let (l, f, p) = (to(m.land), to(m.far), to(m.pos));
            draw_line(l.x - 7.0, l.y, l.x + 7.0, l.y, 2.0, YELLOW);
            draw_line(l.x, l.y - 7.0, l.x, l.y + 7.0, 2.0, YELLOW);
            draw::diamond_line(f, 6.0, 2.0, hex(0x7dff6a));
            draw::ring(p, (m.r * k).max(3.0), 2.0, hex(0x40ff70), 32);
            draw::text(g, F::Mono, &format!("{}", m.src), p.x + m.r * k + 6.0, p.y, 13.0, WHITE, Align::Left);
        }
        // The sprites as UI: every kind, at a few sizes.
        let x0 = r.x + r.w + 60.0;
        let acc = self.game.entry.accent();
        for (i, kind) in balls::KINDS.iter().enumerate() {
            let y = r.y + 30.0 + i as f32 * (r.h - 40.0) / 8.0;
            let tint = if balls::tintable(*kind) { acc } else { WHITE };
            draw::ball_icon(g, *kind, vec2(x0 + 30.0, y), 56.0, tint);
            draw::ball_icon(g, *kind, vec2(x0 + 90.0, y), 26.0, tint);
            draw::ball_icon(g, *kind, vec2(x0 + 120.0, y), 14.0, tint);
            draw::text(g, F::UiBold, &kind.name().to_uppercase(), x0 + 140.0, y, 15.0, TEXT, Align::Left);
        }
        draw::text(g, F::UiBold, &format!("STUDIO PREVIEW  t {:.2}  {} balls", self.game.studio_time(), marks.len()), r.x, r.y - 34.0, 16.0, TEXT, Align::Left);
    }
}

impl Game {
    pub fn new(ctx: &mut Ctx, l: Launch) -> Game {
        assert!(!(ctx.recording && l.entry.protected()), "level packages can't be recorded");
        let speed = ctx.settings.note_speed.clamp(0.5, 2.0) as f64;
        let approach = l.diff.approach() / speed * if l.tutorial { 1.15 } else { 1.0 };
        let notes = build_notes(&l.entry, l.diff, &l.chart, &l.mods, approach, l.start_at);
        let beat_len = 60.0 / l.entry.meta.bpm.max(30.0);
        let last = notes.iter().map(|n| n.n.end()).fold(5.0, f64::max);
        let dur = l.song.buffer.duration();
        let end_time = l.chart.end.unwrap_or(last + 2.2).min(dur);
        let max_fly = notes.iter().map(|n| n.f.time).fold(approach, f64::max);
        let lead = (max_fly + 1.6).max(2.6);
        if l.return_to.is_some() {
            ctx.stop_preview(0.3);
        }
        // Otherwise the (under-water) preview keeps playing behind the READY card.
        ctx.forget_preview();
        // A song plays: the menu player's pause doesn't carry over.
        if ctx.shell.music_paused {
            ctx.shell.music_paused = false;
            ctx.audio.pause_music(false);
        }
        ctx.stage.snap_colors(l.entry.accent(), l.entry.accent2());
        ctx.fx.clear();
        let instant = l.return_to.is_some();
        let s0 = Spring::new(0.0);
        let show = Show::load_or_auto(l.entry.read_text("show.json").as_deref(), &l.song.analysis, l.entry.meta.bpm, l.entry.meta.offset);
        // A song with a prepared loop: decode it now, it plays from the CLEAR screen on.
        if l.entry.has_loop() {
            ctx.prefetch(&l.entry);
        }
        let mut viz = super::visualizer::Viz::for_song(&l.entry, &ctx.gfx);
        let script = crate::script::Script::load(&l.entry).map(|s| s.with_fonts(&ctx.gfx));
        if let Some(v) = &mut viz {
            // Themes time camera tricks around the balls the player has to catch.
            v.set_note_times(notes.iter().filter(|n| n.n.kind != NoteKind::Eclipse).map(|n| n.n.t).collect());
            v.bind(&show, &l.song.analysis, l.diff);
        }
        let lyrics = if viz.is_some() { Vec::new() } else { crate::song::load_lyrics(&l.entry) };
        let eclipses = build_eclipses(&notes, &show, beat_len);
        let video_path = if ctx.settings.videos {
            // (Level packages carry no background video yet; the player's own backdrop still works.)
            l.entry.pkg.is_none().then(|| crate::video::find_in(&l.entry.dir)).flatten().or_else(|| ctx.settings.video_bg.as_ref().map(std::path::PathBuf::from).filter(|p| p.is_file()))
        } else {
            None
        };
        let video = video_path.map(|p| crate::video::Video::open(&p, l.start_at.max(0.0)));
        let mut extra = Extra::default();
        extra.chain_total = notes.iter().filter(|n| n.n.kind == NoteKind::Chain).count() as u32;
        Game {
            half_w: l.diff.paddle_half(),
            entry: l.entry,
            diff: l.diff,
            chart: l.chart,
            song: l.song,
            // Practice never fails.
            mods: Mods { no_fail: l.mods.no_fail || l.mods.practice > 0, ..l.mods },
            tutorial: l.tutorial,
            return_to: l.return_to,
            start_at: l.start_at,
            t: l.start_at - lead,
            started: false,
            approach,
            max_fly,
            beat_len,
            end_time,
            paddle: 0.0,
            paddle_v: 0.0,
            hist: VecDeque::new(),
            trail: VecDeque::new(),
            using_mouse: false,
            stick: false,
            last_mouse: ctx.ui.mouse,
            notes_init: notes.clone(),
            notes,
            first: 0,
            loop_a: None,
            loop_b: None,
            errors: VecDeque::new(),
            smash_errs: Vec::new(),
            finished: false,
            presence_start: std::cell::Cell::new(None),
            loop_started: false,
            calm: ctx.settings.reduce_flashing,
            seek_hold: 0.0,
            paddle_style: {
                let have = crate::cosmetics::unlocked(ctx);
                crate::cosmetics::active(&crate::cosmetics::PADDLES, &ctx.settings.paddle_style, have).id
            },
            trail_style: {
                let have = crate::cosmetics::unlocked(ctx);
                crate::cosmetics::active(&crate::cosmetics::TRAILS, &ctx.settings.trail_style, have).id
            },
            score: 0,
            shown_score: 0.0,
            combo: 0,
            max_combo: 0,
            counts: [0; 4],
            extra,
            smashes: 0,
            acc_sum: 0.0,
            judged: 0,
            health: 1.0,
            shown_health: 1.0,
            od: 0.0,
            od_until: -1.0,
            timeline: Vec::new(),
            phase: if instant { Phase::Playing } else { Phase::Ready(0.0) },
            pause_sel: 0,
            pause_t: 0.0,
            pause_ticks: Default::default(),
            settings: None,
            popups: Vec::new(),
            wall_hits: Vec::new(),
            rail_pulses: Vec::new(),
            peaks: [0.0; 40],
            spectrum: [0.0; BANDS],
            cam_kick: Spring2::default(),
            cam_zoom: s0,
            cam_roll: s0,
            cam_intro: if instant { 10.0 } else { 0.0 },
            pad_sq: s0,
            pad_rec: s0,
            pad_flash: 0.0,
            combo_bump: s0,
            digit_bump: [s0; SCORE_DIGITS_MAX],
            last_digits: [0; SCORE_DIGITS_MAX],
            hud_in: if instant { 1.0 } else { 0.0 },
            hud_hidden: l.mods.hide_ui || ctx.settings.hide_hud,
            flash: 0.0,
            flash_color: WHITE,
            impact: 0.0,
            wall_flash: 0.0,
            key_flash: 0.0,
            banner: None,
            want_exit: None,
            show,
            show_t: l.start_at - 10.0,
            hue_shift: 0.0,
            clear_at: 0.0,
            eclipses,
            dark: 0.0,
            scorches: Vec::new(),
            video,
            touch: Default::default(),
            comet: viz.as_ref().and_then(|v| v.comet_cols()).unwrap_or(CLASSIC_COMET),
            skin: viz.as_ref().and_then(|v| v.skin()).unwrap_or_else(classic_skin),
            viz,
            script,
            script_hit_t: -100.0,
            psec: (usize::MAX, 0, true),
            pmoment: (-100.0, false),
            lyric_t: l.start_at - 1.0,
            ripples: Vec::new(),
            zoom_k: 0.0,
            zoom_at: Vec2::ZERO,
            impact_t: 0.0,
            rainbow: 0.0,
            spin: 0.0,
            prism_chroma: 0.0,
            lens_burst: (Vec2::ZERO, 0.0),
            pillars: Vec::new(),
            floor_waves: Vec::new(),
            last_sec: None,
            last_bar: i64::MIN,
            last_lp: 22000.0,
            lyrics,
            studio: false,
            studio_playing: false,
            menu_bg: false,
            studio_rate: 1.0,
            stale_sounds: Vec::new(),
            view: StudioView::default(),
            studio_hud: false,
            drawn_size: FRAME,
        }
    }

    fn offset_s(&self, ctx: &Ctx) -> f64 {
        ctx.settings.audio_offset_ms as f64 / 1000.0
    }

    /// PERFECT SECTION: when a build, drop or groove of at least 16 notes ends with every one
    /// of them PERFECT, the world slows down for a moment (the song and the balls don't).
    fn perfect_sections(&mut self, ctx: &mut Ctx, tj: f64) {
        // (QA: TOKI_QA_PERFECT=1 lets the AUTO bot earn them too, for screenshots.)
        let qa = std::env::var("TOKI_QA_PERFECT").is_ok();
        if self.phase != Phase::Playing || (self.mods.auto && !qa) || self.tutorial {
            return;
        }
        let idx = self.show.parts.iter().position(|p| tj >= p.t && tj < p.end).unwrap_or(usize::MAX);
        if idx == self.psec.0 {
            return;
        }
        let (was, count, clean) = self.psec;
        self.psec = (idx, 0, true);
        let Some(p) = self.show.parts.get(was) else { return };
        if !(clean && count >= 16 && matches!(p.section, Section::Build | Section::Drop | Section::Groove)) {
            return;
        }
        // The camera swings only when no ball has to be caught meanwhile.
        let free = !self.notes.iter().any(|n| n.state == NState::Pending && n.n.t > tj - 0.05 && n.n.t < tj + PERFECT_MOMENT + 0.1);
        self.pmoment = (tj, free);
        ctx.sfx.play_ex(&ctx.audio, Sfx::WhooshLight, 0.7, 0.0, 0.8);
        ctx.sfx.play_ex(&ctx.audio, Sfx::UiSting, 0.9, 0.0, 1.3);
        if let Some(v) = &mut self.viz {
            v.on_perfect_section();
        }
    }

    /// The PERFECT SECTION moment now: 0 off .. 1 full (rises fast, holds, fades).
    fn perfect_moment(&self, tj: f64) -> f32 {
        let d = (tj - self.pmoment.0) as f32;
        if !(0.0..PERFECT_MOMENT as f32).contains(&d) {
            return 0.0;
        }
        let up = clamp01(d / 0.06);
        let down = 1.0 - clamp01((d - 0.42) / (PERFECT_MOMENT as f32 - 0.42));
        up.min(down)
    }

    /// What the level's script sees this frame (script.rs).
    fn script_info(&self, ctx: &Ctx, tj: f64) -> crate::script::Info {
        let hit_at = |xs: &[(f64, f32)], rate: f32| {
            let i = xs.partition_point(|k| k.0 <= tj);
            if i == 0 {
                0.0
            } else {
                let (kt, ks) = xs[i - 1];
                ks.powf(0.6) * (-((tj - kt) as f32) * rate).exp()
            }
        };
        let mut sp = [0.0f32; crate::analysis::BANDS];
        self.song.analysis.spectrum_at(tj.max(0.0), &mut sp);
        let spectrum = sp.to_vec();
        crate::script::Info {
            t: tj,
            dt: ctx.dt,
            beat: (tj - self.entry.meta.offset) / self.beat_len,
            bpm: self.entry.meta.bpm as f32,
            kick: hit_at(&self.show.kicks, 7.0),
            snare: hit_at(&self.show.snares, 8.0),
            energy: self.song.analysis.intensity_at(tj.max(0.0)),
            spectrum,
            width: ctx.gfx.vw,
            height: ctx.gfx.vh,
            combo: self.combo,
            hit: (-((tj - self.script_hit_t).max(0.0) as f32) * 6.0).exp(),
            difficulty: self.diff.index() as i32,
            calm: self.calm,
            cam_cx: self.frame(ctx).x / 2.0,
            cam_horizon: HORIZON_Y.with(|h| h.get()),
            cam: COURT_CAM.with(|c| c.get()),
            paddle: self.paddle,
        }
    }

    fn vis_time(&self, ctx: &Ctx) -> f64 {
        self.t - self.offset_s(ctx)
    }

    fn overdrive(&self, t: f64) -> bool {
        t < self.od_until
    }

    /// Song speed: practice can run at 75 % / 50 %.
    fn rate(&self) -> f64 {
        if self.mods.practice > 0 {
            self.mods.practice as f64 / 100.0
        } else {
            1.0
        }
    }

    /// Practice: L (controller View) marks A, then B (both snapped to bars), then clears.
    /// Past B the song jumps back to one bar before A and the notes come again.
    fn practice_loop(&mut self, ctx: &mut Ctx) {
        let bar = 4.0 * 60.0 / self.entry.meta.bpm.max(30.0);
        let off = self.entry.meta.offset;
        let t = self.t;
        if is_key_pressed(KeyCode::L) {
            match (self.loop_a, self.loop_b) {
                (None, _) => {
                    self.loop_a = Some((off + ((t - off) / bar).floor() * bar).max(0.0));
                    ctx.play(Sfx::UiToggle);
                }
                (Some(a), None) => {
                    // Inside the song: a B past the last notes would clear the run, not loop.
                    let last = (self.end_time - 0.5).max(a + bar * 0.5);
                    self.loop_b = Some((off + ((t - off) / bar).ceil() * bar).max(a + bar).min(last));
                    ctx.play(Sfx::UiSelect);
                }
                _ => {
                    self.loop_a = None;
                    self.loop_b = None;
                    ctx.play(Sfx::UiBack);
                }
            }
        }
        if let (Some(a), Some(b)) = (self.loop_a, self.loop_b) {
            if self.started && t >= b && self.seek_hold <= 0.0 {
                self.seek_to(ctx, (a - bar).max(0.0), Some(a));
            }
        }
    }

    /// Jump the song to `target` (song seconds) and re-arm every note from `arm_from` on
    /// (default: from the target). Notes between the target and `arm_from` (the practice loop's
    /// lead-in bar) are skipped without being judged.
    fn seek_to(&mut self, ctx: &mut Ctx, target: f64, arm_from: Option<f64>) {
        let off = self.offset_s(ctx);
        let tj = target - off;
        let arm = arm_from.map(|a| a - off).unwrap_or(tj - 0.05);
        for (i, n) in self.notes.iter_mut().enumerate() {
            if n.n.t >= tj - 0.05 {
                if let Some(id) = n.sound.take() {
                    ctx.audio.cancel_sfx(id);
                }
                *n = self.notes_init[i].clone();
                if n.n.t < arm {
                    n.state = NState::Hit;
                }
            }
        }
        self.first = self.notes.iter().position(|n| n.n.t >= tj - 0.3).unwrap_or(self.notes.len());
        ctx.audio.seek_music(target);
        self.t = target;
        // The music clock reports the old position until the mixer has taken the seek.
        self.seek_hold = 0.25;
        ctx.play(Sfx::Glitch);
    }

    /// One smash press: how early (-) or late (+) it was, in seconds.
    fn note_smash_err(&mut self, e: f64) {
        let ms = (e * 1000.0) as f32;
        self.errors.push_back((ms, 0.0));
        while self.errors.len() > 32 {
            self.errors.pop_front();
        }
        self.smash_errs.push(ms);
    }

    /// Timing meter for smashes: early on the left, late on the right, zones in the judgement
    /// colours, recent presses as fading ticks and their average as a marker.
    fn draw_error_bar(&self, g: &crate::gfx::Gfx, cx: f32, y: f32, k: f32) {
        let half_w = 150.0;
        let win = SMASH_WIN as f32 * 1000.0;
        let x = |ms: f32| cx + (ms / win).clamp(-1.0, 1.0) * half_w;
        for (lim, j) in [(win, Judge::Good), (90.0, Judge::Great), (50.0, Judge::Perfect)] {
            draw_rectangle(x(-lim), y - 2.0, x(lim) - x(-lim), 4.0, alpha(j.color(), 0.35 * k));
        }
        draw_rectangle(cx - 1.0, y - 9.0, 2.0, 18.0, alpha(WHITE, 0.8 * k));
        for (ms, age) in &self.errors {
            let a = (1.0 - age / ERR_LIFE).clamp(0.0, 1.0) * k;
            draw_rectangle(x(*ms) - 1.5, y - 8.0, 3.0, 16.0, alpha(smash_timing(*ms as f64 / 1000.0).color(), a));
        }
        if self.errors.len() >= 3 {
            let recent: Vec<f32> = self.errors.iter().rev().take(10).map(|e| e.0).collect();
            let avg = recent.iter().sum::<f32>() / recent.len() as f32;
            let p = x(avg);
            draw::poly(&[vec2(p, y - 12.0), vec2(p - 6.0, y - 20.0), vec2(p + 6.0, y - 20.0)], alpha(WHITE, 0.9 * k));
        }
        draw::text_t(g, F::UiBold, t!("menus.game.early"), x(-win) - 10.0, y, 11.0, 0.24, alpha(TEXT_DIM, 0.8 * k), Align::Right);
        draw::text_t(g, F::UiBold, t!("menus.game.late"), x(win) + 10.0, y, 11.0, 0.24, alpha(TEXT_DIM, 0.8 * k), Align::Left);
    }

    fn eff_half(&self, t: f64) -> f32 {
        self.half_w * if self.overdrive(t) { 1.15 } else { 1.0 }
    }

    fn accent(&self, t: f64) -> Color {
        if let Some(v) = &self.viz {
            return if self.overdrive(t) { v.od_color() } else { v.accent(t) };
        }
        let c = if self.overdrive(t) && self.rainbow < 0.05 { AMBER } else { hsv(self.entry.meta.hue + self.hue_shift + self.spin, 0.72, 1.0) };
        // Eclipse: the whole level turns to cold white light.
        mix(c, ECLIPSE_WHITE, self.dark)
    }

    fn accent2(&self) -> Color {
        if let Some(v) = &self.viz {
            return v.accent2(self.t);
        }
        mix(hsv(self.entry.meta.hue + self.hue_shift + self.spin + 0.12, 0.8, 1.0), ECLIPSE_WHITE, self.dark)
    }

    /// Colour story of the level: drops cycle hues, breakdowns flip to the complement.
    fn update_colors(&mut self, ctx: &mut Ctx) {
        let tj = self.vis_time(ctx);
        let (sec, prog) = self.show.part_at(tj).map(|(p, k)| (p.section, k)).unwrap_or((Section::Intro, 0.0));
        let drops = self.show.parts.iter().filter(|p| p.section == Section::Drop && p.t <= tj).count();
        let bar = ((tj - self.entry.meta.offset) / (self.beat_len * 4.0)).floor().max(0.0) as usize;
        let target = match sec {
            Section::Intro => 0.0,
            Section::Calm => 0.03,
            Section::Build => -0.06 * prog,
            Section::Drop => [0.0f32, 0.16, -0.1, 0.3][(drops + bar / 8) % 4],
            Section::Groove => 0.08,
            Section::Break => 0.5,
            Section::Outro => 0.0,
        };
        self.hue_shift = damp(self.hue_shift, target, 2.2, ctx.dt);
        let (a, b) = (self.accent(tj), self.accent2());
        ctx.stage.set_colors(a, b);
    }

    fn note_color(&self, k: NoteKind, acc: Color) -> Color {
        match k {
            NoteKind::Prism => WHITE,
            NoteKind::Comet => self.comet[0],
            NoteKind::Eclipse => CORONA_COL,
            NoteKind::Smash => SMASH_COL,
            NoteKind::Spike => SPIKE_COL,
            NoteKind::Curve => brighten(self.accent2(), 0.25),
            NoteKind::Chain => brighten(acc, 0.5),
            _ => brighten(acc, 0.3),
        }
    }

    // -------------------------------------------------------------- ball paths

    /// Incoming ball at progress p (0 = wall, 1 = paddle line): world position.
    fn incoming(&self, n: &NoteRt, p: f32) -> Vec3 {
        let (u, h) = flight_pos(&n.n, &n.f, p);
        vec3(u, ball_r(n.n.kind) + h, (1.0 - p) * LEN)
    }

    /// Ball position at song time `t` (handles prism splits and comet streaks).
    fn pos_at(&self, n: &NoteRt, t: f64) -> Vec3 {
        let r = ball_r(n.n.kind);
        let fly = n.f.time;
        if let Some(g) = n.prism {
            let pi = std::f32::consts::PI;
            let p_s = (1.0 - (g.t_first - g.ts) / fly) as f32;
            let y_at = |p: f32| r + n.f.arc * (pi * p.clamp(0.0, 1.0)).sin();
            if t < g.ts {
                let p = (1.0 - (g.t_first - t) / fly) as f32;
                let u = lerp(g.x_far, g.xs, (p / p_s.max(0.05)).clamp(0.0, 1.0));
                return vec3(u, y_at(p), (1.0 - p) * LEN);
            }
            let q = ((t - g.ts) / (n.n.t - g.ts).max(0.05)) as f32;
            let zs = (1.0 - p_s) * LEN;
            let fan = (g.idx as f32 - (g.n as f32 - 1.0) / 2.0) * 0.12;
            let u = lerp(g.xs, n.n.x, q) + fan * (pi * q.min(1.0)).sin();
            let y = lerp(y_at(p_s), r, q.min(1.0)) + 0.16 * (pi * q.min(1.0)).sin();
            return vec3(u, y, zs * (1.0 - q));
        }
        let p = (1.0 - (n.n.t - t) / fly) as f32;
        if n.n.kind == NoteKind::Comet {
            // Hovers far beyond the horizon, then streaks in at ~12x speed.
            let rem = (1.0 - p).max(-0.5);
            let z = if rem >= 0.0 { COMET_Z * (1.0 - (1.0 - rem).powi(3)) } else { rem * LEN };
            let k = 1.0 - (z / COMET_Z).clamp(0.0, 1.0);
            return vec3(lerp(n.f.x_far, n.n.x, k), r + n.f.arc * (z / COMET_Z).max(0.0), z);
        }
        self.incoming(n, p)
    }

    /// When a ball first becomes visible.
    fn spawn_t(&self, n: &NoteRt) -> f64 {
        match n.prism {
            Some(g) if g.idx > 0 => g.ts,
            Some(g) => g.t_first - n.f.time,
            None => n.n.t - n.f.time,
        }
    }

    /// Eclipse darkness target and the light source position (world) at time t.
    fn eclipse_at(&self, t: f64) -> Option<(f32, Option<Vec3>, f32)> {
        let e = self.eclipses.iter().find(|e| t >= e.spawn && t < e.end + 0.6)?;
        let k_in = clamp01(((t - e.spawn) / 0.3) as f32);
        let k_out = clamp01(((e.end - t) / 0.12) as f32);
        let n = &self.notes[e.note];
        let light = match n.state {
            NState::Pending | NState::Caught => Some((self.pos_at(n, t), 1.0)),
            NState::Hit => Some((vec3(self.paddle, 0.12, 0.0), 1.25)),
            _ => None,
        };
        Some((k_in * k_out, light.map(|l| l.0), light.map(|l| l.1).unwrap_or(0.0)))
    }

    fn out_dur(&self, n: &NoteRt) -> f64 {
        n.f.time * if n.smashed { 0.3 } else { 0.5 }
    }

    // -------------------------------------------------------------- scoring

    fn project(&self, ctx: &Ctx, p: Vec3) -> Vec2 {
        proj2d(self.frame(ctx).x / 2.0, p).0
    }

    /// The virtual size the game draws at: the window's, or in the Studio the size of its last
    /// frame (the preview's FRAME: the Studio updates the game while its own screen has another
    /// size).
    fn frame(&self, ctx: &Ctx) -> Vec2 {
        if self.studio {
            self.drawn_size
        } else {
            vec2(ctx.gfx.vw, ctx.gfx.vh)
        }
    }

    fn mult(&self, od: bool) -> u64 {
        (1 + (self.combo / 20).min(3) as u64) * if od { 2 } else { 1 }
    }

    /// Physical hit feedback: paddle squash + recoil, camera dip.
    fn kick_hit(&mut self, strength: f32) {
        self.pad_sq.kick(10.0 * strength);
        self.pad_rec.kick(420.0 * strength);
        self.cam_kick.kick(vec2(0.0, 260.0 * strength));
        self.cam_zoom.kick(0.25 * strength);
    }

    fn apply(&mut self, ctx: &mut Ctx, ev: Ev, t: f64, at: Vec3) {
        let od = self.overdrive(t);
        let acc = self.accent(t);
        let pos = self.project(ctx, at);
        let tl = ((t - self.start_at) / (self.end_time - self.start_at).max(1.0)) as f32;
        let mut combo_up = false;
        if matches!(&ev, Ev::Catch(j, _, _) if *j != Judge::Miss) || matches!(&ev, Ev::Chain(true) | Ev::SlideEnd(true)) {
            self.script_hit_t = t;
        }
        // Perfect sections: count the PERFECTs, anything less spoils the section.
        match &ev {
            Ev::Catch(Judge::Perfect, _, _) | Ev::Chain(true) => self.psec.1 += 1,
            Ev::Catch(_, _, _) | Ev::Miss(_) | Ev::Chain(false) => self.psec.2 = false,
            _ => {}
        }
        if let Some(v) = &mut self.viz {
            let strength = match &ev {
                Ev::Catch(j, smashed, _) if *j != Judge::Miss => {
                    if *smashed {
                        1.0
                    } else if *j == Judge::Perfect {
                        0.75
                    } else {
                        0.5
                    }
                }
                Ev::Chain(true) => 0.3,
                Ev::SlideEnd(true) => 0.8,
                _ => 0.0,
            };
            if strength > 0.0 {
                v.on_hit(at.x, strength);
            }
        }
        match ev {
            Ev::Miss(kind) => {
                if let Some(v) = &mut self.viz {
                    v.on_miss();
                }
                self.combo = 0;
                self.counts[3] += 1;
                self.judged += 1;
                self.timeline.push((tl, Judge::Miss));
                if !self.tutorial {
                    self.health -= self.diff.drain() * if kind == NoteKind::Chain { 0.5 } else { 1.0 };
                }
                if od {
                    self.od_until -= self.beat_len * 2.0;
                }
                ctx.play_v(Sfx::Miss, if kind == NoteKind::Chain { 0.35 } else { 0.6 });
                if kind == NoteKind::Chain {
                    self.rumble(ctx, 0.15, 50);
                } else {
                    self.rumble(ctx, 0.3, 90);
                }
                if kind == NoteKind::Comet {
                    self.comet_impact(ctx, at, false);
                }
                ctx.fx.shards(pos, 14, Judge::Miss.color(), 520.0);
                ctx.fx.shake(0.22);
                self.cam_kick.kick(vec2(if at.x > self.paddle { 380.0 } else { -380.0 }, 0.0));
                self.flash = 0.3;
                self.flash_color = hex(0xff2050);
                self.popups.push(Popup { text: "MISS", color: Judge::Miss.color(), world: at, t: 0.0, rainbow: false, big: false, jitter: 0.0 });
            }
            Ev::Chain(ok) => {
                if !ok {
                    self.apply(ctx, Ev::Miss(NoteKind::Chain), t, at);
                    return;
                }
                self.extra.chain_hit += 1;
                self.acc_sum += 1.0;
                self.judged += 1;
                self.counts[0] += 1;
                self.score += 50 * self.mult(od);
                self.health = (self.health + 0.004).min(1.0);
                self.timeline.push((tl, Judge::Perfect));
                combo_up = true;
                ctx.fx.stars(pos, 3, brighten(acc, 0.5), 260.0);
                self.pad_flash = self.pad_flash.max(0.5);
                self.pad_sq.kick(3.0);
            }
            Ev::Spike(hit) => {
                self.extra.dodge_total += 1;
                if hit {
                    self.combo = 0;
                    self.counts[3] += 1;
                    self.judged += 1;
                    self.timeline.push((tl, Judge::Miss));
                    if !self.tutorial {
                        self.health -= self.diff.drain() * 1.2;
                    }
                    ctx.play_v(Sfx::Miss, 0.9);
                    self.rumble(ctx, 0.5, 140);
                    ctx.fx.burst(pos, 40, SPIKE_COL, 900.0, 0.6, 5.0);
                    ctx.fx.shake(0.45);
                    self.cam_kick.kick(vec2(0.0, 700.0));
                    self.cam_roll.kick(if at.x > 0.0 { 60.0 } else { -60.0 });
                    self.flash = 0.45;
                    self.flash_color = SPIKE_COL;
                    self.popups.push(Popup { text: t!("menus.game.ouch"), color: SPIKE_COL, world: at, t: 0.0, rainbow: false, big: true, jitter: 0.0 });
                } else {
                    self.extra.dodge_ok += 1;
                    ctx.play(Sfx::Dodge);
                    self.acc_sum += 1.0;
                    self.judged += 1;
                    self.counts[0] += 1;
                    self.score += 150 * self.mult(od);
                    self.timeline.push((tl, Judge::Perfect));
                    combo_up = true;
                    self.popups.push(Popup { text: t!("menus.game.dodge"), color: hex(0xb8ffef), world: at, t: 0.0, rainbow: false, big: false, jitter: 0.0 });
                }
            }
            Ev::SlideTick => {
                self.score += 30 * self.mult(od);
                ctx.fx.stars(pos, 2, brighten(self.accent2(), 0.4), 200.0);
                return;
            }
            Ev::SlideEnd(ok) => {
                self.extra.slide_total += 1;
                if !ok {
                    self.apply(ctx, Ev::Miss(NoteKind::Slide), t, at);
                    self.popups.pop();
                    self.popups.push(Popup { text: t!("menus.game.drop"), color: Judge::Miss.color(), world: at, t: 0.0, rainbow: false, big: false, jitter: 0.0 });
                    return;
                }
                self.extra.slide_ok += 1;
                self.acc_sum += 1.0;
                self.judged += 1;
                self.counts[0] += 1;
                self.score += 250 * self.mult(od);
                self.timeline.push((tl, Judge::Perfect));
                combo_up = true;
                ctx.fx.burst(pos, 26, brighten(self.accent2(), 0.4), 900.0, 0.5, 4.0);
                self.popups.push(Popup { text: t!("menus.game.release"), color: brighten(self.accent2(), 0.3), world: at, t: 0.0, rainbow: false, big: true, jitter: 0.0 });
                self.kick_hit(0.7);
            }
            Ev::Catch(judge, smashed, kind) => {
                self.counts[judge as usize] += 1;
                self.judged += 1;
                self.timeline.push((tl, judge));
                combo_up = true;
                let (base, acc_w) = match (kind, judge, smashed) {
                    (NoteKind::Smash, Judge::Perfect, true) => (500, 1.0),
                    (NoteKind::Smash, Judge::Great, true) => (350, 0.75),
                    (NoteKind::Smash, _, true) => (200, 0.45),
                    (NoteKind::Smash, _, false) => (100, 0.3),
                    (_, Judge::Perfect, _) => (300, 1.0),
                    (_, Judge::Great, _) => (200, 0.7),
                    _ => (100, 0.4),
                };
                let base = match kind {
                    NoteKind::Curve | NoteKind::Prism => base + 50,
                    NoteKind::Comet => base + 200,
                    NoteKind::Eclipse => base + 100,
                    _ => base,
                };
                self.acc_sum += acc_w;
                self.score += base * self.mult(od);
                self.health = (self.health
                    + match judge {
                        Judge::Perfect => 0.02,
                        Judge::Great => 0.012,
                        _ => 0.006,
                    })
                .min(1.0);
                if !od {
                    self.od = (self.od
                        + match (judge, smashed) {
                            (Judge::Perfect, true) => 0.07,
                            (Judge::Perfect, false) => 0.034,
                            (Judge::Great, _) => 0.018,
                            _ => 0.0,
                        })
                    .min(1.0);
                    if self.od >= 1.0 {
                        self.od = 0.0;
                        self.od_until = t + self.beat_len * 16.0;
                        ctx.play(Sfx::Charge);
                        self.rumble(ctx, 0.4, 220);
                        self.banner = Some(("OVERDRIVE".into(), 0.0, AMBER));
                        self.flash = 0.5;
                        self.flash_color = AMBER;
                        self.cam_zoom.kick(1.2);
                    }
                }
                self.pad_flash = 1.0;
                if smashed {
                    self.smashes += 1;
                    // SMASH is a hit sound too: HIT SOUNDS off silences it.
                    if ctx.settings.hit_sounds {
                        ctx.play(Sfx::Smash);
                    }
                    self.rumble(ctx, 0.65, 70);
                    ctx.fx.burst(pos, 50, brighten(SMASH_COL, 0.25), 1400.0, 0.6, 5.5);
                    ctx.fx.ring(pos, 20.0, 360.0, 0.45, SMASH_COL, 9.0);
                    ctx.fx.stars(pos, 10, WHITE, 700.0);
                    ctx.fx.shake(0.32);
                    self.kick_hit(2.6);
                    self.cam_zoom.kick(1.6);
                    self.cam_roll.kick(if at.x > 0.0 { -90.0 } else { 90.0 });
                    self.impact = 1.0;
                    self.wall_flash = 1.0;
                    self.key_flash = 1.0;
                    self.popups.push(Popup { text: "SMASH!", color: SMASH_COL, world: at, t: 0.0, rainbow: false, big: true, jitter: 0.0 });
                } else {
                    let strength = match judge {
                        Judge::Perfect => 1.0,
                        Judge::Great => 0.75,
                        _ => 0.5,
                    };
                    self.kick_hit(strength);
                    let n = if judge == Judge::Perfect { 20 } else { 10 };
                    ctx.fx.cone(pos, n, brighten(acc, 0.4), -std::f32::consts::FRAC_PI_2, 1.0, 1000.0, 0.4, 3.5);
                    if judge == Judge::Perfect {
                        ctx.fx.stars(pos, 4, WHITE, 420.0);
                    }
                    let jit = (hash01(self.judged as u64, 7) - 0.5) * 30.0;
                    match kind {
                        NoteKind::Comet => {
                            self.comet_impact(ctx, at, true);
                            self.popups.push(Popup { text: t!("menus.game.impact"), color: self.comet[0], world: at, t: 0.0, rainbow: false, big: true, jitter: 0.0 });
                        }
                        NoteKind::Eclipse => {
                            ctx.fx.ring(pos, 30.0, 420.0, 0.7, CORONA_COL, 8.0);
                            ctx.fx.stars(pos, 12, CORONA_COL, 640.0);
                            self.popups.push(Popup { text: "ECLIPSE", color: CORONA_COL, world: at, t: 0.0, rainbow: false, big: true, jitter: 0.0 });
                        }
                        _ => self.popups.push(Popup { text: judge.label(), color: judge.color(), world: at, t: 0.0, rainbow: judge == Judge::Perfect, big: false, jitter: jit }),
                    }
                }
                self.rail_pulses.push(0.0);
                // A pillar of light shooting up from the catch.
                let pc = if smashed { SMASH_COL } else if kind == NoteKind::Comet { self.comet[0] } else { brighten(acc, 0.35) };
                self.pillars.push((at.x, 0.0, pc, if smashed || kind == NoteKind::Comet { 1.7 } else { 1.0 }));
                if smashed {
                    self.ripples.push((pos, 0.0, 0.75));
                    self.zoom_k = self.zoom_k.max(0.05);
                    self.zoom_at = pos;
                }
                // A ring of light spreading across the floor from the catch.
                let ring_col = if smashed { SMASH_COL } else { brighten(acc, 0.35) };
                ctx.fx.floor_ring(pos, 12.0, if smashed { 260.0 } else { 150.0 }, if smashed { 0.5 } else { 0.38 }, ring_col, if smashed { 5.0 } else { 3.0 }, 0.26);
            }
        }
        if combo_up {
            self.combo += 1;
            self.max_combo = self.max_combo.max(self.combo);
            self.combo_bump.kick(14.0);
            if self.combo % 50 == 0 || self.combo == 25 {
                // Shown, not sounded: a chime over the music every 50 catches was too much.
                self.banner = Some((format!("{} COMBO", self.combo), 0.0, acc));
            }
        }
        while self.popups.len() > 4 {
            self.popups.remove(0);
        }
    }

    fn accuracy(&self) -> f32 {
        if self.judged == 0 {
            1.0
        } else {
            self.acc_sum / self.judged as f32
        }
    }

    /// The level-complete screen (before the results), `ct` seconds after the slam: the world
    /// dims around a seam of light that tears open into a glass band; the title slams in letter
    /// by letter with a shockwave, a sheen runs across it, the song line rises in; everything
    /// lifts away into the results (which show the numbers).
    fn draw_clear(&self, ctx: &Ctx, ct: f32) {
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let acc = self.accent(self.t);
        let acc2 = self.accent2();
        let total = self.notes.len() as u32;
        let fc = !self.tutorial && self.counts[3] == 0 && self.judged >= total;
        let ap = fc && self.counts[1] == 0 && self.counts[2] == 0;
        let title = if self.tutorial {
            t!("core.style.clear.tutorial")
        } else if ap {
            t!("core.style.clear.all_perfect")
        } else if fc {
            t!("core.style.clear.full_combo")
        } else {
            t!("core.style.clear.track")
        };
        let cx = vw / 2.0;
        let cy = vh * CLEAR_Y;
        // Leaving: everything lifts and fades in the last half second.
        let out = clamp01((ct - (CLEAR_HOLD - 0.45)) / 0.45);
        let out_e = ease_in_cubic(out);
        let fade = 1.0 - out_e;
        let lift = -60.0 * out_e;
        // ---- the world dims (from the whoosh on)
        let dim = clamp01((ct + 0.7) / 0.7) * 0.58 * (1.0 - 0.4 * out_e);
        draw_rectangle(-60.0, -60.0, vw + 120.0, vh + 120.0, alpha(BG0, dim));
        // ---- before the slam: a seam of light grows across the middle
        g.additive(true);
        if ct < 0.25 {
            let k = ease_out_cubic(clamp01((ct + 0.7) / 0.7));
            let w = vw * 0.5 * k;
            let a = if ct < 0.0 { 1.0 } else { 1.0 - ct / 0.25 };
            draw::glow_ellipse_raw(g, vec2(cx, cy), w * 1.1, 26.0 + 30.0 * k, alpha(acc, 0.45 * a));
            draw_rectangle(cx - w, cy - 1.5 - 2.0 * k, w * 2.0, 3.0 + 4.0 * k, alpha(WHITE, 0.9 * a));
        }
        g.additive(false);
        if ct < 0.0 {
            return;
        }
        // ---- the band tears open from the seam: a flat dark plate leaning on the slant, a
        // solid colour line along each edge.
        let open = ease_out_expo(clamp01(ct / 0.32));
        let bh = 250.0 * open;
        let skew = 34.0;
        let top = cy - bh * 0.5 + lift;
        let bot = cy + bh * 0.5 + lift;
        let band = [vec2(-40.0, top + skew), vec2(vw + 40.0, top - skew), vec2(vw + 40.0, bot - skew), vec2(-40.0, bot + skew)];
        draw::poly(&band.map(|p| p + vec2(0.0, 14.0)), alpha(BLACK, 0.3 * fade));
        draw::poly(&band, alpha(super::style::PLATE, 0.94 * fade));
        let line = |y0: f32, y1: f32, th: f32, col: Color| {
            draw::poly(&[vec2(-40.0, y0), vec2(vw + 40.0, y1), vec2(vw + 40.0, y1 + th), vec2(-40.0, y0 + th)], col);
        };
        line(top + skew - 6.0, top - skew - 6.0, 3.0, alpha(acc, fade * open));
        line(bot + skew + 4.0, bot - skew + 4.0, 3.0, alpha(acc2, fade * open));
        // Diamonds open out behind the title, the menus' motif.
        for (i, r0) in [(0usize, 150.0f32), (1, 260.0)] {
            let k = ease_out_cubic(clamp01((ct - 0.05 - i as f32 * 0.08) / 0.7));
            let r = r0 * (0.6 + 0.4 * k) + (ctx.time * 0.8).sin() * 4.0;
            draw::diamond_line(vec2(cx, cy + lift - 12.0), r, 1.5, alpha(if i == 0 { acc } else { acc2 }, 0.32 * k * fade));
        }
        // ---- the title, letter by letter: big and thin
        let size = if title.chars().count() > 12 { 118.0 } else { 136.0 };
        let size = size * (vw - 160.0).min(draw::measure(g, F::Light, title, size, 0.0)) / draw::measure(g, F::Light, title, size, 0.0).max(1.0);
        let chars: Vec<String> = title.chars().map(|c| c.to_string()).collect();
        let widths: Vec<f32> = chars.iter().map(|c| draw::measure(g, F::Light, c, size, 0.0) + size * 0.01).collect();
        let tw: f32 = widths.iter().sum();
        let mut x = cx - tw / 2.0;
        let ty = cy - 22.0 + lift;
        for (i, ch) in chars.iter().enumerate() {
            let lt = ct - 0.035 * i as f32;
            let k = ease_out_back(clamp01(lt / 0.3));
            let a = clamp01(lt / 0.1) * fade;
            let sc = lerp(1.7, 1.0, k);
            let cxl = x + widths[i] / 2.0;
            let dy = (1.0 - k) * -40.0;
            // ALL PERFECT: the letters glint gold one after the other.
            let col = if ap { mix(WHITE, AMBER, 0.5 + 0.5 * (ctx.time * 2.0 - i as f32 * 0.35).sin()) } else { WHITE };
            draw::text_t(g, F::Light, ch, cxl, ty + dy, size * sc, 0.0, alpha(col, a), Align::Center);
            x += widths[i];
        }
        // A sheen runs across the title.
        let sh = (ct - 0.55) / 0.7;
        if (0.0..1.0).contains(&sh) {
            g.additive(true);
            let sx = cx - tw * 0.6 + tw * 1.2 * ease_in_out_cubic(sh);
            // A soft slanted streak: bright in the middle, nothing at its edges.
            let (y0, y1) = (ty - size * 0.5, ty + size * 0.42);
            let lean = (y1 - y0) * 0.35;
            let w = 34.0;
            let peak = alpha(WHITE, 0.18 * fade * (1.0 - (2.0 * sh - 1.0).abs()));
            let z = alpha(WHITE, 0.0);
            draw::quad([vec2(sx - w, y0), vec2(sx, y0), vec2(sx - lean, y1), vec2(sx - lean - w, y1)], [z, peak, peak, z]);
            draw::quad([vec2(sx, y0), vec2(sx + w, y0), vec2(sx + w - lean, y1), vec2(sx - lean, y1)], [peak, z, z, peak]);
            g.additive(false);
        }
        // ---- the song line
        let sl = ease_out_cubic(clamp01((ct - 0.32) / 0.35));
        let line = format!("{}  ·  {}  ·  {}", crate::i18n::upper(&self.entry.meta.title), crate::i18n::upper(&self.entry.meta.artist), if self.tutorial { t!("menus.title.tutorial") } else { self.diff.name() });
        super::style::kicker_c(g, &line, cx, ty + size * 0.66 + (1.0 - sl) * 16.0, 16.0, vw - 200.0, mix(super::style::DIM, WHITE, 0.4), sl * fade);
        if fc || ap {
            let tag_a = ease_out_cubic(clamp01((ct - 0.45) / 0.3)) * fade;
            let tag = if ap { t!("menus.game.every_ball_perfect") } else { t!("menus.game.no_ball_missed") };
            super::style::kicker_c(g, tag, cx, top + skew - 30.0 + (1.0 - tag_a) * 12.0, 15.0, vw - 200.0, AMBER, tag_a);
        }
        // ---- skip hint
        if ct > 0.9 {
            let a = clamp01((ct - 0.9) / 0.3) * fade * 0.85;
            let label = t!("menus.game.continue");
            let lw = draw::measure(g, F::UiBold, label, 14.0, 0.26);
            let key = if crate::prompts::active() { "A" } else { "SPACE" };
            let kw = draw::keycap_width(g, key, 14.0);
            let x = vw - 48.0 - lw - 12.0 - kw;
            draw::keycap(g, x, vh - 44.0, key, 14.0, alpha(WHITE, a));
            draw::text_t(g, F::UiBold, label, x + kw + 12.0, vh - 44.0, 14.0, 0.26, alpha(super::style::DIM, a), Align::Left);
        }
    }

    fn grade(&self, failed: bool) -> String {
        if failed {
            return "F".into();
        }
        let a = self.accuracy();
        if a >= 0.999 && self.counts[3] == 0 {
            "SS"
        } else if a >= 0.95 {
            "S"
        } else if a >= 0.9 {
            "A"
        } else if a >= 0.8 {
            "B"
        } else if a >= 0.7 {
            "C"
        } else {
            "D"
        }
        .into()
    }

    /// Controller rumble for a real player (not AUTO / bot / recordings), if it's on.
    fn rumble(&self, ctx: &Ctx, strength: f32, ms: u32) {
        if ctx.settings.rumble && !self.mods.auto && !self.mods.bot && !ctx.recording {
            crate::input::rumble(strength, ms);
        }
    }

    /// End the run and build the results — once. Later calls (the frames until the transition
    /// swaps scenes) return None and do nothing.
    fn finish(&mut self, ctx: &mut Ctx, failed: bool) -> Option<Box<dyn Scene>> {
        if !claim_end(&mut self.finished) {
            return None;
        }
        crate::input::force_pad_prompts(false);
        if !self.loop_started {
            ctx.audio.stop_music(0.8);
        }
        ctx.audio.set_lowpass(22000.0, 0.5);
        ctx.audio.set_music_rate(1.0, 0.0);
        if let Some(back) = self.return_to.take() {
            return Some(back);
        }
        // Nothing was judged: the song never really played. No results screen, nothing saved,
        // nothing uploaded (an empty run would read as 100% / SS with 0 points).
        if self.judged == 0 {
            return Some(Box::new(super::select::Select::new(ctx)));
        }
        let total = self.notes.len() as u32;
        let full_combo = !failed && self.counts[3] == 0 && self.judged >= total && total > 0;
        let grade = self.grade(failed);
        let key = Scores::key(&self.entry.id, self.diff.index(), self.chart.fingerprint());
        let prev = ctx.scores.get(&key).cloned();
        let accuracy = self.accuracy();
        let mut new_best = false;
        if !self.mods.auto && !self.mods.bot && !ctx.recording && !self.tutorial && self.mods.practice == 0 {
            crate::scenes::offset::record_run(ctx, &self.smash_errs);
        }
        if !self.mods.auto && !ctx.recording && !self.tutorial && !failed && self.mods.practice == 0 {
            new_best = ctx.scores.submit(
                &key,
                ScoreRecord {
                    score: self.score,
                    accuracy,
                    max_combo: self.max_combo,
                    grade: grade.clone(),
                    perfect: self.counts[0],
                    great: self.counts[1],
                    good: self.counts[2],
                    miss: self.counts[3],
                    full_combo,
                    date: now_unix(),
                    plays: 0,
                },
            );
        }
        Some(Box::new(super::results::Results::new(
            ctx,
            ResultData {
                entry: self.entry.clone(),
                diff: self.diff,
                chart: self.chart.clone(),
                song: self.song.clone(),
                mods: self.mods,
                score: self.score,
                accuracy,
                counts: self.counts,
                smashes: self.smashes,
                max_combo: self.max_combo,
                failed,
                full_combo,
                timeline: std::mem::take(&mut self.timeline),
                new_best,
                prev_best: prev,
                grade,
                tutorial: self.tutorial,
                extra: self.extra,
                run_id: crate::online::scores::new_run_id(),
            },
        )))
    }

    fn restart(&mut self, ctx: &mut Ctx) -> Box<dyn Scene> {
        ctx.audio.stop_music(0.2);
        ctx.audio.set_lowpass(22000.0, 0.1);
        ctx.audio.set_music_rate(1.0, 0.0);
        let mut g = Game::new(
            ctx,
            Launch {
                entry: self.entry.clone(),
                diff: self.diff,
                chart: self.chart.clone(),
                song: self.song.clone(),
                mods: self.mods,
                start_at: self.start_at,
                return_to: self.return_to.take(),
                tutorial: self.tutorial,
            },
        );
        // Restarts skip the READY card.
        g.phase = Phase::Playing;
        g.hud_in = 1.0;
        g.cam_intro = 1.2;
        Box::new(g)
    }

    // -------------------------------------------------------------- Studio (edit mode)

    /// The Studio's live preview: the real game at the playhead (the Studio renders it
    /// offscreen). No READY card, no results, no score upload, no pause menu; the bot plays so the
    /// paddle shows where the balls land; the level document always plays (an empty one while
    /// the song has none). Starts paused at 0.
    pub fn for_studio(ctx: &mut Ctx, entry: &SongEntry, diff: Difficulty) -> Game {
        let song = ctx.cached(&entry.id).unwrap_or_else(|| {
            let buf = entry.decode_audio().map(|(b, _)| b).unwrap_or_else(|e| {
                elog!("[studio] {}: {e}", entry.id);
                crate::audio::SoundBuffer { samples: vec![0.0; 2 * 44100], rate: 44100 }
            });
            let a = crate::analysis::analyze(&buf, &|_| {});
            let s = Arc::new(LoadedSong { id: entry.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(a) });
            ctx.put_cache(s.clone());
            s
        });
        let chart = entry.load_chart(diff).unwrap_or_else(|| Chart { difficulty: diff, level: 0, auto: false, notes: Vec::new(), captions: Vec::new(), end: None, author: String::new() });
        let mods = Mods { auto: true, ..Default::default() };
        let mut g = Game::new(ctx, Launch { entry: entry.clone(), diff, chart, song, mods, start_at: 0.0, return_to: None, tutorial: false });
        g.studio = true;
        g.phase = Phase::Playing;
        g.cam_intro = 10.0;
        g.hud_in = 1.0;
        // A hand-made theme (SplitScreen, Definite, …) stays: the menu shows its world. Every
        // other song gets its level document (or an empty one) like in the Studio.
        if g.viz.as_ref().is_none_or(|v| v.is_data()) {
            g.studio_set_doc(entry.load_doc().unwrap_or_else(toki_level::doc::LevelDoc::new));
        }
        g.studio_seek(ctx, 0.0);
        g
    }

    /// The menus' backdrop: the song's level world (stage, court, lights, the level document)
    /// with no balls and no paddle, following the menu music (`menu_follow`) and drawn with
    /// `studio_render`.
    pub fn for_menu(ctx: &mut Ctx, entry: &SongEntry, song: Arc<LoadedSong>) -> Game {
        let diff = Difficulty::Hard;
        let chart = Chart { difficulty: diff, level: 0, auto: false, notes: Vec::new(), captions: Vec::new(), end: None, author: String::new() };
        let mods = Mods { auto: true, ..Default::default() };
        // Game::new forgets the menu preview (a song takes the music over). The menu's backdrop
        // must not: with no last song to fall back on (a fresh install) the menu would pick
        // another one, the world reload for it, forget it again, and so on.
        let playing = ctx.music.song_id.clone();
        let mut g = Game::new(ctx, Launch { entry: entry.clone(), diff, chart, song, mods, start_at: 0.0, return_to: None, tutorial: false });
        if ctx.music.song_id.is_none() {
            ctx.music.song_id = playing;
        }
        g.studio = true;
        g.menu_bg = true;
        g.phase = Phase::Playing;
        g.cam_intro = 10.0;
        g.hud_in = 0.0;
        // A hand-made theme (SplitScreen, Definite, …) stays: the menu shows its world. Every
        // other song gets its level document (or an empty one) like in the Studio.
        if g.viz.as_ref().is_none_or(|v| v.is_data()) {
            g.studio_set_doc(entry.load_doc().unwrap_or_else(toki_level::doc::LevelDoc::new));
        }
        g.studio_seek(ctx, 0.0);
        g
    }

    /// Follow the menu music to song time `t` (a jump, like the preview looping, re-seeks).
    pub fn menu_follow(&mut self, ctx: &mut Ctx, t: f64) {
        let t = t.clamp(0.0, (self.song.buffer.duration() - 0.05).max(0.0));
        if (t - self.t).abs() > 0.75 {
            self.studio_seek(ctx, t);
        } else {
            self.t = t;
        }
    }

    /// Jump the playhead to song time `t`: the balls stand where they are at that moment (the bot
    /// played everything before it), effects in flight are dropped, the data theme's triggers
    /// re-arm and the music follows (when playing).
    pub fn studio_seek(&mut self, ctx: &mut Ctx, t: f64) {
        let t = t.clamp(0.0, self.song.buffer.duration().max(0.0));
        let tj = t - self.offset_s(ctx);
        self.t = t;
        self.view.tj = tj;
        if self.studio_playing {
            ctx.audio.seek_music(t);
            self.seek_hold = 0.25;
        }
        self.studio_rearm(tj);
        for id in self.stale_sounds.drain(..) {
            ctx.audio.cancel_sfx(id);
        }
        ctx.fx.clear();
        self.popups.clear();
        self.ripples.clear();
        self.pillars.clear();
        self.floor_waves.clear();
        self.wall_hits.clear();
        self.rail_pulses.clear();
        self.scorches.clear();
        self.banner = None;
        (self.flash, self.impact, self.wall_flash, self.key_flash, self.pad_flash) = (0.0, 0.0, 0.0, 0.0, 0.0);
        (self.zoom_k, self.impact_t, self.rainbow, self.prism_chroma) = (0.0, 0.0, 0.0, 0.0);
        self.lens_burst.1 = 0.0;
        self.cam_kick = Spring2::default();
        for s in [&mut self.cam_zoom, &mut self.cam_roll, &mut self.pad_sq, &mut self.pad_rec, &mut self.combo_bump] {
            *s = Spring::new(0.0);
        }
        self.show_t = tj;
        self.lyric_t = tj;
        self.last_sec = self.show.part_at(tj).map(|(p, _)| p.section);
        self.last_bar = ((tj - self.entry.meta.offset) / (self.beat_len * 4.0)).floor() as i64;
        self.dark = self.eclipse_at(tj).map(|e| e.0).unwrap_or(0.0);
        self.hist.clear();
        self.trail.clear();
        // The HUD counts a fresh run from the playhead.
        (self.score, self.shown_score, self.combo, self.max_combo) = (0, 0.0, 0, 0);
        (self.counts, self.judged, self.acc_sum, self.smashes) = ([0; 4], 0, 0.0, 0);
        (self.health, self.shown_health, self.od, self.od_until) = (1.0, 1.0, 0.0, -1.0);
        self.extra = Extra { chain_total: self.extra.chain_total, ..Default::default() };
        self.timeline.clear();
        if let Some(v) = &mut self.viz {
            v.seek(tj);
        }
    }

    /// Play (true) or hold (false) from the playhead.
    pub fn studio_play(&mut self, ctx: &mut Ctx, playing: bool) {
        if playing == self.studio_playing {
            return;
        }
        self.studio_playing = playing;
        if playing {
            ctx.audio.play_music(self.song.buffer.clone(), self.t.max(0.0), MusicOpts::default());
            ctx.audio.set_lowpass(22000.0, 0.0);
            ctx.audio.set_music_gain(1.0, 0.0);
            ctx.audio.set_music_rate(self.studio_rate, 0.0);
            self.started = true;
            self.seek_hold = 0.0;
        } else {
            ctx.audio.stop_music(0.05);
            for n in self.notes.iter_mut() {
                if let Some(id) = n.sound.take() {
                    ctx.audio.cancel_sfx(id);
                }
            }
        }
    }

    /// The playhead (song seconds).
    pub fn studio_time(&self) -> f64 {
        self.t
    }

    pub fn studio_playing(&self) -> bool {
        self.studio_playing
    }

    /// Hot-reload the chart after an edit, keeping the time.
    pub fn studio_set_chart(&mut self, chart: Chart) {
        let notes = build_notes(&self.entry, self.diff, &chart, &self.mods, self.approach, 0.0);
        for n in self.notes.iter_mut() {
            if let Some(id) = n.sound.take() {
                self.stale_sounds.push(id);
            }
        }
        let last = notes.iter().map(|n| n.n.end()).fold(5.0, f64::max);
        self.end_time = chart.end.unwrap_or(last + 2.2).min(self.song.buffer.duration());
        self.chart = chart;
        self.extra.chain_total = notes.iter().filter(|n| n.n.kind == NoteKind::Chain).count() as u32;
        self.max_fly = notes.iter().map(|n| n.f.time).fold(self.approach, f64::max);
        self.notes_init = notes.clone();
        self.notes = notes;
        self.eclipses = build_eclipses(&self.notes, &self.show, self.beat_len);
        if let Some(v) = &mut self.viz {
            v.set_note_times(self.notes.iter().filter(|n| n.n.kind != NoteKind::Eclipse).map(|n| n.n.t).collect());
        }
        self.studio_rearm(self.show_t);
    }

    /// Hot-reload the level document after an edit, keeping the time.
    /// Hot-reload the lyrics (`lyrics.words.json` text) after an edit.
    pub fn studio_set_words(&mut self, json: &str) {
        if let Some(super::visualizer::Viz::Data(d)) = &mut self.viz {
            d.set_words_json(json);
        }
    }

    /// Hot-reload the tempo / first beat after an edit (push the chart again afterwards so
    /// prism groups follow the new beat).
    pub fn studio_set_timing(&mut self, bpm: f64, offset: f64) {
        self.entry.meta.bpm = bpm;
        self.entry.meta.offset = offset;
        self.beat_len = 60.0 / bpm.max(30.0);
        if let Some(super::visualizer::Viz::Data(d)) = &mut self.viz {
            d.set_timing(bpm, offset);
        }
    }

    /// Playback speed of the preview (1 = normal); takes effect now and on the next play.
    pub fn studio_set_rate(&mut self, ctx: &mut Ctx, rate: f64) {
        self.studio_rate = rate.clamp(0.1, 2.0);
        if self.studio_playing {
            ctx.audio.set_music_rate(self.studio_rate, 0.0);
        }
    }

    pub fn studio_set_doc(&mut self, doc: toki_level::doc::LevelDoc) {
        use super::visualizer::Viz;
        if let Some(Viz::Data(d)) = &mut self.viz {
            d.set_doc(doc);
            return;
        }
        let mut d = super::datalevel::DataLayer::new(&self.entry, doc);
        d.bind(&self.show, &self.song.analysis, self.diff);
        d.seek(self.show_t);
        self.viz = Some(Viz::Data(Box::new(d)));
        // The data theme dresses the level its own way: classic HUD, balls and comets.
        self.comet = CLASSIC_COMET;
        self.skin = classic_skin();
        self.lyrics.clear();
    }

    /// Hot-reload the show (sections, drum hits) after an edit, keeping the time.
    pub fn studio_set_show(&mut self, show: Show) {
        self.show = show;
        self.eclipses = build_eclipses(&self.notes, &self.show, self.beat_len);
        if let Some(super::visualizer::Viz::Data(d)) = &mut self.viz {
            d.set_show(&self.show);
        }
    }

    /// Every ball as the bot left it at `tj`: earlier ones caught (spikes dodged), a slide under
    /// way riding the paddle, later ones waiting.
    fn studio_rearm(&mut self, tj: f64) {
        let half_beat = self.beat_len / 2.0;
        for (i, n) in self.notes.iter_mut().enumerate() {
            if let Some(id) = n.sound.take() {
                self.stale_sounds.push(id);
            }
            *n = self.notes_init[i].clone();
            if n.n.kind == NoteKind::Slide && n.n.t < tj && n.n.end() > tj {
                n.state = NState::Sliding;
                n.slide_tick = n.n.t + ((tj - n.n.t) / half_beat).floor() * half_beat;
            } else if n.n.end() < tj {
                n.state = if n.n.kind == NoteKind::Spike { NState::Dodged } else { NState::Hit };
                n.judged_at = n.n.end();
                n.hit_u = n.n.slide_x(n.n.end());
                n.out_x = (n.hit_u * 0.5).clamp(-0.9, 0.9);
                n.fired = true;
            }
            if n.prism.is_some_and(|gp| gp.idx == 0 && tj >= gp.ts) {
                n.fired = true;
            }
        }
        for e in &self.eclipses {
            if tj >= e.end {
                self.notes[e.note].fired = true;
            }
        }
        self.first = self.notes.iter().position(|n| !matches!(n.state, NState::Hit | NState::Missed | NState::Dodged)).unwrap_or(self.notes.len());
    }

    /// Render the whole game frame (sky, show, world, lane, balls, paddle, post effects; the HUD
    /// only if asked with [`Game::studio_set_hud`], a data level's screen layers always) into an
    /// offscreen texture of `px` pixels and return it. Frame units are [`FRAME`] (1920 x 1080,
    /// 16:9) whatever the pixel size: letterbox the texture into a 16:9 rect and map frame units
    /// to it. Call it while drawing (the Studio: from `draw_bg`); `Gfx` is left exactly as it was
    /// (camera, target, virtual size, blending). The targets are reused while `px` stays the
    /// same. The [`BallMark`]s and projections below describe this frame.
    pub fn studio_render(&mut self, ctx: &mut Ctx, px: (u32, u32)) -> Option<Texture2D> {
        if px.0 < 2 || px.1 < 2 {
            return None;
        }
        let saved = ctx.gfx.begin_offscreen(px, FRAME);
        self.draw_bg(ctx);
        let g = &ctx.gfx;
        self.view = StudioView { shake: g.shake, zoom: g.cam_zoom, rot: g.cam_rot, flip: g.cam_flip, court: COURT_CAM.with(|c| c.get()), tj: self.vis_time(ctx) };
        ctx.gfx.end_scene();
        ctx.gfx.begin_ui();
        if self.studio_hud {
            self.draw(ctx);
        } else if let Some(v) = &self.viz {
            v.draw_overlay(&ctx.gfx);
        }
        Some(ctx.gfx.end_offscreen(saved))
    }

    /// Draw the HUD (score, streak, life) over [`Game::studio_render`]'s frame (off by default).
    pub fn studio_set_hud(&mut self, on: bool) {
        self.studio_hud = on;
    }

    /// Balls in the air in the last rendered frame, and ones landing within 0.1 s either side of
    /// it (slides riding the paddle too), in chart order.
    pub fn studio_balls(&self) -> Vec<BallMark> {
        let tj = self.view.tj;
        self.notes
            .iter()
            .filter(|n| {
                let air = matches!(n.state, NState::Pending | NState::Caught) && tj >= self.spawn_t(n) && tj <= n.n.t + 0.1;
                air || (n.n.t - tj).abs() <= 0.1 || n.state == NState::Sliding
            })
            .map(|n| self.mark(n, tj))
            .collect()
    }

    /// Any ball's path and landing by its index in the chart, in the air or not (`pos`: where it
    /// is in the last rendered frame, or its centre at landing when it isn't in the air).
    pub fn studio_ball(&self, src: usize) -> Option<BallMark> {
        let i = self.notes.binary_search_by_key(&src, |n| n.src).ok()?;
        Some(self.mark(&self.notes[i], self.view.tj))
    }

    /// A world point (x across the lane, y up, z depth: 0 the paddle line, the far wall
    /// [`Game::studio_court_len`]) in the last rendered frame: frame position and scale (frame
    /// units per world unit). None behind the camera.
    pub fn studio_project(&self, world: Vec3) -> Option<(Vec2, f32)> {
        self.frame_proj(world)
    }

    /// The lane x on the floor under a frame point at depth `z` (0 = paddle line, the court
    /// length = the far wall), for dragging handles: the inverse of `studio_project(vec3(x, 0,
    /// z))`. None if that depth is behind the camera.
    pub fn studio_lane_at(&self, frame: Vec2, z: f32) -> Option<f32> {
        let at = |x: f32| self.frame_proj(vec3(x, 0.0, z)).map(|q| q.0);
        let (a, b) = (at(-1.0)?, at(1.0)?);
        let dir = (b - a).normalize_or_zero();
        if dir == Vec2::ZERO {
            return None;
        }
        // Along the lane's line on screen, x grows monotonically (perspective): bisect.
        let want = (frame - a).dot(dir);
        let (mut lo, mut hi) = (-4.0f32, 4.0f32);
        for _ in 0..40 {
            let mid = (lo + hi) * 0.5;
            match at(mid) {
                Some(q) if (q - a).dot(dir) < want => lo = mid,
                Some(_) => hi = mid,
                None => break,
            }
        }
        Some((lo + hi) * 0.5)
    }

    /// The court length: the far wall's depth (balls launch there, z = this; land at z = 0).
    pub fn studio_court_len(&self) -> f32 {
        LEN
    }

    /// A world point through the last rendered frame's camera (frame units).
    fn frame_proj(&self, p: Vec3) -> Option<(Vec2, f32)> {
        let v = &self.view;
        let horizon = HORIZON + (FRAME.y - 1080.0).max(0.0) * 0.6;
        let (q, s, depth) = proj_cam(FRAME.x / 2.0, horizon, v.court, p);
        if depth < 0.35 {
            return None;
        }
        // The scene camera (Gfx::scene_cam): shake, zoom, roll, flip about the frame's centre.
        let c = FRAME / 2.0;
        let d = q + v.shake - c;
        let (sn, cs) = v.rot.to_radians().sin_cos();
        let flip = if v.flip.abs() < 0.02 { 0.02f32.copysign(v.flip) } else { v.flip };
        Some((c + vec2(d.x * cs - d.y * sn, (d.x * sn + d.y * cs) * flip) * v.zoom, s * v.zoom))
    }

    /// One ball's marks at visual time `tj`, as drawn in the last frame.
    fn mark(&self, n: &NoteRt, tj: f64) -> BallMark {
        let fly = n.f.time;
        let r_ = ball_r(n.n.kind);
        let proj = |p: Vec3| self.frame_proj(p);
        let start = n.prism.map(|g| g.t_first).unwrap_or(n.n.t) - fly;
        let path: Vec<Vec2> = (0..24).filter_map(|k| proj(self.pos_at(n, start + (n.n.t - start) * k as f64 / 23.0)).map(|q| q.0)).collect();
        let land = proj(vec3(n.n.x, 0.0, 0.0)).map(|q| q.0).unwrap_or_default();
        let far = proj(vec3(n.f.x_far, 0.0, LEN)).map(|q| q.0).unwrap_or_default();
        let spawn = self.spawn_t(n);
        let (world, size) = match n.state {
            NState::Pending | NState::Caught if tj >= spawn => {
                let appear = ease_out_back(clamp01(((tj - spawn) / fly) as f32 / 0.08)).max(0.01);
                let glass = if n.prism.is_some_and(|g| tj < g.ts) { 1.25 } else { 1.0 };
                (self.pos_at(n, tj.min(n.n.t + 0.08 * fly)), r_ * appear * glass)
            }
            NState::Sliding => (vec3(n.n.slide_x(tj), r_, 0.0), r_),
            _ => (vec3(n.n.x, r_, 0.0), r_),
        };
        let (pos, s) = proj(world).unwrap_or((land, 0.0));
        BallMark { src: n.src, kind: n.n.kind, pos, r: s * size, land, far, path }
    }

    // -------------------------------------------------------------- input

    fn update_paddle(&mut self, ctx: &Ctx, dt: f32) {
        let tj = self.vis_time(ctx);
        let limit = 1.0;
        let old = self.paddle;
        self.stick = false;
        if self.mods.auto || self.mods.bot {
            let bot = self.mods.bot;
            let off = |i: usize| if bot { self.bot_offset(i) } else { 0.0 };
            let sliding = self.notes.iter().skip(self.first).find(|n| n.state == NState::Sliding).map(|s| s.n.slide_x(tj));
            let target = if let Some(sx) = sliding {
                sx
            } else {
                let next = self.notes.iter().enumerate().skip(self.first).filter(|(_, n)| n.n.kind.catchable()).find(|(_, n)| n.n.t >= tj - 0.01);
                let prev = self.notes.iter().enumerate().take(self.first + 8).filter(|(_, n)| n.n.kind.catchable()).filter(|(_, n)| n.n.t < tj - 0.01).last();
                match (prev, next) {
                    (Some((ia, a)), Some((ib, b))) => {
                        let ax = a.n.slide_x(a.n.end()) + off(ia);
                        let k = clamp01(((tj - a.n.end()) / (b.n.t - a.n.end()).max(0.01)) as f32);
                        lerp(ax, b.n.x + off(ib), ease_in_out_cubic((k * 1.3).min(1.0)))
                    }
                    (None, Some((ib, b))) => (b.n.x + off(ib)) * clamp01((1.0 - (b.n.t - tj) / 1.5) as f32),
                    (Some((ia, a)), None) => a.n.x + off(ia),
                    _ => 0.0,
                }
            };
            // The bot has a little inertia, like a hand on a mouse.
            self.paddle = if bot { damp(self.paddle, target, 26.0, dt) } else { target };
        } else {
            let m = ctx.ui.mouse;
            if (m - self.last_mouse).length() > 0.5 {
                self.using_mouse = true;
                crate::input::stick_released();
            }
            self.last_mouse = m;
            let left = crate::keybinds::down(&ctx.settings, Action::Left);
            let right = crate::keybinds::down(&ctx.settings, Action::Right);
            if left || right {
                self.using_mouse = false;
                crate::input::stick_released();
            }
            if let Some(x) = crate::input::paddle_axis() {
                // Controller: the left stick *is* the paddle position (fully right = rightmost).
                self.using_mouse = false;
                self.stick = true;
                self.paddle = (x * limit).clamp(-limit, limit);
                self.paddle_v = 0.0;
            } else if crate::mobile::active() {
                // Phone: the slider is the paddle position, like a stick; finger off, it stays.
                if let Some(x) = self.touch.paddle {
                    self.paddle = (x * limit).clamp(-limit, limit);
                }
                self.stick = true;
            } else if self.using_mouse {
                // Map mouse x onto the paddle line through the camera.
                let near_l = ctx.gfx.world_to_ui(self.project(ctx, vec3(-1.0, 0.0, 0.0)));
                let near_r = ctx.gfx.world_to_ui(self.project(ctx, vec3(1.0, 0.0, 0.0)));
                let span = (near_r.x - near_l.x).max(1.0);
                let target = ((m.x - (near_l.x + near_r.x) / 2.0) / (span / 2.0)) * ctx.settings.mouse_sensitivity;
                self.paddle = target.clamp(-limit, limit);
            } else {
                let dash = crate::keybinds::down(&ctx.settings, Action::Dash);
                let max = if dash { DASH_SPEED } else { PADDLE_SPEED };
                let dir = (right as i32 - left as i32) as f32;
                let accel = if dir == 0.0 { 16.0 } else { 10.0 };
                self.paddle_v = damp(self.paddle_v, dir * max, accel, dt);
                self.paddle = (self.paddle + self.paddle_v * dt).clamp(-limit, limit);
                if self.paddle.abs() >= limit {
                    self.paddle_v = 0.0;
                }
            }
        }
        if self.mods.auto || self.mods.bot || self.using_mouse || self.stick {
            self.paddle_v = (self.paddle - old) / dt.max(0.001);
        }
        self.hist.push_back((tj, self.paddle));
        while self.hist.len() > 40 {
            self.hist.pop_front();
        }
        self.trail.push_front((self.paddle, self.paddle_v.abs()));
        while self.trail.len() > 7 {
            self.trail.pop_back();
        }
    }

    /// Phones: score in the middle, combo on the right, the pause button on the left (drawn
    /// by the touch controls), slim LIFE and DRIVE bars under the score. Big, clean, nothing at
    /// the bottom (the slider and BOUNCE live there).
    fn draw_phone_hud(&self, ctx: &Ctx, tj: f64, acc: Color, hk: f32) {
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let port = vh > vw;
        let k = hk;
        if k <= 0.01 {
            return;
        }
        let drop = (1.0 - k) * -160.0;
        let y0 = 34.0 + drop;
        // Score + accuracy.
        let score = crate::online::types::thousands(self.shown_score as u64);
        let ss = if port { 84.0 } else { 70.0 };
        let bump = 1.0 + self.combo_bump.x * 0.006;
        draw::text_stroke(g, F::HeroB, &score, vw / 2.0, y0 + 46.0, ss * bump, 0.02, alpha(WHITE, k), alpha(BG0, 0.6 * k), 3.0, Align::Center);
        draw::text_t(g, F::UiBold, &format!("{:.2}%", self.accuracy() * 100.0), vw / 2.0, y0 + 46.0 + ss * 0.62, 26.0, 0.12, alpha(TEXT, 0.85 * k), Align::Center);
        // Combo (right).
        let cx = vw - 44.0;
        let cs = if port { 76.0 } else { 66.0 };
        draw::text_stroke(g, F::HeroB, &self.combo.to_string(), cx, y0 + 40.0, cs * (1.0 + self.combo_bump.x * 0.01), 0.0, alpha(if self.combo >= 50 { acc } else { WHITE }, k), alpha(BG0, 0.6 * k), 3.0, Align::Right);
        draw::text_t(g, F::UiBold, t!("menus.game.combo"), cx, y0 + 40.0 + cs * 0.6, 20.0, 0.3, alpha(TEXT_DIM, k), Align::Right);
        // LIFE and DRIVE, slim, under the score.
        let bw = (vw - 2.0 * 220.0).min(600.0);
        let by = y0 + 46.0 + ss * 0.62 + 34.0;
        let segs = 24;
        let low = self.shown_health < 0.3;
        for i in 0..segs {
            let x = vw / 2.0 - bw / 2.0 + i as f32 * bw / segs as f32;
            let filled = (i as f32 + 0.5) / segs as f32 <= self.shown_health;
            let col = if low { mix(CORAL, WHITE, 0.3 * (ctx.time * 10.0).sin().max(0.0)) } else { brighten(acc, 0.2) };
            draw_rectangle(x + 2.0, by, bw / segs as f32 - 4.0, 12.0, if filled { alpha(col, k) } else { alpha(WHITE, 0.1 * k) });
        }
        let od = tj < self.od_until;
        let ofill = if od { ((self.od_until - tj) / (self.beat_len * 16.0)).clamp(0.0, 1.0) as f32 } else { self.od };
        draw_rectangle(vw / 2.0 - bw / 2.0, by + 20.0, bw, 5.0, alpha(WHITE, 0.08 * k));
        draw_rectangle(vw / 2.0 - bw / 2.0, by + 20.0, bw * ofill, 5.0, alpha(if od { AMBER } else { mix(AMBER, BG0, 0.3) }, k));
        if od {
            draw::text_t(g, F::UiBold, "DRIVE", vw / 2.0, by + 46.0, 18.0, 0.3, alpha(AMBER, k), Align::Center);
        }
    }

    /// Into the pause menu (music held, muffled).
    fn pause(&mut self, ctx: &mut Ctx) {
        self.phase = Phase::Paused;
        self.pause_sel = 0;
        self.pause_t = 0.0;
        self.pause_ticks = Default::default();
        if self.started {
            ctx.audio.pause_music(true);
        }
        ctx.audio.set_lowpass(500.0, 0.2);
    }

    /// The pause menu on the desktop (0.4.1): the paused level behind a veil, the song and
    /// where you are in it, PAUSED big and thin, then RESUME / RESTART / SETTINGS / QUIT as
    /// slanted plates, each snapping in after the one before. `out` (0..1) flies them out
    /// again (the countdown after RESUME). Returns the plate clicked.
    fn draw_pause(&mut self, ctx: &mut Ctx, out: f32) -> Option<usize> {
        use super::style::{self, Btn};
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = self.entry.accent();
        let t = self.pause_t;
        // Element i: in one after the other, out one after the other (top first).
        let k = |i: usize| -> f32 {
            let o = clamp01(out * 1.6 - i as f32 * 0.08);
            style::enter(t, i).min(1.0 - ease_in_cubic(o))
        };
        let veil = clamp01(t / 0.25) * (1.0 - ease_in_cubic(out));
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.45 * veil));
        {
            // The menus' veil: dark where the menu sits, the level showing on the right.
            let stops = [(0.0f32, 0.9f32), (0.34, 0.78), (0.62, 0.3), (0.9, 0.0)];
            for w in stops.windows(2) {
                let ((x0, a0), (x1, a1)) = (w[0], w[1]);
                draw::quad([vec2(vw * x0, 0.0), vec2(vw * x1, 0.0), vec2(vw * x1, vh), vec2(vw * x0, vh)], [alpha(BG0, a0 * veil), alpha(BG0, a1 * veil), alpha(BG0, a1 * veil), alpha(BG0, a0 * veil)]);
            }
        }
        let g = &ctx.gfx;
        let o = vec2(150.0, vh / 2.0 - 330.0);
        // ◆ SONG · DIFFICULTY, then PAUSED.
        let k0 = k(0);
        if k0 > 0.0 {
            let label = format!("{}  ·  {}", crate::i18n::upper(&self.entry.meta.title), if self.tutorial { t!("menus.title.tutorial") } else { self.diff.name() });
            style::kicker(g, &label, o.x + style::slide(k0, 60.0), o.y, 15.0, 760.0, acc, clamp01(k0 * 2.0));
        }
        let k1 = k(1);
        if k1 > 0.0 {
            style::title(g, t!("core.style.pause.title"), o.x - 6.0 + style::slide(k1, 80.0), o.y + 78.0, 112.0, 900.0, alpha(WHITE, clamp01(k1 * 2.0)), Align::Left);
        }
        // Where the song is: a hairline, the time.
        let k2 = k(2);
        if k2 > 0.0 {
            let a = clamp01(k2 * 2.0);
            let x = o.x + 4.0 + style::slide(k2, 60.0);
            let end = self.end_time.max(1.0);
            let p = clamp01((self.t / end) as f32);
            style::bar(x, o.y + 158.0, 520.0, p, acc, a);
            draw::diamond(vec2(x + 520.0 * p, o.y + 159.5), 5.0, alpha(WHITE, a));
            let time = format!("{}  /  {}", fmt_time(self.t.clamp(0.0, end)), fmt_time(end));
            draw::text_t(g, F::UiBold, &time, x + 540.0, o.y + 159.0, 13.0, 0.2, alpha(style::DIM, a), Align::Left);
        }
        let builder = self.return_to.is_some();
        let items: [(&str, &str, Color, f32, f32, f32); PAUSE_ITEMS] = [
            (t!("core.style.pause.resume"), t!("core.style.pause.resume_sub"), acc, 40.0, 620.0, 68.0),
            (t!("core.style.pause.restart"), t!("core.style.pause.restart_sub"), style::ORANGE, 0.0, 580.0, 52.0),
            (t!("ui.home.settings"), t!("core.style.pause.settings_sub"), style::SLATE, 20.0, 580.0, 52.0),
            (
                if builder { t!("core.style.pause.builder") } else { t!("ui.home.quit") },
                if builder { t!("core.style.pause.builder_sub") } else { t!("core.style.pause.quit_sub") },
                CORAL,
                0.0,
                580.0,
                52.0,
            ),
        ];
        let mut y = o.y + 216.0;
        let mut clicked = None;
        let live = out <= 0.0 && t > 0.3;
        for (i, (label, sub, edge, dx, w, size)) in items.iter().enumerate() {
            let h = if i == 0 { 124.0 } else { 104.0 };
            let r = Rect::new(o.x + dx, y, *w, h);
            y += h + 26.0;
            let ki = k(3 + i);
            let over = live && r.contains(ctx.ui.mouse);
            if over && ctx.ui.mouse_moved && self.pause_sel != i {
                self.pause_sel = i;
                ctx.hover_sfx(i);
            }
            if over && ctx.ui.pressed {
                clicked = Some(i);
            }
            let sel = self.pause_sel == i;
            let hk = ctx.ui.anim(crate::ui::id(&format!("pause_plate{i}")), sel && out <= 0.0, 16.0);
            let b = Btn::big(label, *edge, *size).sub(sub).k(ki);
            style::draw_button(&ctx.gfx, r, &b, hk, hk);
        }
        clicked
    }

    /// Where the bot aims relative to a note: mostly dead centre, sometimes a little off.
    /// With a bot style (`bot_mix`): the judgement ball `i` gets, drawn from the shares.
    fn bot_judge(&self, i: usize) -> Option<Judge> {
        let mix = self.mods.bot_mix.filter(|_| self.mods.bot)?;
        let h = hash01(i as u64, 77) * mix.iter().sum::<f32>().max(1e-6);
        let mut acc = 0.0;
        for (k, j) in [Judge::Perfect, Judge::Great, Judge::Good, Judge::Miss].into_iter().enumerate() {
            acc += mix[k];
            if h < acc && mix[k] > 0.0 {
                return Some(j);
            }
        }
        // Rounding at the very top: the last share that isn't empty.
        [Judge::Miss, Judge::Good, Judge::Great, Judge::Perfect].into_iter().zip(mix.iter().rev()).find(|(_, m)| **m > 0.0).map(|(j, _)| j)
    }

    /// Where a bot style puts the paddle under ball `i`, as a share of the paddle's half width
    /// (signed): inside the band of its judgement (PERFECT ≤ 0.38, GREAT ≤ 0.75, GOOD up to
    /// the edge), past the edge for a MISS.
    fn bot_frac(&self, i: usize, j: Judge) -> f32 {
        let side = if hash01(i as u64, 78) < 0.5 { -1.0 } else { 1.0 };
        let u = hash01(i as u64, 79);
        match j {
            Judge::Perfect => (u - 0.5) * 0.5,
            Judge::Great => side * (0.46 + 0.22 * u),
            Judge::Good => side * (0.8 + 0.14 * u),
            Judge::Miss => side * (1.0 + 0.6 + 0.3 * u),
        }
    }

    /// The smash press of a bot style, seconds off the beat: inside the judgement's timing
    /// window (PERFECT ≤ 50 ms, GREAT ≤ 90 ms, GOOD under the 130 ms limit).
    fn bot_smash(&self, i: usize, j: Judge) -> f64 {
        let side = if hash01(i as u64, 92) < 0.5 { -1.0 } else { 1.0 };
        let u = hash01(i as u64, 91) as f64;
        match j {
            Judge::Perfect => (u - 0.5) * 0.06,
            Judge::Great => side * (0.058 + 0.025 * u),
            _ => side * (0.097 + 0.025 * u),
        }
    }

    fn bot_offset(&self, i: usize) -> f32 {
        if let Some(j) = self.bot_judge(i) {
            return self.bot_frac(i, j) * self.half_w;
        }
        let h = hash01(i as u64, 77);
        let side = if hash01(i as u64, 78) < 0.5 { -1.0 } else { 1.0 };
        let half = self.half_w;
        if h < 0.92 {
            (hash01(i as u64, 79) - 0.5) * 0.5 * half
        } else if h < 0.985 {
            side * (0.45 + 0.25 * hash01(i as u64, 80)) * half
        } else if h < 0.995 {
            side * (0.8 + 0.12 * hash01(i as u64, 81)) * half
        } else {
            side * (half + 0.22)
        }
    }

    fn paddle_dist(&self, t: f64, x: f32) -> f32 {
        let mut best = f32::MAX;
        let mut prev: Option<(f64, f32)> = None;
        for &(ht, hx) in &self.hist {
            if (ht - t).abs() <= 0.035 {
                best = best.min((hx - x).abs());
            }
            if let Some((pt, px)) = prev {
                if pt <= t && ht >= t && ht > pt {
                    let k = ((t - pt) / (ht - pt)) as f32;
                    best = best.min((lerp(px, hx, k) - x).abs());
                }
            }
            prev = Some((ht, hx));
        }
        if best == f32::MAX {
            (self.paddle - x).abs()
        } else {
            best
        }
    }

    /// Schedule sample-accurate hit sounds for balls about to be caught.
    fn schedule_sounds(&mut self, ctx: &mut Ctx) {
        if !ctx.settings.hit_sounds || !self.started {
            return;
        }
        let tj = self.vis_time(ctx);
        let off = self.offset_s(ctx);
        let half = self.eff_half(tj);
        for i in self.first..self.notes.len() {
            let (t, x, kind, state, has) = {
                let n = &self.notes[i];
                (n.n.t, n.n.x, n.n.kind, n.state, n.sound.is_some())
            };
            if t > tj + 0.06 {
                break;
            }
            if has || state != NState::Pending || t < tj || !kind.catchable() {
                continue;
            }
            let pred = self.paddle + self.paddle_v * (t - tj) as f32 * 0.5;
            if self.mods.auto || (pred - x).abs() <= half + ball_r(kind) {
                let (s, v) = match kind {
                    NoteKind::Chain => (Sfx::HitSoft, 0.55),
                    _ => (Sfx::Hit, 1.0),
                };
                self.notes[i].sound = ctx.sfx.play_at(&mut ctx.audio, s, v, t + off);
            }
        }
    }

    fn judge_notes(&mut self, ctx: &mut Ctx) {
        let tj = self.vis_time(ctx);
        // Bot: press SPACE on smash balls with a few milliseconds of human jitter.
        if self.mods.bot {
            for i in self.first..self.notes.len() {
                let n = &self.notes[i];
                if n.n.t > tj + 0.2 {
                    break;
                }
                if n.n.kind == NoteKind::Smash && n.press.is_none() && matches!(n.state, NState::Pending | NState::Caught) {
                    // A bot style presses exactly where its judgement says (not on the frame).
                    let styled = self.bot_judge(i).map(|j| self.bot_smash(i, j));
                    let jitter = styled.unwrap_or_else(|| (hash01(i as u64, 91) as f64 - 0.5) * 0.05);
                    if tj >= n.n.t + jitter {
                        self.notes[i].press = Some(if styled.is_some() { n.n.t + jitter } else { tj });
                    }
                }
            }
        }
        // Phones: a tap above the slider (the finger on the slider never smashes).
        let click = if crate::mobile::active() { self.touch.smash } else { is_mouse_button_pressed(MouseButton::Left) };
        let pressed = !self.studio && (crate::keybinds::pressed(&ctx.settings, Action::Smash) || (click && !self.mods.auto));
        if pressed && !self.mods.auto {
            let mut best: Option<(usize, f64)> = None;
            for (i, n) in self.notes.iter().enumerate().skip(self.first) {
                if n.n.t > tj + SMASH_WIN {
                    break;
                }
                if n.n.kind != NoteKind::Smash || n.press.is_some() || !matches!(n.state, NState::Pending | NState::Caught) {
                    continue;
                }
                let d = (n.n.t - tj).abs();
                if d <= SMASH_WIN && best.map(|b| d < b.1).unwrap_or(true) {
                    best = Some((i, d));
                }
            }
            if let Some((i, _)) = best {
                self.notes[i].press = Some(tj);
            } else {
                // Whiff: a little paddle twitch.
                self.pad_sq.kick(-4.0);
            }
        }
        let half = self.eff_half(tj);
        let mut i = self.first;
        while i < self.notes.len() {
            let (state, nt, nx, kind, npress, sound) = {
                let n = &self.notes[i];
                (n.state, n.n.t, n.n.x, n.n.kind, n.press, n.sound)
            };
            if nt > tj + 0.2 {
                break;
            }
            let r = ball_r(kind);
            let at = vec3(nx, r, 0.0);
            match state {
                NState::Pending if tj >= nt + CATCH_DELAY => {
                    let styled = self.bot_judge(i);
                    let dist = if self.mods.auto {
                        if kind == NoteKind::Spike {
                            9.0
                        } else {
                            0.0
                        }
                    } else if let Some(j) = styled {
                        // Bot style: the drawn judgement, whatever the paddle's inertia did.
                        match (kind, j) {
                            (NoteKind::Spike, Judge::Miss) => 0.0,
                            (NoteKind::Spike, _) => 9.0,
                            (_, Judge::Miss) => half + r + 0.3,
                            _ => self.bot_frac(i, j).abs() * half,
                        }
                    } else {
                        self.paddle_dist(nt, nx)
                    };
                    let under = dist <= half + r;
                    match kind {
                        NoteKind::Spike => {
                            self.notes[i].state = if under { NState::Missed } else { NState::Dodged };
                            self.notes[i].judged_at = nt;
                            self.apply(ctx, Ev::Spike(under), nt, at);
                        }
                        NoteKind::Chain => {
                            self.notes[i].judged_at = nt;
                            self.notes[i].state = if under { NState::Hit } else { NState::Missed };
                            if !under {
                                if let Some(id) = sound {
                                    ctx.audio.cancel_sfx(id);
                                }
                            }
                            self.apply(ctx, Ev::Chain(under), nt, at);
                        }
                        _ => {
                            if !under {
                                if let Some(id) = sound {
                                    ctx.audio.cancel_sfx(id);
                                }
                                self.notes[i].state = NState::Missed;
                                self.notes[i].judged_at = nt;
                                self.apply(ctx, Ev::Miss(kind), nt, at);
                            } else {
                                let pos_judge = if dist <= half * 0.38 {
                                    Judge::Perfect
                                } else if dist <= half * 0.75 {
                                    Judge::Great
                                } else {
                                    Judge::Good
                                };
                                match kind {
                                    NoteKind::Smash => {
                                        let press = if self.mods.auto { Some(nt) } else { npress };
                                        if let Some(p) = press {
                                            if !self.mods.auto {
                                                self.note_smash_err(p - nt);
                                            }
                                            self.catch(ctx, i, smash_timing(p - nt), true, nt);
                                        } else {
                                            self.notes[i].state = NState::Caught;
                                        }
                                    }
                                    NoteKind::Slide => {
                                        self.notes[i].state = NState::Sliding;
                                        self.notes[i].slide_tick = nt;
                                        self.apply(ctx, Ev::Catch(pos_judge, false, kind), nt, at);
                                    }
                                    _ => self.catch(ctx, i, pos_judge, false, nt),
                                }
                            }
                        }
                    }
                }
                NState::Caught => {
                    if let Some(p) = npress {
                        self.note_smash_err(p - nt);
                        self.catch(ctx, i, smash_timing(p - nt), true, nt);
                    } else if tj >= nt + SMASH_WIN {
                        self.catch(ctx, i, Judge::Good, false, nt);
                    }
                }
                NState::Sliding => {
                    let n = self.notes[i].n;
                    let sx = n.slide_x(tj);
                    let ok = self.mods.auto || self.bot_judge(i).is_some() || (self.paddle - sx).abs() <= half + r;
                    if ok {
                        self.notes[i].slide_lost = 0.0;
                    } else {
                        self.notes[i].slide_lost += ctx.dt;
                    }
                    let here = vec3(sx, r, 0.0);
                    if self.notes[i].slide_lost > 0.16 {
                        self.notes[i].state = NState::Missed;
                        self.notes[i].judged_at = tj;
                        self.apply(ctx, Ev::SlideEnd(false), tj, here);
                    } else if tj >= n.end() {
                        self.notes[i].state = NState::Hit;
                        self.notes[i].judged_at = n.end();
                        self.notes[i].hit_u = n.slide_x(n.end());
                        self.notes[i].out_x = (self.notes[i].hit_u * 0.5).clamp(-0.9, 0.9);
                        self.apply(ctx, Ev::SlideEnd(true), n.end(), here);
                    } else if tj - self.notes[i].slide_tick >= self.beat_len / 2.0 {
                        self.notes[i].slide_tick += self.beat_len / 2.0;
                        if ok {
                            self.apply(ctx, Ev::SlideTick, tj, here);
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        while self.first < self.notes.len() && matches!(self.notes[self.first].state, NState::Hit | NState::Missed | NState::Dodged) {
            self.first += 1;
        }
    }

    fn catch(&mut self, ctx: &mut Ctx, i: usize, judge: Judge, smashed: bool, t: f64) {
        let paddle = self.paddle;
        let (at, kind) = {
            let n = &mut self.notes[i];
            n.state = NState::Hit;
            n.judged_at = t;
            n.smashed = smashed;
            n.hit_u = n.n.x;
            let mut rng = Rng::new(i as u64 * 7919 + 3);
            n.out_x = (n.n.x + (n.n.x - paddle) * 2.2 + rng.range(-0.35, 0.35)).clamp(-0.95, 0.95);
            (vec3(n.n.x, ball_r(n.n.kind), 0.0), n.n.kind)
        };
        self.apply(ctx, Ev::Catch(judge, smashed, kind), t, at);
        // Prism: every shard caught -> spectral burst + bonus.
        if let Some(gp) = self.notes[i].prism {
            let pos = self.project(ctx, at);
            ctx.fx.stars(pos, 5, prism_col(gp.idx, gp.n), 520.0);
            let first = i - gp.idx as usize;
            if gp.idx + 1 == gp.n && (first..=i).all(|k| self.notes[k].state == NState::Hit) {
                let od = self.overdrive(t);
                self.score += 200 * gp.n as u64 * self.mult(od);
                ctx.fx.glass(pos, 16, 700.0);
                ctx.fx.ring(pos, 20.0, 300.0, 0.5, WHITE, 6.0);
                self.popups.push(Popup { text: t!("menus.game.shattered"), color: Color::new(0.8, 0.94, 1.0, 1.0), world: at, t: 0.0, rainbow: false, big: true, jitter: 0.0 });
                self.floor_waves.push((0.0, Color::new(0.8, 0.94, 1.0, 1.0), false));
                self.ripples.push((pos, 0.0, 0.6));
            }
        }
    }

    /// A comet hits the paddle line: shockwave, scorch, heavy shake (caught or not).
    fn comet_impact(&mut self, ctx: &mut Ctx, at: Vec3, caught: bool) {
        let pos = self.project(ctx, at);
        let vw = self.frame(ctx).x;
        ctx.fx.ring(pos, 30.0, vw * 0.55, 0.75, self.comet[0], 16.0);
        ctx.fx.ring(pos, 20.0, vw * 0.3, 0.5, WHITE, 6.0);
        ctx.fx.burst(pos, 70, self.comet[0], 1500.0, 0.8, 6.0);
        ctx.fx.cone(pos, 40, hex(0xffe2a8), -std::f32::consts::FRAC_PI_2, 0.9, 1700.0, 0.6, 4.5);
        ctx.fx.shake(if caught { 0.7 } else { 0.5 });
        self.kick_hit(if caught { 3.0 } else { 1.5 });
        self.cam_zoom.kick(2.6);
        self.cam_roll.kick(if at.x > 0.0 { -70.0 } else { 70.0 });
        self.impact = 1.0;
        self.flash = 0.6;
        self.flash_color = self.comet[0];
        self.wall_flash = 1.0;
        self.scorches.push((at.x, 0.0));
        for k in 0..5 {
            self.rail_pulses.push(-(k as f32) * 0.05);
        }
        self.impact_t = 0.075;
        self.ripples.push((pos, 0.0, 1.4));
        self.zoom_k = self.zoom_k.max(0.11);
        self.zoom_at = pos;
    }

    /// Prism splits, comet embers, eclipse darkness.
    fn update_moments(&mut self, ctx: &mut Ctx, dt: f32) {
        let tj = self.vis_time(ctx);
        let fxq = ctx.settings.effects;
        let mut splits = Vec::new();
        let mut embers = Vec::new();
        for i in self.first.saturating_sub(4)..self.notes.len() {
            let n = &self.notes[i];
            if n.n.t - self.max_fly > tj {
                break;
            }
            if let Some(gp) = n.prism {
                if gp.idx == 0 && !n.fired && tj >= gp.ts {
                    splits.push((i, gp));
                }
            }
            if n.n.kind == NoteKind::Comet && n.state == NState::Pending && tj >= n.n.t - n.f.time {
                embers.push(self.project(ctx, self.pos_at(n, tj)));
            }
        }
        for (i, gp) in splits {
            self.notes[i].fired = true;
            let pos = self.project(ctx, self.pos_at(&self.notes[i], gp.ts));
            self.flash = self.flash.max(0.35);
            self.flash_color = WHITE;
            self.impact = self.impact.max(0.55);
            self.cam_zoom.kick(0.7);
            ctx.fx.ring(pos, 8.0, 200.0, 0.3, WHITE, 4.0);
            ctx.fx.glass(pos, 34, 820.0);
            ctx.fx.burst(pos, 18, WHITE, 600.0, 0.3, 2.5);
            self.ripples.push((pos, 0.0, 0.8));
            self.lens_burst = (pos, 1.0);
            self.impact_t = self.impact_t.max(0.035);
        }
        if fxq > 0 {
            for p in embers {
                ctx.fx.motes(p, if fxq > 1 { 3 } else { 1 }, self.comet[0], 14.0, 0.5);
            }
        }
        // Eclipse darkness: snaps in at spawn, light floods back at the end with a flash.
        let target = self.eclipse_at(tj).map(|e| e.0).unwrap_or(0.0);
        let rate = if target > self.dark { 9.0 } else { 6.0 };
        self.dark = damp(self.dark, target, rate, dt);
        let mut ended = false;
        for e in self.eclipses.iter() {
            let n = &self.notes[e.note];
            if !n.fired && tj >= e.end {
                ended = true;
            }
        }
        if ended {
            for e in self.eclipses.clone() {
                if tj >= e.end && !self.notes[e.note].fired {
                    self.notes[e.note].fired = true;
                }
            }
            self.flash = 0.75;
            self.flash_color = brighten(self.accent(tj), 0.6);
            self.wall_flash = 1.0;
            self.cam_zoom.kick(1.8);
            ctx.fx.shake(0.3);
            let vw = self.frame(ctx).x;
            let c = self.project(ctx, vec3(0.0, 0.2, LEN));
            ctx.fx.ring(c, 40.0, vw * 0.8, 0.9, WHITE, 12.0);
        }
        for s in self.scorches.iter_mut() {
            s.1 += dt;
        }
        self.scorches.retain(|s| s.1 < 2.5);

        // Visualizer songs: every sung word nudges the camera; the hook slams it.
        let hits = self.viz.as_ref().map(|v| v.word_hits(self.lyric_t, tj)).unwrap_or_default();
        let hit_col = self.viz.as_ref().map(|v| v.flash_color()).unwrap_or(WHITE);
        self.lyric_t = tj;
        for (hook, last) in hits {
            if hook {
                let c = self.project(ctx, vec3(0.0, 1.9, 3.0));
                self.cam_zoom.kick(if last { 2.6 } else { 1.3 });
                ctx.fx.shake(if last { 0.5 } else { 0.22 });
                self.flash = self.flash.max(if last { 0.6 } else { 0.25 });
                self.flash_color = hit_col;
                self.ripples.push((c, 0.0, if last { 1.3 } else { 0.55 }));
                if last {
                    self.impact_t = 0.07;
                    self.zoom_k = self.zoom_k.max(0.09);
                    self.zoom_at = c;
                }
            } else {
                self.cam_zoom.kick(0.3);
            }
        }
        // Screen juice decays.
        for r in self.ripples.iter_mut() {
            r.1 += dt;
        }
        self.ripples.retain(|r| r.1 < 0.9);
        self.zoom_k = damp(self.zoom_k, 0.0, 7.0, dt);
        self.impact_t = (self.impact_t - dt).max(0.0);
        self.prism_chroma = damp(self.prism_chroma, 0.0, 6.0, dt);
        self.lens_burst.1 = (self.lens_burst.1 - dt / 0.28).max(0.0);
        self.rainbow = (self.rainbow - dt / 2.2).max(0.0);
        if self.rainbow > 0.0 {
            self.spin += dt * 1.4 * self.rainbow;
        } else {
            self.spin = damp(self.spin, self.spin.round(), 3.0, dt);
        }
        for p in self.pillars.iter_mut() {
            p.1 += dt;
        }
        self.pillars.retain(|p| p.1 < 0.35);
        for w in self.floor_waves.iter_mut() {
            w.0 += dt;
        }
        self.floor_waves.retain(|w| w.0 < 0.6);

        // Drops: a zoom-blur rush + shockwave on the first beat, a floor wave on every downbeat.
        let sec = self.show.part_at(tj).map(|(p, _)| p.section);
        if sec == Some(Section::Drop) && self.last_sec != Some(Section::Drop) && self.last_sec.is_some() {
            let hz = self.project(ctx, vec3(0.0, 0.0, LEN));
            self.zoom_k = self.zoom_k.max(0.1);
            self.zoom_at = hz;
            self.ripples.push((hz, 0.0, 1.0));
        }
        self.last_sec = sec;
        let bar = ((tj - self.entry.meta.offset) / (self.beat_len * 4.0)).floor() as i64;
        if bar != self.last_bar {
            if self.last_bar != i64::MIN && matches!(sec, Some(Section::Drop)) && self.viz.is_none() {
                self.floor_waves.push((0.0, brighten(self.accent(tj), 0.4), false));
            }
            self.last_bar = bar;
        }
    }

    /// The sky above the court: horizon line + section-driven light show + cues.
    #[allow(clippy::too_many_arguments)]
    fn draw_sky(&self, g: &Gfx, cx: f32, acc: Color, acc2: Color, tj: f64, pulse: f32, beat_pos: f64, sec: Section, prog: f32) {
        let t = tj as f32;
        let hy = proj2d(cx, vec3(0.0, 0.0, LEN)).0.y;
        let drop = if sec == Section::Drop { 1.0 } else { 0.0 };
        let sky_col = if sec == Section::Break { acc2 } else { acc };
        g.additive(true);
        // Horizon glow + line.
        draw::glow_ellipse_raw(g, vec2(cx, hy), 1000.0, 150.0, alpha(sky_col, 0.22 + 0.25 * pulse + 0.2 * drop + self.wall_flash * 0.4));
        let lw = 980.0;
        draw::grad_h(Rect::new(cx - lw, hy - 1.5, lw, 3.0), alpha(sky_col, 0.0), alpha(brighten(sky_col, 0.5), 0.9));
        draw::grad_h(Rect::new(cx, hy - 1.5, lw, 3.0), alpha(brighten(sky_col, 0.5), 0.9), alpha(sky_col, 0.0));
        draw::glow_ellipse_raw(g, vec2(cx, hy), 160.0 + 60.0 * pulse, 18.0, alpha(WHITE, 0.5 + 0.4 * pulse));
        // Corner posts at the far end of the court.
        for side in [-1.0f32, 1.0] {
            let (p, s) = proj2d(cx, vec3(side * 1.08, 0.0, LEN));
            let h = s * 0.42;
            draw::grad_v(Rect::new(p.x - 2.0, p.y - h, 4.0, h), alpha(WHITE, 0.0), alpha(brighten(sky_col, 0.4), 0.9));
            draw::glow_raw(g, p, 40.0 + 20.0 * pulse, alpha(sky_col, 0.5));
        }
        if sec == Section::Drop && self.viz.is_none() {
            // A slowly turning fan of light rays behind the horizon.
            let base = t * 0.08;
            for i in 0..14 {
                let a0 = base + i as f32 * std::f32::consts::TAU / 14.0;
                let w = 0.045 + 0.02 * ((i * 7 % 5) as f32 / 5.0);
                let len = 1500.0;
                let o = vec2(cx, hy - 10.0);
                let p1 = o + vec2(a0.cos(), a0.sin()) * len;
                let p2 = o + vec2((a0 + w).cos(), (a0 + w).sin()) * len;
                if p1.y > hy && p2.y > hy {
                    continue; // only above the horizon
                }
                let c0 = alpha(brighten(acc, 0.3), 0.05 + 0.06 * pulse);
                draw::quad([o, o, p2, p1], [c0, c0, alpha(acc, 0.0), alpha(acc, 0.0)]);
            }
            // Warp streaks bursting out of the horizon on the drop's first beats.
            if let Some((part, _)) = self.show.part_at(tj) {
                let since = (tj - part.t) as f32;
                let dur = (self.beat_len * 2.0) as f32;
                if since < dur {
                    let k = since / dur;
                    let o = vec2(cx, hy - 20.0);
                    for i in 0..48u64 {
                        let ang = hash01(i, 11) * std::f32::consts::TAU;
                        let sp = 0.6 + 0.8 * hash01(i, 12);
                        let r0 = (k * sp * 2.2 + hash01(i, 13) * 0.3) * 1300.0;
                        let r1 = r0 + 120.0 + 260.0 * k * sp;
                        let d = vec2(ang.cos(), ang.sin() * 0.7);
                        let col = if i % 3 == 0 { WHITE } else { brighten(acc, 0.5) };
                        draw_line(o.x + d.x * r0, o.y + d.y * r0, o.x + d.x * r1, o.y + d.y * r1, 2.0 + 2.0 * hash01(i, 14), alpha(col, 0.6 * (1.0 - k)));
                    }
                }
            }
        }
        match if self.viz.is_some() { Section::Intro } else { sec } {
            Section::Build => {
                // Risers climbing from the horizon, accelerating into the drop.
                for i in 0..9 {
                    let k = (prog * (2.0 + prog * 7.0) + i as f32 / 9.0) % 1.0;
                    let y = hy - k * hy * 0.85;
                    let w = 300.0 + 700.0 * k;
                    let a = (0.15 + 0.5 * prog) * (1.0 - k);
                    draw::grad_h(Rect::new(cx - w, y, w, 2.0 + 3.0 * prog), alpha(acc, 0.0), alpha(brighten(acc, 0.4), a));
                    draw::grad_h(Rect::new(cx, y, w, 2.0 + 3.0 * prog), alpha(brighten(acc, 0.4), a), alpha(acc, 0.0));
                }
            }
            Section::Drop => {
                // Diamond shockwaves from the horizon on every beat.
                let ph = beat_pos.rem_euclid(1.0) as f32;
                for k in 0..3 {
                    let r = (ph + k as f32) / 3.0;
                    draw::diamond_line(vec2(cx, hy), 60.0 + r * 900.0, 5.0 * (1.0 - r) + 1.0, alpha(brighten(acc, 0.4), 0.55 * (1.0 - r)));
                }
            }
            Section::Groove => {
                let x = cx - 900.0 + ((t * 0.25) % 1.0) * 1800.0;
                draw::glow_ellipse_raw(g, vec2(x, hy - 120.0), 260.0, 120.0, alpha(acc, 0.12));
            }
            Section::Break => {
                for i in 0..22 {
                    let fx = hash01(i, 1);
                    let fy = ((hash01(i, 2) + t * 0.03 * (0.5 + hash01(i, 3))) % 1.0) as f32;
                    let p = vec2(cx + (fx - 0.5) * 1700.0, hy - fy * hy * 0.9);
                    draw::sparkle(p, 6.0 + 10.0 * hash01(i, 4), t, alpha(WHITE, 0.55 * (1.0 - fy)));
                }
            }
            _ => {}
        }
        // Laser fans from the horizon ends during drops.
        let cues = self.cues_at(tj);
        if let Some(k) = cues.iter().filter(|(fx, _)| *fx == Fx::Lasers && self.light_show()).map(|(_, k)| *k).next() {
            let env = (k / 0.08).min(1.0) * ((1.0 - k) / 0.15).min(1.0);
            for side in [-1.0f32, 1.0] {
                let origin = vec2(cx + side * 560.0, hy);
                for li in 0..6 {
                    let sweep = ((beat_pos as f32) * std::f32::consts::FRAC_PI_2 + li as f32 * 0.5).sin() * 0.3;
                    let ang = -std::f32::consts::FRAC_PI_2 + side * (0.15 + li as f32 * 0.17 + sweep);
                    let d = vec2(ang.cos(), ang.sin());
                    let end = origin + d * 1400.0;
                    let col = match li % 3 {
                        0 => brighten(acc, 0.5),
                        1 => brighten(acc2, 0.4),
                        _ => WHITE,
                    };
                    draw_line(origin.x, origin.y, end.x, end.y, 9.0, alpha(col, 0.07 * env));
                    draw_line(origin.x, origin.y, end.x, end.y, 2.0, alpha(col, 0.5 * env));
                }
                draw::glow_raw(g, origin, 80.0, alpha(WHITE, 0.45 * env));
            }
        }
        g.additive(false);
        // Cues.
        for &(fx, k) in &cues {
            match fx {
                Fx::Title => {
                    let a = (k / 0.12).min(1.0) * ((1.0 - k) / 0.2).min(1.0);
                    let rise = (1.0 - ease_out_expo((k / 0.3).min(1.0))) * 40.0;
                    let title = draw::fit(g, F::Hero, &self.entry.meta.title.to_uppercase(), 110.0, 0.0, 1500.0);
                    draw::text_stroke(g, F::Hero, &title, cx, 220.0 + rise, 110.0, 0.0, alpha(WHITE, a * 0.92), alpha(scale_rgb(acc, 0.3), a), 3.0, Align::Center);
                    draw::text_t(g, F::UiBold, &self.entry.meta.artist.to_uppercase(), cx, 296.0 + rise, 22.0, 0.42, alpha(brighten(acc, 0.5), a), Align::Center);
                }
                Fx::Strobe => {
                    if !self.calm && ((k * 16.0) as i32) % 2 == 0 {
                        draw_rectangle(0.0, 0.0, g.vw, g.vh, alpha(WHITE, 0.14 * k));
                    }
                }
                Fx::Blackout => {
                    draw_rectangle(0.0, 0.0, g.vw, hy + 4.0, alpha(BLACK, (1.0 - k) * 0.75));
                }
                _ => {}
            }
        }
        // Synced lyrics (from a user-supplied .lrc) floating above the horizon.
        if let Some(i) = self.lyrics.iter().rposition(|(lt, _)| *lt <= tj) {
            let (lt, text) = &self.lyrics[i];
            let next = self.lyrics.get(i + 1).map(|l| l.0).unwrap_or(lt + 4.0);
            if !text.is_empty() && tj < next + 0.2 {
                let k = clamp01(((tj - lt) / (next - lt).max(0.1)) as f32);
                let a = clamp01(((tj - lt) / 0.15) as f32).min(clamp01(((next - tj) / 0.2) as f32));
                let y = hy - 60.0;
                let line = draw::fit(g, F::HeroB, &text.to_uppercase(), 34.0, 0.02, 1300.0);
                let w = draw::measure(g, F::HeroB, &line, 34.0, 0.02);
                draw::skew(Rect::new(cx - w / 2.0 - 30.0, y - 26.0, w + 60.0, 52.0), 12.0, alpha(BG0, 0.5 * a));
                draw::text_t(g, F::HeroB, &line, cx, y, 34.0, 0.02, alpha(WHITE, a), Align::Center);
                draw_rectangle(cx - w / 2.0, y + 22.0, w * k, 3.0, alpha(brighten(acc, 0.4), a));
            }
        }
    }

    /// One-shot show cues (flash, shockwave, confetti) as the song passes them.
    fn fire_cues(&mut self, ctx: &mut Ctx) {
        let tj = self.vis_time(ctx);
        // A data level's triggers replace the show's cues (sections and drum hits still come
        // from the show).
        let fired: Vec<Fx> = match self.viz.as_mut().and_then(|v| v.step(tj)) {
            Some(f) => f,
            None => self.show.fired(self.show_t, tj).map(|c| c.fx).collect(),
        };
        self.show_t = tj;
        let acc = self.accent(tj);
        let vw = self.frame(ctx).x;
        for fx in fired {
            match fx {
                Fx::Flash => {
                    self.flash = 0.8;
                    self.flash_color = brighten(acc, 0.6);
                    self.wall_flash = 1.0;
                }
                Fx::Shockwave if self.light_show() => {
                    let c = self.project(ctx, vec3(0.0, 0.2, LEN));
                    ctx.fx.ring(c, 40.0, vw * 0.7, 0.9, brighten(acc, 0.4), 14.0);
                    ctx.fx.ring(c, 20.0, vw * 0.45, 0.7, WHITE, 6.0);
                    ctx.fx.shake(0.45);
                    self.cam_zoom.kick(2.2);
                    for k in 0..4 {
                        self.rail_pulses.push(-(k as f32) * 0.06);
                    }
                }
                Fx::Confetti if self.light_show() => {
                    let cols = [acc, self.accent2(), WHITE, AMBER, FUCHSIA];
                    ctx.fx.confetti(0.0, vw, -40.0, 140, &cols);
                }
                _ => {}
            }
        }
    }

    /// The classic light-show effects (shockwave rings, confetti, laser fans) play: songs without
    /// a theme, and data levels (their triggers ask for them).
    fn light_show(&self) -> bool {
        self.viz.as_ref().is_none_or(|v| v.is_data())
    }

    /// The show cues running at `tj` with their progress: the show's, or a data level's own.
    fn cues_at(&self, tj: f64) -> Vec<(Fx, f32)> {
        match self.viz.as_ref().and_then(|v| v.active_fx(tj)) {
            Some(a) => a,
            None => self.show.active(tj).map(|(c, k)| (c.fx, k)).collect(),
        }
    }

    fn caption(&self, tj: f64) -> Option<(f32, &str, &str)> {
        for c in &self.chart.captions {
            if tj >= c.t && tj < c.t + c.d {
                let k = ((tj - c.t) / c.d) as f32;
                let a = (k / 0.06).min(1.0).min((1.0 - k) / 0.08);
                return Some((a.clamp(0.0, 1.0), c.title.as_str(), c.sub.as_str()));
            }
        }
        None
    }

    /// The tutorial spotlight: (focus, seconds since the caption appeared) for the first few seconds.
    fn spotlight(&self, tj: f64) -> Option<(&str, f32)> {
        self.chart.captions.iter().find(|c| tj >= c.t && tj < c.t + c.d.min(3.6) && !c.focus.is_empty()).map(|c| (c.focus.as_str(), (tj - c.t) as f32))
    }

}

fn smash_timing(off: f64) -> Judge {
    let a = off.abs();
    if a <= 0.05 {
        Judge::Perfect
    } else if a <= 0.09 {
        Judge::Great
    } else {
        Judge::Good
    }
}

// ====================================================================== scene

impl Scene for Game {
    fn name(&self) -> &'static str {
        "game"
    }
    fn presence(&self, ctx: &Ctx) -> Option<crate::presence::State> {
        use crate::presence::State;
        if self.studio {
            return State::for_scene("studio");
        }
        if self.tutorial {
            return Some(State::Tutorial);
        }
        let song = crate::presence::song(ctx, &self.entry);
        if let Phase::Failed(_) = self.phase {
            return Some(State::Failed { song });
        }
        // While the song runs: start and end from the song clock. Paused (or counting back in):
        // the start stays, the end goes.
        let now = crate::presence::now_ms();
        let rate = self.rate().max(0.01);
        let (start, end) = if self.phase == Phase::Playing {
            // The raw clock (negative in the lead-in) keeps the start steady from the first frame.
            let start = now - (self.t / rate * 1000.0) as i64;
            self.presence_start.set(Some(start));
            (start, Some(now + ((self.end_time - self.t).max(0.0) / rate * 1000.0) as i64))
        } else {
            // Before the first beat (READY) the start is pinned too, so it doesn't drift.
            let start = self.presence_start.get().unwrap_or(now);
            self.presence_start.set(Some(start));
            (start, None)
        };
        Some(State::Playing { song, diff: self.diff, auto: self.mods.auto || self.mods.bot, practice: self.mods.practice > 0, start, end })
    }
    fn app_resumed(&mut self, ctx: &mut Ctx) {
        if self.phase == Phase::Playing {
            self.pause(ctx);
        }
    }
    fn focus_lost(&mut self, ctx: &mut Ctx) {
        // Not in the Studio's preview (it has its own transport) or a recording.
        if self.phase == Phase::Playing && !self.studio && !ctx.recording {
            self.pause(ctx);
        }
    }
    fn mobile_ui(&self) -> bool {
        // Phones: Settings from the pause menu uses its touch layout.
        self.phase == Phase::Paused && self.settings.is_some()
    }

    fn song_time(&self) -> Option<f64> {
        Some(self.t)
    }

    fn show_cursor(&self) -> bool {
        matches!(self.phase, Phase::Paused | Phase::Ready(_))
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        set_horizon(self.frame(ctx).y);
        let dt = ctx.dt;
        // Controller: A smashes and the stick is the paddle only while the song runs.
        crate::input::set_song_running(matches!(self.phase, Phase::Playing | Phase::Countdown(_)) && !self.studio);
        self.calm = ctx.settings.reduce_flashing;
        if let Some(v) = self.viz.as_mut() {
            v.set_calm(self.calm);
        }
        // Once the run is over, nothing may start another way out.
        if let Some(e) = self.want_exit.take().filter(|_| !self.finished) {
            return match e {
                Exit::Restart => Some(self.restart(ctx)),
                Exit::Quit => {
                    self.finished = true;
                    crate::input::force_pad_prompts(false);
                    ctx.audio.stop_music(0.3);
                    ctx.audio.set_lowpass(22000.0, 0.3);
                    ctx.audio.set_music_rate(1.0, 0.0);
                    Some(if let Some(b) = self.return_to.take() { b } else { Box::new(super::select::Select::new(ctx)) })
                }
            };
        }

        // Springs (always, so motion settles even while paused).
        self.cam_kick.update(Vec2::ZERO, 520.0, 24.0, dt);
        self.cam_zoom.update(0.0, 260.0, 16.0, dt);
        self.cam_roll.update(0.0, 300.0, 18.0, dt);
        self.pad_sq.update(0.0, 620.0, 14.0, dt);
        self.pad_rec.update(0.0, 700.0, 22.0, dt);
        self.combo_bump.update(0.0, 500.0, 16.0, dt);
        for s in self.digit_bump.iter_mut() {
            s.update(0.0, 600.0, 18.0, dt);
        }

        match self.phase {
            Phase::Ready(rt) => {
                self.phase = Phase::Ready(rt + dt);
                // HIDE UI: the button (or H) toggles it, and the choice is remembered.
                let on_btn = hide_ui_btn(ctx.gfx.vw, ctx.gfx.vh).contains(ctx.gfx.mouse()) && !crate::prompts::active();
                if is_key_pressed(KeyCode::H) || (on_btn && is_mouse_button_pressed(MouseButton::Left)) {
                    self.hud_hidden = !self.hud_hidden;
                    self.hud_in = if self.hud_hidden { 0.0 } else { 1.0 };
                    ctx.settings.hide_hud = self.hud_hidden;
                    ctx.settings.save();
                    ctx.play(Sfx::UiToggle);
                }
                let click = is_mouse_button_pressed(MouseButton::Left) && !on_btn;
                // Recording from the menu: the start screen shows for a moment, then the song goes.
                let go = rt > 0.35 && (is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Enter) || crate::keybinds::pressed(&ctx.settings, Action::Smash) || click || (ctx.recording && rt > 2.6));
                if go {
                    self.phase = Phase::Playing;
                    // The loading loop sinks under a low-pass as it fades.
                    ctx.audio.set_lowpass(380.0, 0.25);
                    ctx.audio.stop_music(0.5);
                    ctx.play(Sfx::Start);
                    ctx.fx.ring(vec2(ctx.gfx.vw / 2.0, ctx.gfx.vh / 2.0), 40.0, 900.0, 0.6, self.entry.accent(), 10.0);
                }
                if is_key_pressed(KeyCode::Escape) {
                    ctx.play(Sfx::UiBack);
                    ctx.audio.set_lowpass(22000.0, 0.3);
                    ctx.audio.set_music_gain(1.0, 0.3);
                    self.want_exit = Some(Exit::Quit);
                }
                return None;
            }
            Phase::Paused => {
                // SETTINGS has the keys while it's open (dropped the frame after it closes).
                if let Some(st) = &mut self.settings {
                    if st.closed {
                        self.settings = None;
                        ctx.apply_settings();
                        // Back from SETTINGS: the menu snaps in again.
                        self.pause_t = 0.0;
                        self.pause_ticks = Default::default();
                    } else if let Some(next) = st.update(ctx) {
                        return Some(next);
                    }
                    return None;
                }
                self.pause_t += dt;
                if !crate::mobile::active() {
                    let mut ticks = self.pause_ticks;
                    ticks.run(ctx, self.pause_t, 3 + PAUSE_ITEMS);
                    self.pause_ticks = ticks;
                }
                let n = PAUSE_ITEMS;
                if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S) {
                    self.pause_sel = (self.pause_sel + 1) % n;
                    ctx.hover_sfx(self.pause_sel);
                }
                if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W) {
                    self.pause_sel = (self.pause_sel + n - 1) % n;
                    ctx.hover_sfx(self.pause_sel);
                }
                let confirm = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space);
                // R: straight back to the start (the song is loaded: no card, no wait).
                if is_key_pressed(KeyCode::R) && !self.tutorial {
                    ctx.play(Sfx::UiSelect);
                    return Some(self.restart(ctx));
                }
                if is_key_pressed(KeyCode::Escape) || (confirm && self.pause_sel == 0) {
                    self.phase = Phase::Countdown(1.2);
                    ctx.play(Sfx::UiSelect);
                } else if confirm && self.pause_sel == 1 {
                    ctx.play(Sfx::UiSelect);
                    return Some(self.restart(ctx));
                } else if confirm && self.pause_sel == 2 {
                    ctx.play(Sfx::UiSelect);
                    self.settings = Some(Box::new(super::settings::SettingsScene::overlay(ctx)));
                } else if confirm && self.pause_sel == 3 {
                    ctx.play(Sfx::UiBack);
                    self.want_exit = Some(Exit::Quit);
                }
                return None;
            }
            Phase::Countdown(left) => {
                let l = left - dt;
                if l <= 0.0 {
                    self.phase = Phase::Playing;
                    if self.started {
                        ctx.audio.pause_music(false);
                    }
                    ctx.audio.set_lowpass(22000.0, 0.25);
                    // The pause filter replaced whatever the song had (low life, eclipse,
                    // tutorial duck): send it again.
                    self.last_lp = -1.0;
                } else {
                    if (l / 0.4).ceil() != (left / 0.4).ceil() {
                        ctx.play_v(Sfx::Count, 0.6);
                    }
                    self.phase = Phase::Countdown(l);
                }
                return None;
            }
            Phase::Failed(ft) => {
                let ft = ft + dt;
                self.phase = Phase::Failed(ft);
                // R: try again right away instead of waiting for the results.
                if ft > 0.3 && is_key_pressed(KeyCode::R) && !self.tutorial && !self.studio {
                    ctx.play(Sfx::UiSelect);
                    return Some(self.restart(ctx));
                }
                self.t += dt as f64 * (1.0 - ft as f64 / 1.6).max(0.0);
                if ft > 2.6 {
                    return self.finish(ctx, true);
                }
                return None;
            }
            Phase::Cleared(ct) => {
                let ct2 = ct + dt;
                self.phase = Phase::Cleared(ct2);
                self.t += dt as f64;
                let slam = self.clear_at + 0.18;
                if ct < slam && ct2 >= slam {
                    self.cam_zoom.kick(1.4);
                    self.cam_kick.kick(vec2(0.0, 300.0));
                    ctx.fx.shake(0.25);
                    self.flash = 0.5;
                    let acc = self.accent(self.t);
                    self.flash_color = brighten(acc, 0.5);
                    let c = vec2(ctx.gfx.vw / 2.0, ctx.gfx.vh * CLEAR_Y);
                    ctx.fx.burst(c, 80, brighten(acc, 0.45), 1700.0, 0.9, 5.0);
                    ctx.fx.ring(c, 40.0, 1100.0, 0.75, brighten(acc, 0.55), 9.0);
                    let total = self.notes.len() as u32;
                    if !self.tutorial && self.counts[3] == 0 && self.judged >= total {
                        ctx.fx.confetti(0.0, ctx.gfx.vw, -30.0, 140, &[acc, self.accent2(), WHITE, AMBER]);
                    }
                    // The song's prepared loop takes the music from here into the results.
                    if !self.tutorial && self.entry.has_loop() {
                        ctx.music.song_id = None;
                        ctx.preview(&self.entry);
                        self.loop_started = true;
                    }
                }
                let ct = ct2 - self.clear_at;
                self.hud_in = (1.0 - (ct - 1.4) / 0.6).clamp(0.0, 1.0);
                let skip = ct > 0.9
                    && (is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Enter) || is_mouse_button_pressed(MouseButton::Left) || crate::keybinds::pressed(&ctx.settings, Action::Smash));
                if ct > CLEAR_HOLD || skip {
                    return self.finish(ctx, false);
                }
                return None;
            }
            Phase::Playing => {}
        }

        self.cam_intro += dt;
        // H shows / hides the HUD (the Studio has its own keys).
        if is_key_pressed(KeyCode::H) && !self.studio {
            self.hud_hidden = !self.hud_hidden;
        }
        self.hud_in = if self.hud_hidden { (self.hud_in - dt * 3.0).max(0.0) } else { (self.hud_in + dt * 2.2).min(1.0) };

        if crate::mobile::active() {
            self.touch.update(&ctx.gfx, dt, ctx.settings.slider_right);
        }
        // Esc always pauses, whatever the bindings say (phones: back, or the pause button).
        if !self.studio && (is_key_pressed(KeyCode::Escape) || crate::keybinds::pressed(&ctx.settings, Action::Pause) || self.touch.pause) {
            self.pause(ctx);
            ctx.play(Sfx::UiBack);
            return None;
        }

        // ---- clock (practice can run slower: music and judging follow the same clock)
        let rate = self.rate();
        for id in self.stale_sounds.drain(..) {
            ctx.audio.cancel_sfx(id);
        }
        // The Studio holds the playhead while it isn't playing: the frame stays on its moment.
        let hold = self.studio && !self.studio_playing;
        if self.studio && self.studio_playing && self.t >= self.song.buffer.duration() {
            self.studio_play(ctx, false);
        }
        if hold {
        } else if !self.started {
            self.t += dt as f64 * rate;
            if self.t >= self.start_at {
                ctx.audio.play_music(self.song.buffer.clone(), self.t.max(0.0), MusicOpts::default());
                if let Some(off) = &ctx.audio.offline {
                    println!("[rec] song starts at {:.4} s (song position {:.4})", off.now, self.t.max(0.0));
                }
                ctx.audio.set_lowpass(22000.0, 0.0);
                ctx.audio.set_music_gain(1.0, 0.0);
                ctx.audio.set_music_rate(rate, 0.0);
                self.started = true;
            }
        } else {
            self.t += dt as f64 * rate;
            self.seek_hold = (self.seek_hold - dt).max(0.0);
            if let Some(mt) = ctx.audio.music_time().filter(|_| self.seek_hold <= 0.0) {
                let err = mt - self.t;
                if err.abs() > 0.06 {
                    self.t = mt;
                } else {
                    self.t += err * 0.2;
                }
            }
        }

        if self.mods.practice > 0 {
            self.practice_loop(ctx);
        }
        for e in self.errors.iter_mut() {
            e.1 += dt;
        }
        while self.errors.front().map(|e| e.1 > ERR_LIFE).unwrap_or(false) {
            self.errors.pop_front();
        }
        self.update_paddle(ctx, dt);
        // Catch sounds, scheduled sample-accurately just ahead of each landing (Settings →
        // HIT SOUNDS / HIT SOUND PACK).
        if !hold {
            self.schedule_sounds(ctx);
        }
        self.judge_notes(ctx);
        self.fire_cues(ctx);
        self.update_moments(ctx, dt);
        self.update_colors(ctx);

        // Music-reactive data (fast attack, slower release).
        let mut sp = [0.0f32; BANDS];
        self.song.analysis.spectrum_at(self.t.max(0.0), &mut sp);
        for (o, v) in self.spectrum.iter_mut().zip(sp.iter()) {
            *o = if *v > *o { damp(*o, *v, 40.0, dt) } else { damp(*o, *v, 9.0, dt) };
        }
        for (i, p) in self.peaks.iter_mut().enumerate() {
            let b = (i * (BANDS - 2) / 40) + 1;
            let v = self.spectrum[b];
            *p = if v > *p { v } else { (*p - dt * 0.5).max(v) };
        }

        // Out-going balls hitting the wall.
        let tj = self.vis_time(ctx);
        let mut arrivals: Vec<(f32, bool)> = Vec::new();
        for i in self.first.saturating_sub(40)..self.notes.len() {
            let n = &self.notes[i];
            if n.state != NState::Hit || n.n.kind == NoteKind::Chain || hold {
                continue;
            }
            let arrive = n.judged_at + self.out_dur(n);
            if arrive <= tj && arrive > tj - dt as f64 {
                arrivals.push((n.out_x, n.smashed));
            }
        }
        for (u, smashed) in arrivals {
            self.wall_hits.push((u, 0.0));
            let p = self.project(ctx, vec3(u, 0.4, WALL_Z));
            ctx.fx.burst(p, if smashed { 30 } else { 8 }, brighten(self.entry.accent(), 0.4), 420.0, 0.4, 2.5);
            if smashed {
                self.wall_flash = 1.0;
            }
        }
        for w in self.wall_hits.iter_mut() {
            w.1 += dt;
        }
        self.wall_hits.retain(|w| w.1 < 0.7);
        for r in self.rail_pulses.iter_mut() {
            *r += dt;
        }
        self.rail_pulses.retain(|r| *r < 0.45);

        // Health / fail.
        self.shown_health = damp(self.shown_health, self.health, 10.0, dt);
        if self.health <= 0.0 && !self.mods.no_fail && !self.tutorial && !self.mods.auto {
            self.health = 0.0;
            self.phase = Phase::Failed(0.0);
            ctx.audio.set_music_rate(0.0, 1.6);
            ctx.audio.set_lowpass(250.0, 1.4);
            ctx.play(Sfx::WhooshFail);
            self.rumble(ctx, 0.9, 450);
            ctx.fx.shake(0.7);
            self.cam_zoom.kick(-2.0);
            return None;
        }
        let danger = self.health < 0.3 && !self.mods.no_fail && !self.tutorial;
        // Music filter: duck under tutorial explanations, darken when life is low.
        let explaining = self.tutorial && self.spotlight(tj).is_some();
        let lp = if explaining {
            900.0
        } else if self.dark > 0.5 {
            3800.0
        } else if danger {
            2400.0
        } else {
            22000.0
        };
        if (lp - self.last_lp).abs() > 1.0 {
            ctx.audio.set_lowpass(lp, if explaining { 0.35 } else { 0.6 });
            ctx.audio.set_music_gain(if explaining { 0.75 } else { 1.0 }, 0.4);
            self.last_lp = lp;
        }

        // Clear.
        let all_done = self.first >= self.notes.len();
        // `music_finished` is about the last track played: before this run started its own
        // music that is still the previous one (a song that just ended, a menu preview), which
        // would "clear" an empty run during the lead-in (klokwark/toki#1).
        if !self.studio && song_over(all_done && tj > self.end_time - 0.2, self.started, ctx.audio.music_finished(), self.chart.end.is_some() && tj > self.end_time) {
            self.phase = Phase::Cleared(0.0);
            if self.tutorial {
                ctx.audio.stop_music(2.0);
            }
            // A recorded whoosh builds; the CLEAR band slams in on its peak.
            ctx.play(Sfx::WhooshClear);
            self.clear_at = (ctx.sfx.peak(Sfx::WhooshClear) - 0.18).clamp(0.0, 1.0);
        }

        // HUD numbers.
        self.shown_score = damp(self.shown_score as f32, self.score as f32, 14.0, dt) as f64;
        if (self.shown_score - self.score as f64).abs() < 1.0 {
            self.shown_score = self.score as f64;
        }
        let digits: Vec<u8> = format!("{:07}", self.shown_score as u64).bytes().map(|b| b - b'0').collect();
        for i in 0..digits.len().min(SCORE_DIGITS_MAX) {
            if digits[i] != self.last_digits[i] {
                self.digit_bump[i].kick(9.0);
                self.last_digits[i] = digits[i];
            }
        }
        self.pad_flash = (self.pad_flash - dt * 4.0).max(0.0);
        self.flash = (self.flash - dt * 3.0).max(0.0);
        self.impact = (self.impact - dt * 14.0).max(0.0);
        self.wall_flash = (self.wall_flash - dt * 3.0).max(0.0);
        if ctx.settings.reduce_flashing {
            // Photosensitivity: no white impact frames; flashes and wall glows stay faint.
            self.flash = self.flash.min(0.25);
            self.wall_flash = self.wall_flash.min(0.3);
            self.impact = 0.0;
        }
        self.key_flash = (self.key_flash - dt * 4.0).max(0.0);
        if let Some(b) = &mut self.banner {
            b.1 += dt;
            if b.1 > 1.8 {
                self.banner = None;
            }
        }
        for p in self.popups.iter_mut() {
            p.t += dt;
        }
        self.popups.retain(|p| p.t < 0.62);
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        set_horizon(ctx.gfx.vh);
        self.drawn_size = vec2(ctx.gfx.vw, ctx.gfx.vh);
        let tj = self.vis_time(ctx);
        let acc = self.accent(tj);
        let acc2 = self.accent2();
        let beat_pos = (tj - self.entry.meta.offset) / self.beat_len;
        let pulse = (-(beat_pos.rem_euclid(1.0) as f32) * 6.0).exp();
        let energy = self.song.analysis.intensity_at(tj.max(0.0));
        let slow = 1.0 - 0.8 * self.perfect_moment(tj);
        if let Some(v) = &mut self.viz {
            v.set_dark(self.dark, tj);
            if !v.is_data() {
                ctx.sfx.muted = true; // the visualizer plays the song alone
            }
            // A PERFECT SECTION moment slows the world (not the song).
            v.update(ctx.dt * slow, tj, &self.song, &self.show, self.beat_len, self.entry.meta.offset);
            v.warm_step(&ctx.gfx, 5.0);
            ctx.gfx.post.grain = if ctx.recording { 0.0 } else { v.grain() };
        }
        // How wild the lane may turn: calm on EASY / NORMAL, up to 45° on HARD / EXPERT,
        // barrel rolls and upside down on ULTRA.
        let turns = match self.diff {
            Difficulty::Easy | Difficulty::Normal => 0,
            Difficulty::Hard | Difficulty::Expert => 1,
            Difficulty::Ultra => 2,
        };
        // The level's script: one frame (its update, then both layers recorded).
        if self.script.is_some() {
            let info = self.script_info(ctx, tj);
            if let Some(s) = &mut self.script {
                s.frame(info);
            }
        }
        self.perfect_sections(ctx, tj);
        let pm = self.perfect_moment(tj);
        ctx.fx_scale = 1.0 - 0.8 * pm;
        let mut cfx = self.viz.as_ref().map(|v| v.court_cam(ctx.recording, turns)).unwrap_or_default();
        if pm > 0.0 && self.pmoment.1 {
            let d = ((tj - self.pmoment.0) / PERFECT_MOMENT) as f32;
            let swing = (d * std::f32::consts::PI).sin();
            cfx.yaw += 0.16 * swing;
            cfx.lift += 0.06 * swing;
            cfx.roll += 4.0 * swing;
        }
        set_court_cam((cfx.yaw, cfx.lift, cfx.dolly));
        // Post FX.
        let calm = ctx.settings.reduce_flashing;
        ctx.gfx.post.chroma = if ctx.settings.chromatic { 0.15 + if calm { 0.0 } else { self.impact * 2.5 } } else { 0.0 };
        ctx.gfx.post.flash = if self.impact > 0.5 && !calm { alpha(WHITE, 0.45) } else { alpha(self.flash_color, self.flash.min(if calm { 0.25 } else { 1.0 }) * 0.35) };
        ctx.gfx.post.bloom = 0.5 + 0.15 * energy;
        if let Phase::Failed(ft) = self.phase {
            ctx.gfx.post.desat = (ft / 1.2).min(1.0);
        }
        if pm > 0.0 {
            ctx.gfx.post.desat = ctx.gfx.post.desat.max(0.4 * pm);
            ctx.gfx.post.vignette += 0.25 * pm;
            if !calm {
                ctx.gfx.post.flash = alpha(WHITE, ctx.gfx.post.flash.a.max(0.18 * pm * pm));
            }
        }
        // Camera feel: trauma shake + spring punches, beat breathing, intro push-in.
        let intro = ease_in_out_cubic(clamp01(self.cam_intro / 1.6));
        ctx.gfx.shake = ctx.fx.shake_offset(ctx.time) + self.cam_kick.x + vec2(0.0, (1.0 - intro) * -90.0);
        let build_push = self.show.part_at(tj).map(|(p, k)| if p.section == Section::Build { k * 0.035 } else { 0.0 }).unwrap_or(0.0);
        ctx.gfx.cam_zoom = lerp(1.16, 1.03, intro) * (1.0 + self.cam_zoom.x.max(-0.2) * 0.025 + pulse * 0.004 + build_push);
        // Hand-made themes drift and breathe; a data level's camera is the author's.
        let drift = self.viz.as_ref().is_some_and(|v| !v.is_data());
        ctx.gfx.cam_rot = self.cam_roll.x * 0.3 + if drift { (ctx.time * 0.35).sin() * 1.2 } else { 0.0 } + cfx.roll;
        ctx.gfx.cam_flip = cfx.flip;
        if drift {
            // Visualizer: the camera breathes with the beat and drifts slowly.
            ctx.gfx.cam_zoom *= 1.0 + 0.012 * pulse + 0.01 * (ctx.time * 0.21).sin();
            ctx.gfx.shake += vec2((ctx.time * 0.27).sin() * 14.0, (ctx.time * 0.19).cos() * 8.0);
        }
        // Comets: the frame narrows onto the waiting comet, then a zoom-blur rush as it strikes.
        let mut charge = 0.0f32;
        let mut rush: Option<(Vec2, f32)> = None;
        for n in self.notes.iter().skip(self.first.saturating_sub(2)) {
            if n.n.t - self.max_fly > tj {
                break;
            }
            if n.n.kind == NoteKind::Comet && n.state == NState::Pending && tj >= n.n.t - n.f.time {
                let rem = ((n.n.t - tj) / n.f.time) as f32;
                charge = charge.max(1.0 - rem);
                if rem < 0.2 {
                    rush = Some((proj2d(ctx.gfx.vw / 2.0, self.pos_at(n, tj)).0, (0.2 - rem) / 0.2));
                }
            }
        }
        ctx.gfx.post.vignette += 0.38 * charge * charge;
        ctx.gfx.cam_zoom *= 1.0 + 0.035 * charge * charge;
        if ctx.settings.chromatic && !ctx.settings.reduce_flashing {
            ctx.gfx.post.chroma += self.prism_chroma * 3.5;
        }
        let mut zoom = (self.zoom_at, self.zoom_k);
        if let Some((p, k)) = rush {
            if k * 0.09 > zoom.1 {
                zoom = (p, k * 0.09);
            }
        }
        if zoom.1 > 0.003 {
            let u = ctx.gfx.world_uv(zoom.0);
            ctx.gfx.post.zoom = vec3(u.x, u.y, zoom.1);
        }
        for (slot, r) in self.ripples.iter().rev().take(2).enumerate() {
            let u = ctx.gfx.world_uv(r.0);
            let life = 1.0 - r.1 / 0.9;
            ctx.gfx.post.ripples[slot] = vec4(u.x, u.y, 0.02 + r.1 * 1.25, r.2 * life * life);
        }
        if self.impact_t > 0.0 && !ctx.settings.reduce_flashing {
            ctx.gfx.post.impact = 1.0;
        }
        // Glass prism: a real lens bending the stage behind the sphere; bursts as it shatters.
        for n in self.notes.iter().skip(self.first.saturating_sub(4)) {
            if n.n.t - self.max_fly > tj {
                break;
            }
            let Some(gp) = n.prism else { continue };
            if gp.idx == 0 && n.state == NState::Pending && tj >= gp.t_first - n.f.time && tj < gp.ts {
                let (c, s) = proj2d(ctx.gfx.vw / 2.0, self.pos_at(n, tj));
                let u = ctx.gfx.world_uv(c);
                let rad = s * ball_r(NoteKind::Prism) * 1.25 * ctx.gfx.cam_zoom / ctx.gfx.vh;
                ctx.gfx.post.lens = vec4(u.x, u.y, rad, 0.42);
            }
        }
        if self.lens_burst.1 > 0.0 {
            let k = self.lens_burst.1;
            let u = ctx.gfx.world_uv(self.lens_burst.0);
            ctx.gfx.post.lens = vec4(u.x, u.y, 0.05 + (1.0 - k) * 0.22, 0.55 * k);
        }
        if let Some(v) = &self.viz {
            v.apply_view(&mut ctx.gfx, ctx.fx.shake_scale);
        }
        ctx.gfx.resume_scene();
        // Background video plays under the whole light show, locked to the song clock.
        let mut has_video = false;
        if let Some(v) = &mut self.video {
            v.update(tj.max(0.0));
            if v.ready() {
                let g = &ctx.gfx;
                let pad = 0.08;
                let r = Rect::new(-g.vw * pad, -g.vh * pad, g.vw * (1.0 + 2.0 * pad), g.vh * (1.0 + 2.0 * pad));
                let dim = ctx.settings.video_dim.clamp(0.0, 0.95);
                v.draw(&g.mat_video, r, dim, acc, 1.0);
                has_video = true;
            }
        }
        let g = &ctx.gfx;
        let cx = g.vw / 2.0;
        let p3 = |x: f32, y: f32, z: f32| proj2d(cx, vec3(x, y, z));
        let pf = |u: f32, d: f32| proj2d(cx, vec3(u, 0.0, d * LEN)).0;

        // Stage lighting follows the song's sections.
        let (sec, prog) = self.show.part_at(tj).map(|(p, k)| (p.section, k)).unwrap_or((Section::Intro, 0.0));
        let (lights, beams, sway, tint) = match sec {
            Section::Intro => (0.6, 2, 0.6, 0.0),
            Section::Calm => (0.7, 3, 0.8, 0.0),
            Section::Build => (0.7 + 0.45 * prog, 4, 1.0 + 2.2 * prog, 0.0),
            Section::Drop => (1.1, 6, 1.9, 0.0),
            Section::Groove => (0.9, 4, 1.2, 0.3),
            Section::Break => (0.6, 2, 0.5, 1.0),
            Section::Outro => (0.25 + 0.5 * (1.0 - prog), 3, 0.6, 0.0),
        };
        let look = StageLook { beat: pulse, energy, lights, beams, floor_y: Some(860.0), sway, tint, backdrop: if has_video { 0.18 } else { 1.0 } };
        if let Some(v) = &self.viz {
            // The backdrop stays upright; only the lane turns (theme camera roll / flip).
            g.upright_scene();
            v.draw_world(g, &|p| proj2d(cx, p), ctx.time, pulse, &self.entry.meta.title, &self.entry.meta.artist);
            g.resume_scene();
        } else {
            ctx.stage.draw(g, &look);
        }
        // The script's back layer: over the world, behind the court (upright, like the world).
        if let Some(s) = &self.script {
            g.upright_scene();
            s.draw_back(g);
            g.resume_scene();
        }

        // ---- Open stage: horizon line where balls launch + the song's light show in the sky.
        self.draw_sky(g, cx, acc, acc2, tj, pulse, beat_pos, sec, prog);
        g.additive(true);
        for (u, age) in &self.wall_hits {
            let (p, s) = p3(*u, 0.2, LEN);
            let k = 1.0 - age / 0.7;
            draw::glow_raw(g, p, s * 0.8 * (1.0 + (1.0 - k) * 1.5), alpha(brighten(acc, 0.4), k * 0.8));
        }
        g.additive(false);

        // ---- Court floor.
        let near = court_near();
        let fl = [pf(-1.08, 1.0), pf(1.08, 1.0), pf(1.08, -0.18), pf(-1.08, -0.18)];
        draw::quad(fl, [alpha(mix(BG0, acc, 0.22), 0.92), alpha(mix(BG0, acc, 0.22), 0.92), alpha(BG0, 0.96), alpha(BG0, 0.96)]);
        // Runs on toward the camera (off screen in the classic view).
        draw::quad([pf(-1.08, -0.18), pf(1.08, -0.18), pf(1.08, near), pf(-1.08, near)], [alpha(BG0, 0.96); 4]);
        for k in -4..=4 {
            let u = k as f32 * 0.25;
            let a = pf(u, 1.0);
            let b = pf(u, near);
            draw_line(a.x, a.y, b.x, b.y, 1.0, alpha(acc, if k % 2 == 0 { 0.16 } else { 0.07 }));
        }
        if let Some(v) = &self.viz {
            v.draw_court(g, &pf, tj, near);
            v.draw_lane_layers(g, &|p| proj2d(cx, p));
        }
        // Beat lines sweeping toward the paddle.
        let ah = self.approach;
        let first_beat = ((tj - self.entry.meta.offset) / self.beat_len).floor() as i64 - 1;
        for bi in first_beat..first_beat + 14 {
            let bt = self.entry.meta.offset + bi as f64 * self.beat_len;
            let d = ((bt - tj) / ah) as f32;
            if !(0.0..=1.0).contains(&d) {
                continue;
            }
            let bar = bi.rem_euclid(4) == 0;
            let a = pf(-1.05, d);
            let b = pf(1.05, d);
            let al = (if bar { 0.42 } else { 0.16 }) * (1.0 - d * 0.6);
            draw_line(a.x, a.y, b.x, b.y, if bar { 3.0 } else { 1.5 }, alpha(brighten(acc, 0.3), al));
        }
        // Side rails (+ hit pulses racing up them).
        g.additive(true);
        for side in [-1.0f32, 1.0] {
            let a = pf(side * 1.08, 1.0);
            let b = pf(side * 1.08, -0.18);
            draw::quad(
                [a + vec2(-2.0, 0.0), a + vec2(2.0, 0.0), b + vec2(6.0, 0.0), b + vec2(-6.0, 0.0)],
                [alpha(acc, 0.3), alpha(acc, 0.3), alpha(brighten(acc, 0.4), 0.9), alpha(brighten(acc, 0.4), 0.9)],
            );
            let c = pf(side * 1.08, near);
            draw::quad([b + vec2(-6.0, 0.0), b + vec2(6.0, 0.0), c + vec2(14.0, 0.0), c + vec2(-14.0, 0.0)], [alpha(brighten(acc, 0.4), 0.9); 4]);
            for age in &self.rail_pulses {
                let d = age / 0.45;
                let a = pf(side * 1.08, d - 0.05);
                let b = pf(side * 1.08, d + 0.05);
                let c = alpha(WHITE, 0.9 * (1.0 - d));
                draw::quad([a + vec2(-5.0, 0.0), a + vec2(5.0, 0.0), b + vec2(3.0, 0.0), b + vec2(-3.0, 0.0)], [c, c, c, c]);
            }
        }
        g.additive(false);
        if let Some(v) = &self.viz {
            // Visualizer songs: chase lights race down the rails every beat and the
            // lane markings scroll toward you — the whole court moves with the song.
            let bp = beat_pos.rem_euclid(1.0) as f32;
            g.additive(true);
            for side in [-1.0f32, 1.0] {
                for k in 0..4 {
                    let d = 1.0 - ((bp + k as f32 * 0.25) % 1.0);
                    let col = v.chase(d * 0.6 + k as f32 * 0.25 + ctx.time * 0.05);
                    let a0 = pf(side * 1.08, d + 0.06);
                    let b0 = pf(side * 1.08, (d - 0.06).max(-0.18));
                    let al = if k == 0 { 0.95 } else { 0.4 };
                    draw::quad([a0 + vec2(-4.0, 0.0), a0 + vec2(4.0, 0.0), b0 + vec2(9.0, 0.0), b0 + vec2(-9.0, 0.0)], [alpha(col, al); 4]);
                    if k == 0 {
                        draw::glow_raw(g, (a0 + b0) * 0.5, 40.0 + 30.0 * (1.0 - d), alpha(col, 0.5));
                    }
                }
            }
            for lane in [-0.36f32, 0.36] {
                for k in 0..10 {
                    let d = (k as f32 * 0.1 - (beat_pos as f32 * 0.5).rem_euclid(0.1) * 1.0).max(-0.1);
                    let d1 = d + 0.045;
                    if d1 > 1.0 {
                        continue;
                    }
                    let q = [pf(lane - 0.008, d1), pf(lane + 0.008, d1), pf(lane + 0.012, d), pf(lane - 0.012, d)];
                    let col = v.chase(k as f32 * 0.1 + ctx.time * 0.05);
                    draw::quad(q, [alpha(col, 0.18 * (1.0 - d)); 4]);
                }
            }
            g.additive(false);
        }
        {
            let a = pf(-1.08, 0.0);
            let b = pf(1.08, 0.0);
            draw_line(a.x, a.y, b.x, b.y, 2.0, alpha(WHITE, 0.25 + 0.2 * pulse));
        }

        // The script's lane layer (in the court's camera), then its front layer: over the court,
        // under the balls and the HUD.
        if let Some(s) = &self.script {
            s.draw_lane(g);
            g.upright_scene();
            s.draw_front(g);
            g.resume_scene();
        }
        // Visualizer songs: the lyrics live in the world, flying in down the tunnel.
        if let Some(v) = &self.viz {
            if !v.lyrics_over_dark() {
                v.draw_lyrics_3d(g, &|p| proj2d(cx, p), tj, ctx.time);
            }
        }
        // Floor waves: a band of light racing from the paddle line to the horizon.
        g.additive(true);
        for (age, col, rainbow) in &self.floor_waves {
            let d = age / 0.6;
            let z = d * LEN;
            let a = (1.0 - d) * if *rainbow { 0.55 } else { 0.32 };
            let segs = if *rainbow { 12 } else { 1 };
            for sgi in 0..segs {
                let u0 = -1.08 + 2.16 * sgi as f32 / segs as f32;
                let u1 = -1.08 + 2.16 * (sgi + 1) as f32 / segs as f32;
                let c = if *rainbow { hsv(sgi as f32 / segs as f32 + d * 0.3, 0.75, 1.0) } else { *col };
                let q = [p3(u0, 0.0, z + 0.12).0, p3(u1, 0.0, z + 0.12).0, p3(u1, 0.0, (z - 0.06).max(0.0)).0, p3(u0, 0.0, (z - 0.06).max(0.0)).0];
                draw::quad(q, [alpha(c, 0.0), alpha(c, 0.0), alpha(c, a), alpha(c, a)]);
            }
        }
        g.additive(false);

        // Slide tails (sustains on the floor).
        g.additive(true);
        for n in self.notes.iter().skip(self.first.saturating_sub(2)) {
            if n.n.t - self.max_fly > tj {
                break;
            }
            if n.n.kind != NoteKind::Slide || !matches!(n.state, NState::Pending | NState::Sliding) {
                continue;
            }
            // The tail scrolls in at the ball's own speed (its head meets the ball).
            let ah = n.f.time;
            let t0 = n.n.t.max(tj);
            let t1 = n.n.end().min(tj + ah);
            if t1 <= t0 {
                continue;
            }
            let steps = 20;
            let mut pts = Vec::new();
            let mut ws = Vec::new();
            let mut cs = Vec::new();
            for st in 0..=steps {
                let tt = t0 + (t1 - t0) * st as f64 / steps as f64;
                let d = ((tt - tj) / ah) as f32;
                let (p, sc) = proj2d(cx, vec3(n.n.slide_x(tt), 0.0, d * LEN));
                pts.push(p);
                ws.push(sc * 0.06);
                cs.push(alpha(brighten(acc2, 0.2), 0.5 * (1.0 - d * 0.5)));
            }
            if self.viz.as_ref().is_some_and(|v| v.draw_slide(g, &pts, &ws, ctx.time)) {
                continue;
            }
            draw::ribbon(&pts, &ws, &cs);
        }
        g.additive(false);

        // ---- Comet scorch marks on the floor.
        for (x, age) in &self.scorches {
            let k = (1.0 - age / 2.5).max(0.0);
            let ell = |rx: f32, rz: f32| -> Vec<Vec2> {
                (0..28)
                    .map(|i| {
                        let a = i as f32 / 28.0 * std::f32::consts::TAU;
                        p3(x + a.cos() * rx, 0.0, a.sin() * rz).0
                    })
                    .collect()
            };
            draw::poly(&ell(0.22, 0.1), alpha(hex(0x0b0306), 0.6 * k));
            g.additive(true);
            draw::outline(&ell(0.22 + (1.0 - k) * 0.12, 0.1 + (1.0 - k) * 0.04), 3.0, alpha(self.comet[0], 0.7 * k * k), true);
            draw::glow_ellipse_raw(g, p3(*x, 0.0, 0.0).0, 90.0 * k + 20.0, 22.0, alpha(self.comet[0], 0.35 * k * k));
            // Molten cracks radiating across the floor.
            for ci in 0..9u64 {
                let ang = ci as f32 / 9.0 * std::f32::consts::TAU + hash01(ci, (*x * 100.0) as u64) * 0.5;
                let len = 0.25 + 0.35 * hash01(ci, 3);
                let mut prev = p3(*x, 0.0, 0.0).0;
                for st in 1..5 {
                    let f = st as f32 / 4.0;
                    let jit = (hash01(ci * 7 + st as u64, 9) - 0.5) * 0.06;
                    let pnt = p3(x + (ang.cos() * f * len) + jit, 0.0, ang.sin() * f * len * 0.5).0;
                    draw_line(prev.x, prev.y, pnt.x, pnt.y, 2.5 * (1.0 - f * 0.6), alpha(mix(hex(0xffe6b0), self.comet[0], f), k * k * (1.0 - f * 0.5)));
                    prev = pnt;
                }
            }
            g.additive(false);
        }

        // ---- Eclipse: the stage goes dark; only the corona (and a faint halo at the paddle) give light.
        if self.dark > 0.01 {
            let ecl = self.eclipse_at(tj);
            let l0 = ecl.and_then(|(_, p, i)| {
                p.map(|p| {
                    let (c, s) = proj2d(cx, p);
                    (c, 150.0 + s * 0.75, i)
                })
            });
            let (pc, _) = p3(self.paddle, 0.0, 0.0);
            g.darkness(0.95 * self.dark, [l0, Some((pc + vec2(0.0, -16.0), 170.0, 0.32))]);
        }
        // Themes dress the eclipse their own way (over the darkness, under the balls).
        if let Some(v) = &self.viz {
            let light = self.eclipse_at(tj).and_then(|(_, p, _)| p).map(|p| proj2d(cx, p).0);
            v.draw_eclipse(g, self.dark, light, tj);
            // Themes whose lyrics are UI (chat, invites) keep them lit through the eclipse.
            if v.lyrics_over_dark() {
                v.draw_lyrics_3d(g, &|p| proj2d(cx, p), tj, ctx.time);
            }
        }
        // The script's over layer (its lyrics, titles): lit through the eclipse, under the balls.
        if let Some(s) = &self.script {
            g.upright_scene();
            s.draw_over(g);
            g.resume_scene();
        }

        // ---- Landing guides, drawn as light on the floor: each ball's ground track glows
        // down to where it will land, a pool of light builds there, and a thin catch line on
        // the paddle line flares as impact nears.
        let half = self.eff_half(tj);
        g.additive(true);
        for n in self.notes.iter().skip(self.first.saturating_sub(4)) {
            if n.n.t > tj + self.max_fly {
                break;
            }
            if !matches!(n.state, NState::Pending | NState::Caught) || tj < self.spawn_t(n) {
                continue;
            }
            if n.prism.map(|gp| tj < gp.ts).unwrap_or(false) {
                continue; // where the shards go is the surprise of the split
            }
            let k = ((n.n.t - tj) / n.f.time).clamp(0.0, 1.0) as f32;
            let near = (1.0 - k) * (1.0 - k);
            let r_ = ball_r(n.n.kind);
            let col = n.prism.map(|gp| prism_col(gp.idx, gp.n)).unwrap_or_else(|| self.note_color(n.n.kind, acc));
            let x = n.n.x;
            let (c, s) = p3(x, 0.0, 0.0);
            let chain = n.n.kind == NoteKind::Chain;
            let spike = n.n.kind == NoteKind::Spike;
            let big = matches!(n.n.kind, NoteKind::Smash | NoteKind::Comet | NoteKind::Eclipse);

            if n.n.kind == NoteKind::Comet {
                // Comets burn a lane straight down the court instead.
                let a = (0.14 + 0.32 * pulse) * (0.6 + 0.4 * (1.0 - k));
                let lane = [p3(x - 0.008, 0.0, LEN).0, p3(x + 0.008, 0.0, LEN).0, p3(x + 0.05, 0.0, 0.0).0, p3(x - 0.05, 0.0, 0.0).0];
                draw::quad(lane, [alpha(self.comet[0], 0.0), alpha(self.comet[0], 0.0), alpha(self.comet[0], a), alpha(self.comet[0], a)]);
            }

            // Light pool where it lands.
            let pool = if chain { 0.25 } else { 0.12 + 0.75 * near };
            let pr = s * r_ * if big { 3.6 } else if chain { 1.8 } else { 2.8 };
            draw::glow_ellipse_raw(g, c, pr, pr * 0.3, alpha(col, pool));
            if k < 0.15 && !chain {
                draw::glow_ellipse_raw(g, c, pr * 0.6, pr * 0.16, alpha(WHITE, (0.15 - k) * 4.0));
            }

            // Catch line on the paddle line: coloured halo + white-hot core + end ticks.
            if !chain {
                let hw = s * (r_ * 1.5 + 0.015) * (1.0 + 0.6 * k);
                let a = 0.25 + 0.75 * (1.0 - k).powf(0.8);
                let th = if big { 4.0 } else { 3.0 };
                draw::grad_h(Rect::new(c.x - hw, c.y - th * 1.6, hw, th * 3.2), alpha(col, 0.0), alpha(col, 0.5 * a));
                draw::grad_h(Rect::new(c.x, c.y - th * 1.6, hw, th * 3.2), alpha(col, 0.5 * a), alpha(col, 0.0));
                draw::grad_h(Rect::new(c.x - hw * 0.8, c.y - th * 0.35, hw * 0.8, th * 0.7), alpha(WHITE, 0.0), alpha(brighten(col, 0.6), a));
                draw::grad_h(Rect::new(c.x, c.y - th * 0.35, hw * 0.8, th * 0.7), alpha(brighten(col, 0.6), a), alpha(WHITE, 0.0));
                // Ticks sit exactly at the paddle's PERFECT zone: line them up with the paddle's ticks.
                if !spike {
                    let pz = half * 0.38 * s;
                    let lined = (self.paddle - x).abs() <= half * 0.38;
                    let tc = if lined { WHITE } else { brighten(col, 0.4) };
                    for side in [-1.0f32, 1.0] {
                        let tx = c.x + side * pz;
                        draw::quad(
                            [vec2(tx - 1.2, c.y - TICK_H), vec2(tx + 1.2, c.y - TICK_H), vec2(tx + 1.2, c.y + TICK_H), vec2(tx - 1.2, c.y + TICK_H)],
                            [alpha(tc, a); 4],
                        );
                    }
                }
                if spike {
                    // A small hazard cross instead of ticks.
                    let e = s * r_ * 0.9;
                    let sa = 0.5 + 0.5 * near;
                    draw_line(c.x - e, c.y - e * 0.3, c.x + e, c.y + e * 0.3, 3.0, alpha(SPIKE_COL, sa));
                    draw_line(c.x - e, c.y + e * 0.3, c.x + e, c.y - e * 0.3, 3.0, alpha(SPIKE_COL, sa));
                }
            }
        }
        g.additive(false);

        // ---- Balls.
        let tau = std::f32::consts::TAU;
        let nice = self.viz.is_some();
        let viz = self.viz.as_ref();
        let script = self.script.as_ref();
        let comet = self.comet;
        // Ball bodies are the sprites in assets/balls (gfx::balls::draw_ball); glows, flares and
        // the eclipse's corona are drawn live around them.
        let draw_ball = |pos: Vec3, r_: f32, col: Color, kind: NoteKind, fade: f32, spin: f32, g: &Gfx| {
            let (c, s) = proj2d(cx, pos);
            let r = s * r_;
            if pos.z < LEN {
                let (sh, _) = proj2d(cx, vec3(pos.x, 0.0, pos.z));
                draw::disc(sh, r * 1.1, alpha(BG0, 0.45 * fade), 20);
            }
            if viz.is_some_and(|v| v.draw_ball(g, c, r, col, kind, fade, spin)) {
                return;
            }
            // A level script can paint its own balls (docs/SCRIPTS.md, `draw_ball`).
            if script.is_some_and(|s| s.draw_ball(g, c, r, col, kind, fade, spin)) {
                return;
            }
            match kind {
                NoteKind::Eclipse => {
                    // Black sun: a pale corona with turning flares around the sprite's disc, and
                    // the diamond ring running round its edge.
                    g.additive(true);
                    draw::glow_raw(g, c, r * 7.5, alpha(CORONA_COL, 0.5 * fade));
                    draw::glow_raw(g, c, r * 2.7, alpha(WHITE, 0.95 * fade));
                    for k in 0..6 {
                        let a = spin * 0.25 + k as f32 * tau / 6.0;
                        let d = vec2(a.cos(), a.sin());
                        let len = r * (2.6 + 1.2 * ((spin * 1.7 + k as f32 * 2.1).sin() * 0.5 + 0.5));
                        let nrm = vec2(-d.y, d.x) * r * 0.16;
                        draw::quad([c + d * r - nrm, c + d * r + nrm, c + d * len, c + d * len], [alpha(CORONA_COL, 0.8 * fade), alpha(CORONA_COL, 0.8 * fade), alpha(CORONA_COL, 0.0), alpha(CORONA_COL, 0.0)]);
                    }
                    g.additive(false);
                    balls::draw_ball(g, kind, c, r, alpha(WHITE, fade), spin);
                    g.additive(true);
                    let dp = c + vec2((spin * 0.4).cos(), (spin * 0.4).sin()) * r * 0.95;
                    draw::sparkle(dp, r * 1.5, spin * 0.3, alpha(WHITE, fade));
                    g.additive(false);
                }
                NoteKind::Comet => {
                    g.additive(true);
                    draw::glow_raw(g, c, r * 8.0, alpha(comet[0], 0.65 * fade));
                    draw::glow_raw(g, c, r * 3.2, alpha(comet[1], 0.95 * fade));
                    g.additive(false);
                    balls::draw_ball(g, kind, c, r, alpha(WHITE, fade), spin);
                    g.additive(true);
                    draw::sparkle(c, r * (3.6 + 0.9 * (spin * 3.0).sin()), spin * 0.15, alpha(WHITE, 0.85 * fade));
                    g.additive(false);
                }
                NoteKind::Prism => {
                    // Clear glass sphere: the stage behind it is bent by the lens in the post
                    // pass; the sprite is its rim light, fresnel edge and highlights.
                    g.additive(true);
                    draw::glow_raw(g, c, r * 1.25 * 3.2, alpha(Color::new(0.8, 0.92, 1.0, 1.0), 0.28 * fade));
                    g.additive(false);
                    balls::draw_ball(g, kind, c, r, alpha(WHITE, fade), spin);
                }
                _ => {
                    g.additive(true);
                    draw::glow_raw(g, c, r * if kind == NoteKind::Smash { 5.5 } else { 4.0 }, alpha(col, 0.55 * fade));
                    g.additive(false);
                    let tint = if balls::tintable(kind) {
                        // Classic levels' balls are paler; themed ones stay closer to the colour.
                        balls::body_tint(col, nice)
                    } else {
                        // Smash and spike sprites are in their own colours: only dimmed (a
                        // dodged spike).
                        let base = if kind == NoteKind::Spike { SPIKE_COL } else { SMASH_COL };
                        let k = ((col.r + col.g + col.b) / (base.r + base.g + base.b)).min(1.0);
                        Color::new(k, k, k, 1.0)
                    };
                    balls::draw_ball(g, kind, c, r, alpha(tint, fade), spin);
                }
            }
        };
        // Themes string chain beads together (drawn under the beads).
        if let Some(v) = viz {
            let mut beads = Vec::new();
            for n in self.notes.iter().skip(self.first.saturating_sub(60)) {
                if n.n.t - self.max_fly > tj {
                    break;
                }
                if n.n.kind != NoteKind::Chain || !matches!(n.state, NState::Pending | NState::Caught) || n.prism.is_some() {
                    continue;
                }
                let spawn = self.spawn_t(n);
                if tj < spawn {
                    continue;
                }
                let p = ((tj - spawn) / n.f.time) as f32;
                let appear = ease_out_back(clamp01(p / 0.08));
                let (c, s) = proj2d(cx, self.pos_at(n, tj.min(n.n.t + 0.08 * n.f.time)));
                let col = v.ball_color(NoteKind::Chain, n.n.x).unwrap_or_else(|| self.note_color(NoteKind::Chain, acc));
                beads.push((c, s * ball_r(NoteKind::Chain) * appear.max(0.01), col, clamp01(p / 0.05), n.n.t));
            }
            if beads.len() >= 2 {
                v.draw_chain_links(g, &beads, ctx.time);
            }
        }
        for (idx, n) in self.notes.iter().enumerate().skip(self.first.saturating_sub(60)) {
            if n.n.t - self.max_fly > tj {
                break;
            }
            let ah = n.f.time;
            let kind = n.n.kind;
            let r_ = ball_r(kind);
            let pcol = n.prism.map(|gp| viz.and_then(|v| v.shard_color(gp.idx, gp.n)).unwrap_or_else(|| prism_col(gp.idx, gp.n)));
            let col = pcol.unwrap_or_else(|| viz.and_then(|v| v.ball_color(kind, n.n.x)).unwrap_or_else(|| self.note_color(kind, acc)));
            match n.state {
                NState::Pending | NState::Caught => {
                    let spawn = self.spawn_t(n);
                    if tj < spawn {
                        continue;
                    }
                    let p = ((tj - spawn) / ah) as f32;
                    let appear = ease_out_back(clamp01(p / 0.08));
                    let pre_split = n.prism.map(|gp| tj < gp.ts).unwrap_or(false);
                    let now_t = tj.min(n.n.t + 0.08 * ah);
                    let mut pts = Vec::new();
                    let mut ws = Vec::new();
                    let mut cs = Vec::new();
                    match kind {
                        NoteKind::Spike | NoteKind::Eclipse => {}
                        NoteKind::Comet => {
                            // A long burning streak: white-hot head fading through orange to red.
                            for k in 0..30 {
                                let (c, s) = proj2d(cx, self.pos_at(n, now_t - k as f64 * 0.012));
                                let f = k as f32 / 30.0;
                                let flick = 1.0 + 0.15 * ((ctx.time * 40.0 + k as f32 * 1.3).sin());
                                pts.push(c);
                                ws.push(s * r_ * (1.5 - f * 1.4) * flick);
                                cs.push(alpha(mix(mix(self.comet[2], self.comet[0], (f * 3.0).min(1.0)), self.comet[3], (f * 1.6 - 0.5).clamp(0.0, 1.0)), 0.95 * (1.0 - f) * appear));
                            }
                            g.additive(true);
                            draw::ribbon(&pts, &ws, &cs);
                            let wide: Vec<f32> = ws.iter().map(|w| w * 1.9).collect();
                            let faint: Vec<Color> = cs.iter().map(|c| alpha(self.comet[0], c.a * 0.22)).collect();
                            draw::ribbon(&pts, &wide, &faint);
                            g.additive(false);
                        }
                        _ if pre_split => {
                            for k in 0..10 {
                                let f = k as f32 / 10.0;
                                let (c, s) = proj2d(cx, self.pos_at(n, now_t - k as f64 * 0.018 * ah));
                                pts.push(c);
                                ws.push(s * r_ * 0.9 * (1.0 - f));
                                cs.push(alpha(Color::new(0.8, 0.93, 1.0, 1.0), 0.22 * (1.0 - f) * appear));
                            }
                            g.additive(true);
                            draw::ribbon(&pts, &ws, &cs);
                            g.additive(false);
                        }
                        _ => {
                            let len = if n.prism.is_some() { 12 } else { 8 };
                            for k in 0..len {
                                let f = k as f32 / len as f32;
                                let (c, s) = proj2d(cx, self.pos_at(n, now_t - k as f64 * 0.018 * ah));
                                pts.push(c);
                                ws.push(s * r_ * (1.0 - f) * 0.9);
                                let tc = col;
                                cs.push(alpha(tc, 0.4 * (1.0 - f) * appear));
                            }
                            g.additive(true);
                            draw::ribbon(&pts, &ws, &cs);
                            g.additive(false);
                        }
                    }
                    if n.prism.is_some() && !pre_split {
                        // Shards keep their spectrum colour (not washed toward white).
                        let (c, s) = proj2d(cx, self.pos_at(n, now_t));
                        let r = s * r_ * appear.max(0.01);
                        g.additive(true);
                        draw::glow_raw(g, c, r * 4.6, alpha(col, 0.7));
                        g.additive(false);
                        balls::draw_ball(g, NoteKind::Tap, c, r, mix(col, WHITE, 0.12), 0.0);
                    } else {
                        draw_ball(self.pos_at(n, now_t), r_ * appear.max(0.01), col, kind, clamp01(p / 0.05), ctx.time * 6.0 + idx as f32, g);
                    }
                }
                NState::Sliding => {
                    let sx = n.n.slide_x(tj);
                    let sc = viz.and_then(|v| v.ball_color(kind, sx)).unwrap_or(brighten(acc2, 0.2));
                    draw_ball(vec3(sx, r_, 0.0), r_, sc, kind, 1.0, 0.0, g);
                }
                NState::Missed | NState::Dodged => {
                    let since = (tj - n.judged_at) as f32;
                    if since > 0.45 || kind == NoteKind::Slide {
                        continue;
                    }
                    let c = if n.state == NState::Dodged { scale_rgb(SPIKE_COL, 0.7) } else { Judge::Miss.color() };
                    draw_ball(self.pos_at(n, n.n.t + since as f64), r_, c, if n.state == NState::Dodged { NoteKind::Spike } else { NoteKind::Tap }, 1.0 - since / 0.45, 0.0, g);
                }
                NState::Hit => {
                    if matches!(kind, NoteKind::Chain | NoteKind::Eclipse) {
                        continue;
                    }
                    let od = self.out_dur(n);
                    let k = ((tj - n.judged_at) / od) as f32;
                    if !(0.0..1.0).contains(&k) {
                        continue;
                    }
                    let u = lerp(n.hit_u, n.out_x, k);
                    let h = r_ + if n.smashed { 0.12 } else { 0.42 } * (std::f32::consts::PI * k).sin();
                    let c = if n.smashed {
                        viz.and_then(|v| v.ball_color(NoteKind::Smash, n.n.x)).unwrap_or(SMASH_COL)
                    } else if let Some(pc) = pcol {
                        pc
                    } else {
                        viz.and_then(|v| v.ball_color(NoteKind::Tap, n.hit_u)).map(|c| brighten(c, 0.3)).unwrap_or(brighten(acc, 0.4))
                    };
                    draw_ball(vec3(u, h, k * LEN), r_, c, if n.smashed { NoteKind::Smash } else { NoteKind::Tap }, 1.0 - k * 0.3, ctx.time * 10.0, g);
                }
            }
        }

        // ---- Light pillars shooting up from catches.
        g.additive(true);
        for (x, age, col, w) in &self.pillars {
            let k = age / 0.35;
            let (c, s) = p3(*x, 0.0, 0.0);
            let hw = s * 0.07 * w * (1.0 + k * 0.6);
            let h = 520.0 * w * (0.4 + k);
            let a = (1.0 - k).powi(2) * 0.6;
            draw::quad([c + vec2(-hw, 0.0), c + vec2(hw, 0.0), c + vec2(hw * 0.4, -h), c + vec2(-hw * 0.4, -h)], [alpha(*col, a), alpha(*col, a), alpha(*col, 0.0), alpha(*col, 0.0)]);
            draw::quad([c + vec2(-hw * 0.25, 0.0), c + vec2(hw * 0.25, 0.0), c + vec2(0.0, -h * 0.8), c + vec2(0.0, -h * 0.8)], [alpha(WHITE, a), alpha(WHITE, a), alpha(WHITE, 0.0), alpha(WHITE, 0.0)]);
        }
        // ---- Comet lens flares: anamorphic streak + ghosts while it waits and strikes.
        let center = vec2(cx, g.vh * 0.5);
        for n in self.notes.iter().skip(self.first.saturating_sub(2)) {
            if n.n.t - self.max_fly > tj {
                break;
            }
            let ah = n.f.time;
            if n.n.kind != NoteKind::Comet || n.state != NState::Pending || tj < n.n.t - ah {
                continue;
            }
            let rem = ((n.n.t - tj) / ah) as f32;
            let c = proj2d(cx, self.pos_at(n, tj)).0;
            let inten = (0.35 + 0.65 * (1.0 - rem)) * (0.85 + 0.15 * (ctx.time * 30.0).sin());
            let fl = hex(0xbfe4ff);
            let w = 1100.0 * (0.6 + 0.4 * inten);
            draw::grad_h(Rect::new(c.x - w, c.y - 1.5, w, 3.0), alpha(fl, 0.0), alpha(WHITE, 0.9 * inten));
            draw::grad_h(Rect::new(c.x, c.y - 1.5, w, 3.0), alpha(WHITE, 0.9 * inten), alpha(fl, 0.0));
            draw::grad_h(Rect::new(c.x - w * 0.6, c.y - 10.0, w * 0.6, 20.0), alpha(fl, 0.0), alpha(fl, 0.22 * inten));
            draw::grad_h(Rect::new(c.x, c.y - 10.0, w * 0.6, 20.0), alpha(fl, 0.22 * inten), alpha(fl, 0.0));
            draw::sparkle(c, 60.0 + 40.0 * inten, 0.0, alpha(WHITE, 0.8 * inten));
            for (f, r, col) in [(0.55f32, 46.0f32, self.comet[0]), (1.25, 26.0, hex(0x6fe0ff)), (1.6, 80.0, hex(0xb07cff)), (2.1, 18.0, WHITE)] {
                let gpos = c + (center - c) * f;
                draw::glow_raw(g, gpos, r, alpha(col, 0.16 * inten));
                draw::ring(gpos, r * 0.7, 1.5, alpha(col, 0.12 * inten), 28);
            }
        }
        g.additive(false);

        // ---- Paddle (squash/stretch + recoil springs, afterimages).
        if world_only() || self.menu_bg {
            return;
        }
        let half = self.eff_half(tj);
        let sq = self.pad_sq.x * 0.012;
        let rec = self.pad_rec.x * 0.4;
        let (pc0, s) = p3(self.paddle, 0.0, 0.0);
        let pc = pc0 + vec2(0.0, rec * 0.05);
        let w = half * s * (1.0 + sq * 0.9);
        // The paddle sits right on the paddle line (no tilt) so its ticks meet the landing ticks exactly.
        let lift = 0.0;
        let thick = 16.0 * (1.0 - sq * 1.6).max(0.45);
        let tilt = 0.0;
        // Overdrive always shows as the amber paddle; otherwise the player's style.
        let overdrive = self.overdrive(tj);
        let pcol = if overdrive { AMBER } else { acc };
        let look = crate::cosmetics::look(if overdrive { "classic" } else { self.paddle_style }, pcol, ctx.time, self.paddle);
        let _ = tilt;
        let pts: Vec<(Vec2, f32, f32)> = self
            .trail
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, (x, v))| {
                let (tc, ts) = p3(*x, 0.0, 0.0);
                (tc + vec2(0.0, -lift), half * ts, (v / 6.0).min(0.45) * (1.0 - i as f32 / 7.0))
            })
            .collect();
        g.additive(true);
        crate::cosmetics::draw_trail(g, self.trail_style, &pts, thick, look.glow, ctx.time);
        g.additive(false);
        crate::cosmetics::draw_paddle(g, &look, pc + vec2(0.0, -lift), w, thick, self.pad_flash);
        let pz = half * 0.38 * s;
        for side in [-1.0f32, 1.0] {
            let tx = pc0.x + side * pz;
            draw::quad(
                [vec2(tx - 1.2, pc0.y - TICK_H), vec2(tx + 1.2, pc0.y - TICK_H), vec2(tx + 1.2, pc0.y + TICK_H), vec2(tx - 1.2, pc0.y + TICK_H)],
                [alpha(WHITE, 0.85); 4],
            );
        }
        // A caught eclipse rides the paddle as its light source until the lights come back.
        if self.dark > 0.05 {
            let held = self.eclipses.iter().any(|e| tj >= e.spawn && tj < e.end && self.notes[e.note].state == NState::Hit);
            if held {
                draw_ball(vec3(self.paddle, 0.2, 0.0), 0.05, CORONA_COL, NoteKind::Eclipse, self.dark, ctx.time * 6.0, g);
            }
        }

        ctx.fx.draw(&ctx.gfx);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        set_horizon(ctx.gfx.vh);
        let tj = self.vis_time(ctx);
        let cover = ctx.cover(&self.entry);
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let acc = self.accent(tj);
        let hk = ease_out_expo(self.hud_in);
        let hud_shake = ctx.fx.shake_offset(ctx.time) * 0.35;
        // The theme's crisp overlays (a data level's screen layers and lyrics), under the HUD.
        if let Some(v) = &self.viz {
            v.draw_overlay(g);
        }

        // ---- progress line
        let prog = clamp01(((tj - self.start_at) / (self.end_time - self.start_at).max(1.0)) as f32);
        draw_rectangle(0.0, 0.0, vw, 4.0, alpha(WHITE, 0.12 * hk));
        draw_rectangle(0.0, 0.0, vw * prog, 4.0, alpha(brighten(acc, 0.3), 0.9 * hk));
        // Practice loop: A and B on the progress line, the section lit.
        let span = (self.end_time - self.start_at).max(1.0);
        let px = |t: f64| vw * clamp01(((t - self.start_at) / span) as f32);
        if let Some(a) = self.loop_a {
            let xb = self.loop_b.map(px).unwrap_or(px(tj));
            draw_rectangle(px(a), 0.0, (xb - px(a)).max(2.0), 8.0, alpha(AMBER, 0.55 * hk));
            draw_rectangle(px(a) - 1.5, 0.0, 3.0, 16.0, alpha(AMBER, hk));
            if let Some(b) = self.loop_b {
                draw_rectangle(px(b) - 1.5, 0.0, 3.0, 16.0, alpha(AMBER, hk));
            }
        }
        draw::sparkle(vec2(vw * prog, 2.0), 12.0, ctx.time * 2.0, alpha(WHITE, hk));

        let sk = self.skin;
        let skinned = self.viz.as_ref().is_some_and(|v| v.skin().is_some());
        // Phones: their own HUD along the top (the slider and BOUNCE own the bottom).
        if crate::mobile::active() {
            self.draw_phone_hud(ctx, tj, acc, hk);
        } else {
            // ---- song card (top-left)
            let sl = (1.0 - hk) * -560.0;
            if let Some(c) = &cover {
                draw_rectangle(36.0 + sl, 30.0, 92.0, 92.0, WHITE);
                draw_texture_ex(c, 39.0 + sl, 33.0, WHITE, DrawTextureParams { dest_size: Some(vec2(86.0, 86.0)), ..Default::default() });
            }
            let tsize = if skinned { 28.0 } else { 34.0 };
            let title = draw::fit(g, sk.title, &crate::i18n::upper(&self.entry.meta.title), tsize, 0.0, 480.0);
            draw::text_t(g, sk.title, &title, 148.0 + sl, 58.0, tsize, 0.0, if skinned { sk.top } else { WHITE }, Align::Left);
            let label = if self.tutorial { t!("menus.title.tutorial").to_string() } else { self.diff.name().to_string() };
            let pw = draw::measure(g, F::HeroB, &label, 18.0, 0.04) + 34.0;
            draw::skew(Rect::new(148.0 + sl, 84.0, pw, 30.0), 8.0, self.diff.color());
            draw::text_t(g, F::HeroB, &label, 148.0 + sl + pw / 2.0 + 4.0, 99.0, 18.0, 0.04, BG0, Align::Center);
            let practice = (self.mods.practice > 0).then(|| if self.mods.practice == 100 { t!("menus.mods.practice").to_string() } else { t!("menus.mods.practice_pct", p = self.mods.practice) });
            let mut mods: Vec<String> = [(self.mods.auto && !shot_clean(), t!("menus.mods.auto")), (self.mods.no_fail && practice.is_none(), t!("menus.mods.no_fail")), (self.mods.mirror, t!("menus.mods.mirror"))].iter().filter(|m| m.0).map(|m| m.1.to_string()).collect();
            if let Some(p) = practice {
                mods.insert(0, p);
            }
            if !mods.is_empty() {
                draw::text_t(g, F::UiBold, &mods.join("  ·  "), 148.0 + sl + pw + 16.0, 99.0, 14.0, 0.2, AMBER, Align::Left);
            }

            // ---- score (top-right), per-digit bump
            let sr = (1.0 - hk) * 480.0;
            let digits = format!("{:07}", self.shown_score as u64);
            let size = 64.0 * sk.digit_scale;
            let total_w = draw::measure(g, sk.digits, &digits, size, 0.02);
            let mut x = vw - 44.0 - total_w + sr + hud_shake.x;
            let leading = digits.chars().take_while(|c| *c == '0').count().min(6);
            for (i, ch) in digits.chars().enumerate() {
                let s = ch.to_string();
                let b = self.digit_bump.get(i).map(|s| s.x).unwrap_or(0.0) * 0.6;
                let dim = if i < leading { 0.28 } else { 1.0 };
                let (top, bottom, shade) = if skinned { (sk.top, sk.bottom, sk.shade) } else { (WHITE, mix(acc, WHITE, 0.5), scale_rgb(acc, 0.25)) };
                draw::text_fancy(g, sk.digits, &s, x, 70.0 - b + hud_shake.y, size, 0.0, alpha(top, dim), alpha(bottom, dim), alpha(shade, dim), 0.0, Align::Left);
                x += draw::measure(g, sk.digits, &s, size, 0.0) + size * 0.02;
            }
            let lsize = if skinned { 15.0 } else { 22.0 };
            draw::text_t(g, sk.label, &format!("{:.2}%", self.accuracy() * 100.0), vw - 48.0 + sr, 118.0, lsize, 0.08, TEXT, Align::Right);
            let mult = 1 + (self.combo / 20).min(3);
            let od = self.overdrive(tj);
            let mtxt = if od { format!("x{}  OVERDRIVE", mult * 2) } else { format!("x{mult}") };
            let mx = if skinned { vw - 230.0 } else { vw - 190.0 };
            draw::text_t(g, if skinned { sk.label } else { F::HeroB }, &mtxt, mx + sr, 118.0, lsize, 0.04, if od { AMBER } else { alpha(acc, 0.95) }, Align::Right);

            // ---- streak (left): always on screen, the number over a line, STREAK under it.
            {
                let bump = 1.0 + self.combo_bump.x * 0.012;
                let csize = 96.0 * bump * sk.digit_scale;
                let ctext = self.combo.to_string();
                let cx = 60.0 + sl + hud_shake.x;
                let live = if self.combo > 0 { 1.0 } else { 0.45 };
                let (top, bottom, shade) = if skinned { (sk.top, sk.bottom, sk.shade) } else { (WHITE, mix(acc, WHITE, 0.3), scale_rgb(acc, 0.3)) };
                draw::text_fancy(g, sk.digits, &ctext, cx, 520.0 + hud_shake.y, csize, 0.0, alpha(top, live), alpha(bottom, live), alpha(shade, live), 0.0, Align::Left);
                let cw = draw::measure(g, sk.digits, &ctext, csize, 0.0).max(60.0);
                draw_rectangle(0.0, 584.0, cx + cw + 40.0, 3.0, alpha(if skinned { sk.bottom } else { WHITE }, 0.7));
                draw::text_t(g, sk.label, sk.streak, cx + 4.0, 606.0, if skinned { 14.0 } else { 18.0 }, if skinned { 0.3 } else { 0.42 }, alpha(WHITE, 0.85), Align::Left);
            }

            // ---- hit-error bar (smash timing): early left, late right; above the phone slider
            let lift = crate::mobile::hud_lift(vw, vh);
            if ctx.settings.hit_error_bar && !self.mods.auto {
                self.draw_error_bar(g, vw / 2.0, vh - 92.0 - lift + (1.0 - hk) * 120.0, hk);
            }
            // ---- life / drive (bottom)
            let sb = (1.0 - hk) * 120.0;
            let hb = Rect::new(vw / 2.0 - 300.0, vh - 52.0 - lift + sb, 600.0, 14.0);
            let segs = 30;
            let low = self.shown_health < 0.3;
            for i in 0..segs {
                let x = hb.x + i as f32 * hb.w / segs as f32;
                let filled = (i as f32 + 0.5) / segs as f32 <= self.shown_health;
                let col = if low { mix(CORAL, WHITE, 0.3 * (ctx.time * 10.0).sin().max(0.0)) } else if skinned { mix(sk.bar, sk.drive_col, i as f32 / segs as f32) } else { brighten(acc, 0.2) };
                let off = if skinned { sk.bar_off } else { alpha(WHITE, 0.1) };
                draw::skew(Rect::new(x, hb.y, hb.w / segs as f32 - 4.0, hb.h), if skinned { 0.0 } else { 5.0 }, if filled { col } else { off });
            }
            draw::text_t(g, sk.label, sk.life, hb.x - 16.0, hb.y + 7.0, if skinned { 11.0 } else { 14.0 }, 0.3, TEXT_DIM, Align::Right);
            let ob = Rect::new(hb.x, hb.y + 22.0, hb.w, 5.0);
            draw_rectangle(ob.x, ob.y, ob.w, ob.h, alpha(WHITE, 0.08));
            let ofill = if od { ((self.od_until - tj) / (self.beat_len * 16.0)).clamp(0.0, 1.0) as f32 } else { self.od };
            let dc = if skinned { sk.drive_col } else { AMBER };
            draw_rectangle(ob.x, ob.y, ob.w * ofill, ob.h, if od { AMBER } else { alpha(dc, 0.6) });
            draw::text_t(g, sk.label, sk.drive, hb.x - 16.0, ob.y + 3.0, if skinned { 9.0 } else { 12.0 }, 0.3, alpha(dc, 0.8), Align::Right);

        }

        // ---- judgement stamps (anchored to the hit point)
        for p in self.popups.iter().filter(|_| !self.hud_hidden) {
            let base = g.world_to_ui(proj2d(vw / 2.0, p.world).0);
            let k = p.t / 0.62;
            let pop = if k < 0.1 { ease_out_back(k / 0.1) * 1.15 } else { lerp(1.15, 1.0, ease_out_cubic(((k - 0.1) / 0.15).min(1.0))) };
            let a = if k > 0.65 { 1.0 - (k - 0.65) / 0.35 } else { 1.0 };
            let rise = ease_out_expo(k) * 46.0;
            let size = if p.big { 66.0 } else { 42.0 } * pop * sk.judge_scale;
            let y = base.y - 80.0 - rise;
            let x = base.x + p.jitter;
            // Themed stamps: judgement colours from the skin, PERFECT in the colour of its half.
            let (col, rainbow) = if skinned {
                let c = if p.text == Judge::Perfect.label() {
                    if p.world.x < 0.0 { sk.perfect.0 } else { sk.perfect.1 }
                } else if p.color == Judge::Great.color() {
                    sk.great
                } else if p.color == Judge::Good.color() {
                    sk.good
                } else if p.color == Judge::Miss.color() {
                    sk.miss
                } else {
                    p.color
                };
                (c, false)
            } else {
                (p.color, p.rainbow)
            };
            let top = if rainbow { WHITE } else { brighten(col, 0.6) };
            draw::text_fancy(g, sk.judge, p.text, x, y, size, 0.0, alpha(top, a), alpha(col, a), alpha(scale_rgb(col, 0.22), a * 0.95), if rainbow { (ctx.time * 0.35) % 1.0 } else { 0.0 }, Align::Center);
        }

        // ---- toast (overdrive / combo milestones)
        if let Some((text, bt, col)) = self.banner.as_ref().filter(|_| !self.hud_hidden) {
            let k_in = ease_out_back(clamp01(bt / 0.28));
            let k_out = ease_in_cubic(clamp01((bt - 1.45) / 0.3));
            let sub = if text == "OVERDRIVE" { t!("menus.game.overdrive_sub") } else { t!("menus.game.combo_sub") };
            let tw = draw::measure(g, F::Hero, text, 34.0, 0.04).max(draw::measure(g, F::UiBold, sub, 13.0, 0.3)) + 120.0;
            // Visualizer songs keep the top of the screen for the lyrics: the toast slides
            // in on the right, under the score.
            let r = if self.viz.is_some() {
                let x = lerp(vw + 40.0, vw - 60.0 - tw, k_in) + k_out * (tw + 120.0);
                Rect::new(x, 230.0, tw, 76.0)
            } else {
                let y = lerp(-90.0, 150.0, k_in) - k_out * 260.0;
                Rect::new(vw / 2.0 - tw / 2.0, y - 38.0, tw, 76.0)
            };
            g.additive(true);
            draw::glow_ellipse_raw(g, r.center(), tw * 0.7, 70.0, alpha(*col, 0.25));
            g.additive(false);
            draw::chamfer(r, 14.0, alpha(hex(0x0d0a1e), 0.93));
            draw::chamfer_line(r, 14.0, 1.5, alpha(*col, 0.8));
            draw_rectangle(r.x, r.y + 14.0, 6.0, r.h - 14.0, *col);
            draw::sparkle(vec2(r.x + 38.0, r.y + r.h / 2.0), 15.0 + 4.0 * (bt * 8.0).sin().abs(), bt * 2.0, *col);
            draw::text_t(g, F::Hero, text, r.x + 68.0, r.y + 30.0, 34.0, 0.04, WHITE, Align::Left);
            draw::text_t(g, F::UiBold, sub, r.x + 70.0, r.y + 58.0, 13.0, 0.3, alpha(*col, 0.95), Align::Left);
        }

        // ---- tutorial captions
        if self.tutorial && matches!(self.phase, Phase::Playing | Phase::Cleared(_)) {
            if let Some((a, title, sub)) = self.caption(tj) {
                let (title, sub) = caption_words(title, sub);
                let (title, sub) = (title.as_str(), sub.as_str());
                let w = 1000.0;
                let slide = (1.0 - ease_out_expo(a)) * 40.0;
                let r = Rect::new(vw / 2.0 - w / 2.0, 150.0 - slide, w, if sub.is_empty() { 96.0 } else { 140.0 });
                draw::poly(&[vec2(r.x + 30.0, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w - 30.0, r.y + r.h), vec2(r.x, r.y + r.h)], alpha(hex(0xf1eef8), 0.95 * a));
                draw_rectangle(r.x + 30.0, r.y, 160.0, 6.0, alpha(acc, a));
                let tsize = (52.0 * (w - 80.0) / draw::measure(g, F::Hero, title, 52.0, 0.0)).min(52.0);
                draw::text_grad(g, F::Hero, title, vw / 2.0, r.y + 52.0, tsize, 0.0, alpha(scale_rgb(acc, 0.9), a), alpha(scale_rgb(acc, 0.45), a), 0.0, Align::Center);
                if !sub.is_empty() {
                    let ssize = (22.0 * (w - 80.0) / draw::measure(g, F::UiSemi, sub, 22.0, 0.02)).clamp(16.0, 22.0);
                    let sub = draw::fit(g, F::UiSemi, sub, ssize, 0.02, w - 60.0);
                    draw::text_t(g, F::UiSemi, &sub, vw / 2.0, r.y + 106.0, ssize, 0.02, alpha(hex(0x2c2742), a), Align::Center);
                }
            }
        }

        // ---- tutorial spotlight on the thing being explained
        if self.tutorial && self.phase == Phase::Playing {
            if let Some((focus, age)) = self.spotlight(tj) {
                let a = clamp01(age / 0.25) * clamp01((3.6 - age) / 0.4);
                let pulse = 0.5 + 0.5 * (ctx.time * 7.0).sin();
                let cx = vw / 2.0;
                let next_of = |k: NoteKind| self.notes.iter().skip(self.first).find(|n| n.n.kind == k && n.state == NState::Pending && n.n.t > tj && n.n.t < tj + n.f.time);
                let mut spots: Vec<(Vec2, f32, &str)> = Vec::new();
                match focus {
                    "paddle" => {
                        let (p, s) = proj2d(cx, vec3(self.paddle, 0.0, 0.0));
                        spots.push((g.world_to_ui(p - vec2(0.0, 14.0)), self.half_w * s + 30.0, t!("menus.game.spot_paddle")));
                    }
                    "rings" => {
                        if let Some(n) = next_of(NoteKind::Tap) {
                            let (p, s) = proj2d(cx, vec3(n.n.x, 0.0, 0.0));
                            spots.push((g.world_to_ui(p), s * 0.2 + 30.0, t!("menus.game.spot_lands")));
                        }
                    }
                    "smash" => {
                        if let Some(n) = next_of(NoteKind::Smash) {
                            let pr = 1.0 - ((n.n.t - tj) / n.f.time) as f32;
                            let (p, s) = proj2d(cx, self.incoming(n, pr.max(0.0)));
                            spots.push((g.world_to_ui(p), s * 0.12 + 34.0, t!("menus.game.spot_smash")));
                        }
                    }
                    "slides" => {
                        if let Some(n) = next_of(NoteKind::Slide) {
                            let pr = 1.0 - ((n.n.t - tj) / n.f.time) as f32;
                            let (p, s) = proj2d(cx, self.incoming(n, pr.max(0.0)));
                            spots.push((g.world_to_ui(p), s * 0.12 + 34.0, "SLIDE"));
                        }
                    }
                    "chains" => {
                        if let Some(n) = next_of(NoteKind::Chain) {
                            let pr = 1.0 - ((n.n.t - tj) / n.f.time) as f32;
                            let (p, s) = proj2d(cx, self.incoming(n, pr.max(0.0)));
                            spots.push((g.world_to_ui(p), s * 0.1 + 30.0, "CHAIN"));
                        }
                        if let Some(n) = next_of(NoteKind::Spike) {
                            let pr = 1.0 - ((n.n.t - tj) / n.f.time) as f32;
                            let (p, s) = proj2d(cx, self.incoming(n, pr.max(0.0)));
                            spots.push((g.world_to_ui(p), s * 0.12 + 34.0, t!("menus.game.spot_spike")));
                        }
                    }
                    "drive" => {
                        spots.push((vec2(vw / 2.0, vh - 26.0), 330.0, t!("menus.game.spot_drive")));
                    }
                    _ => {}
                }
                for (p, r, label) in spots {
                    let rr = r * (1.0 + 0.06 * pulse);
                    g.additive(true);
                    draw::glow_raw(g, p, rr * 1.8, alpha(acc, 0.25 * a));
                    g.additive(false);
                    if focus == "drive" || focus == "paddle" {
                        let rect = Rect::new(p.x - rr, p.y - 34.0, rr * 2.0, 68.0);
                        draw::brackets(rect, 22.0, 3.0, alpha(WHITE, a * (0.6 + 0.4 * pulse)));
                    } else {
                        draw::ring(p, rr, 3.0, alpha(WHITE, a * (0.6 + 0.4 * pulse)), 48);
                        draw::ring(p, rr + 10.0, 1.5, alpha(acc, a * 0.7), 48);
                    }
                    let ly = if focus == "drive" { p.y - 58.0 } else { p.y - rr - 30.0 };
                    let lw = draw::measure(g, F::HeroB, label, 20.0, 0.06) + 34.0;
                    draw::skew(Rect::new(p.x - lw / 2.0, ly - 16.0, lw, 32.0), 8.0, alpha(acc, a));
                    draw::text_t(g, F::HeroB, label, p.x + 3.0, ly, 20.0, 0.06, alpha(BG0, a), Align::Center);
                }
            }
        }

        // ---- lead-in READY / GO
        let lead_left = (self.start_at - self.t) as f32;
        let edit = ctx.recording && std::env::var("TOKI_REC_EDIT").is_ok();
        if self.phase == Phase::Playing && lead_left > 0.0 && lead_left < 1.4 && !self.tutorial && !edit {
            let txt = if lead_left > 0.7 { t!("menus.game.ready") } else { t!("menus.game.go") };
            let k = 1.0 - (lead_left % 0.7) / 0.7;
            let s = if k < 0.2 { ease_out_back(k / 0.2) } else { 1.0 };
            draw::text_fancy(g, F::Hero, txt, vw / 2.0, vh * 0.4, 96.0 * s, 0.0, WHITE, brighten(acc, 0.4), scale_rgb(acc, 0.3), 0.0, Align::Center);
        }

        // ---- PERFECT SECTION stamp
        let pm = self.perfect_moment(self.vis_time(ctx));
        if pm > 0.0 {
            let d = (self.vis_time(ctx) - self.pmoment.0) as f32;
            let pop = 1.0 + 0.25 * (1.0 - ease_out_back(clamp01(d / 0.18)));
            draw::text_fancy(g, F::Hero, t!("menus.game.perfect_section"), vw / 2.0, vh * 0.22, 58.0 * pop, 0.04, alpha(WHITE, pm), alpha(brighten(acc, 0.5), pm), alpha(scale_rgb(acc, 0.3), pm), 0.0, Align::Center);
        }

        // ---- phase overlays
        if crate::mobile::active() && matches!(self.phase, Phase::Playing | Phase::Ready(_)) {
            self.touch.draw(g, self.paddle, acc, 0.4 + 0.6 * hk, ctx.settings.slider_right);
        }
        match self.phase {
            Phase::Ready(rt) => {
                let k = ease_out_expo(clamp01(rt / 0.45));
                let breathe = 0.5 + 0.5 * (ctx.time * 2.2).sin();
                let beat = crate::app::Beat { pulse: breathe * 0.6, ..Default::default() };
                let cx = vw / 2.0;
                let cy = vh * 0.3;
                // Desktop: no card over the level, a slim strip at the foot of the screen; the
                // world stays live behind it (the song's own world, straight from the menu).
                let slim = !crate::mobile::active();
                if slim {
                    draw::grad_v(Rect::new(-20.0, vh * 0.48, vw + 40.0, vh * 0.52 + 20.0), alpha(BG0, 0.0), alpha(BG0, 0.86 * k));
                    let x0 = 96.0;
                    let y0 = vh * 0.6;
                    let sk = ease_out_expo(clamp01(rt / 0.45));
                    let slide = (1.0 - sk) * -60.0;
                    let s = 128.0;
                    if let Some(c) = &cover {
                        draw_rectangle(x0 + slide - 3.0, y0 - 3.0, s + 6.0, s + 6.0, alpha(WHITE, sk));
                        draw_texture_ex(c, x0 + slide, y0, alpha(WHITE, sk), DrawTextureParams { dest_size: Some(vec2(s, s)), ..Default::default() });
                    }
                    let tx = x0 + s + 32.0 + slide;
                    let title = draw::fit(g, F::Hero, &crate::i18n::upper(&self.entry.meta.title), 62.0, 0.0, vw * 0.5);
                    draw::text_stroke(g, F::Hero, &title, tx, y0 + 40.0, 62.0, 0.0, alpha(WHITE, sk), alpha(scale_rgb(acc, 0.3), sk), 3.0, Align::Left);
                    draw::text_t(g, F::UiBold, &crate::i18n::upper(&self.entry.meta.artist), tx + 2.0, y0 + 88.0, 18.0, 0.32, alpha(TEXT, sk), Align::Left);
                    let dl = if self.tutorial { t!("menus.title.tutorial").to_string() } else { self.diff.name().to_string() };
                    let dw = draw::measure(g, F::Hero, &dl, 20.0, 0.04) + 36.0;
                    draw::skew(Rect::new(tx, y0 + 104.0, dw, 32.0), 9.0, alpha(self.diff.color(), sk));
                    draw::text_t(g, F::Hero, &dl, tx + dw / 2.0 + 3.0, y0 + 120.0, 20.0, 0.04, alpha(BG0, sk), Align::Center);
                } else {
                    draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.62 * k));
                }
                // Cover with an accent glow.
                if let (false, Some(c)) = (slim, &cover) {
                    let ck = ease_out_back(clamp01(rt / 0.4));
                    let s = 230.0 * ck * (1.0 + beat.pulse * 0.015);
                    g.additive(true);
                    draw::glow_raw(g, vec2(cx, cy), 330.0, alpha(acc, 0.35 * k));
                    g.additive(false);
                    draw_rectangle(cx - s / 2.0 - 4.0, cy - s / 2.0 - 4.0, s + 8.0, s + 8.0, alpha(WHITE, k));
                    draw_texture_ex(c, cx - s / 2.0, cy - s / 2.0, alpha(WHITE, k), DrawTextureParams { dest_size: Some(vec2(s, s)), ..Default::default() });
                }
                // Title rises in, then artist + an expanding accent rule (phones).
                let tk = if slim { 0.0 } else { ease_out_expo(clamp01((rt - 0.08) / 0.5)) };
                let ty = cy + 196.0 + (1.0 - tk) * 40.0;
                let title = draw::fit(g, F::Hero, &crate::i18n::upper(&self.entry.meta.title), 84.0, 0.0, vw - 200.0);
                draw::text_stroke(g, F::Hero, &title, cx, ty, 84.0, 0.0, alpha(WHITE, tk), alpha(scale_rgb(acc, 0.3), tk), 3.0, Align::Center);
                let ak = if slim { 0.0 } else { ease_out_expo(clamp01((rt - 0.18) / 0.5)) };
                draw::text_t(g, F::UiBold, &crate::i18n::upper(&self.entry.meta.artist), cx, ty + 58.0, 22.0, 0.32, alpha(TEXT, ak), Align::Center);
                let rw = 340.0 * ak;
                draw_rectangle(cx - rw / 2.0, ty + 84.0, rw, 3.0, alpha(acc, ak));
                let dl = if self.tutorial { t!("menus.title.tutorial").to_string() } else { self.diff.name().to_string() };
                let dw = draw::measure(g, F::Hero, &dl, 24.0, 0.04) + 44.0;
                draw::skew(Rect::new(cx - dw / 2.0, ty + 104.0, dw * ak, 38.0), 10.0, self.diff.color());
                if ak > 0.7 {
                    draw::text_t(g, F::Hero, &dl, cx + 4.0, ty + 123.0, 24.0, 0.04, BG0, Align::Center);
                }
                // Start prompt pulsing on the (muffled) preview's beat.
                let pk = clamp01((rt - 0.35) / 0.3);
                let py = if slim { vh * 0.9 } else { vh * 0.82 };
                let bump = 1.0 + beat.pulse * 0.06;
                let pad = crate::prompts::active();
                let phone = crate::mobile::active() && !pad;
                let py = if phone { vh * 0.62 } else { py };
                if phone {
                    draw::text_t(g, F::Hero, t!("menus.game.tap_to_start"), cx, py, 44.0 * bump, 0.02, alpha(WHITE, pk), Align::Center);
                } else {
                    let kw = if pad { crate::prompts::width(crate::prompts::Glyph::A, 20.0 * bump) } else { draw::measure(g, F::UiBold, "SPACE", 20.0 * bump, 0.04) + 22.0 * bump };
                    let total = kw + 16.0 + draw::measure(g, F::Hero, t!("menus.game.to_start"), 40.0 * bump, 0.02);
                    let x0 = cx - total / 2.0;
                    if pad {
                        crate::prompts::draw(g, crate::prompts::Glyph::A, x0, py, 20.0 * bump, pk);
                    } else {
                        draw::keycap(g, x0, py, "SPACE", 20.0 * bump, alpha(WHITE, pk));
                    }
                    draw::text_t(g, F::Hero, t!("menus.game.to_start"), x0 + kw + 16.0, py, 40.0 * bump, 0.02, alpha(WHITE, pk), Align::Left);
                }
                let help = if phone && vh > vw {
                    t!("menus.game.help_phone_upright")
                } else if phone {
                    t!("menus.game.help_phone")
                } else {
                    match (pad, self.mods.practice > 0) {
                    (true, true) => t!("menus.game.help_pad_practice"),
                    (false, true) => t!("menus.game.help_keys_practice"),
                    (true, false) => t!("menus.game.help_pad"),
                    (false, false) => t!("menus.game.help_keys"),
                    }
                };
                draw::text_t(g, F::UiSemi, help, cx, py + 54.0, 16.0, 0.14, alpha(TEXT_DIM, pk), Align::Center);
                // HIDE UI toggle (remembered; H while playing).
                let br = hide_ui_btn(vw, vh);
                let hover = br.contains(g.mouse()) && !pad;
                let on = self.hud_hidden;
                let col = if on { acc } else { alpha(WHITE, 0.35 + if hover { 0.3 } else { 0.0 }) };
                draw::chamfer(br, 8.0, alpha(if on { scale_rgb(acc, 0.25) } else { BG0 }, 0.85 * pk));
                draw::chamfer_line(br, 8.0, 2.0, alpha(col, pk));
                let label = if on { t!("menus.game.ui_hidden") } else { t!("menus.game.hide_ui") };
                draw::text_t(g, F::UiBold, label, br.x + 18.0, br.y + br.h / 2.0, 15.0, 0.16, alpha(if on { WHITE } else { TEXT }, pk), Align::Left);
                draw::keycap(g, br.x + br.w - 40.0, br.y + br.h / 2.0, "H", 13.0, alpha(WHITE, 0.8 * pk));
            }
            Phase::Paused => {
                if let Some(st) = &mut self.settings {
                    draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.93));
                    st.draw(ctx);
                    return;
                }
                // Phones: bigger buttons for thumbs (their own layout); the desktop: the 0.4.1
                // menu (`draw_pause`).
                let phone = crate::mobile::active();
                let mut open_settings = false;
                if !phone {
                    if let Some(i) = self.draw_pause(ctx, 0.0) {
                        match i {
                            0 => self.phase = Phase::Countdown(1.2),
                            1 => self.want_exit = Some(Exit::Restart),
                            2 => open_settings = true,
                            _ => self.want_exit = Some(Exit::Quit),
                        }
                        ctx.ui.sounds.push(Sfx::UiSelect);
                    }
                } else {
                draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.72));
                let (ih, step, iw, fs) = (112.0, 136.0, (vw - 120.0).min(720.0), 52.0);
                let top = vh / 2.0 - (190.0 + step * 3.0) / 2.0;
                draw::text_fancy(g, F::Hero, t!("menus.game.paused"), vw / 2.0, top, 110.0, 0.0, WHITE, brighten(acc, 0.4), scale_rgb(acc, 0.3), 0.0, Align::Center);
                let items: [&str; PAUSE_ITEMS] = [t!("menus.game.resume"), t!("menus.game.restart"), t!("menus.title.settings"), if self.return_to.is_some() { t!("menus.game.back_to_builder") } else { t!("menus.title.quit") }];
                for (i, it) in items.iter().enumerate() {
                    let y = top + 190.0 + i as f32 * step;
                    let r = Rect::new(vw / 2.0 - iw / 2.0, y - ih / 2.0, iw, ih);
                    let over = r.contains(ctx.ui.mouse);
                    if over && ctx.ui.mouse_moved {
                        self.pause_sel = i;
                    }
                    if over && ctx.ui.pressed {
                        match i {
                            0 => self.phase = Phase::Countdown(1.2),
                            1 => self.want_exit = Some(Exit::Restart),
                            2 => open_settings = true,
                            _ => self.want_exit = Some(Exit::Quit),
                        }
                        ctx.ui.sounds.push(Sfx::UiSelect);
                    }
                    // Cards: RESUME filled, the rest outlined.
                    let fill = i == 0;
                    draw::chamfer(r, 22.0, if fill { acc } else { alpha(BG1, 0.92) });
                    if !fill {
                        draw::chamfer_line(r, 22.0, 2.0, alpha(mix(LINE, acc, 0.5), 1.0));
                    }
                    draw::text_t(g, F::Hero, it, vw / 2.0, y + 2.0, fs, 0.02, if fill { BG0 } else { TEXT }, Align::Center);
                }
                }
                crate::ui::hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &[("↑ ↓", t!("menus.hint_navigate")), ("ENTER", t!("menus.settings.hint_select")), ("ESC", t!("menus.game.resume"))]);
                if open_settings {
                    self.settings = Some(Box::new(super::settings::SettingsScene::overlay(ctx)));
                }
            }
            Phase::Countdown(l) => {
                let n = (l / 0.4).ceil().max(1.0) as i32;
                let k = 1.0 - (l % 0.4) / 0.4;
                let s = if k < 0.25 { ease_out_back(k / 0.25) } else { 1.0 };
                if crate::mobile::active() {
                    draw::text_fancy(g, F::Hero, &n.to_string(), vw / 2.0, vh / 2.0 - 40.0, 150.0 * s, 0.0, WHITE, brighten(acc, 0.4), scale_rgb(acc, 0.3), 0.0, Align::Center);
                } else {
                    // The pause menu flies out, then each count snaps in a diamond.
                    let out = clamp01((1.2 - l) / 0.3);
                    if out < 1.0 {
                        self.draw_pause(ctx, out);
                    }
                    let g = &ctx.gfx;
                    let c = vec2(vw / 2.0, vh / 2.0 - 40.0);
                    let a = clamp01(k / 0.12) * (1.0 - clamp01((k - 0.75) / 0.25) * 0.6);
                    let spin = (1.0 - ease_out_cubic(clamp01(k / 0.3))) * 0.5;
                    let pts = |r: f32| -> [Vec2; 4] { [0.0f32, 1.0, 2.0, 3.0].map(|i| c + Vec2::from_angle(spin - std::f32::consts::FRAC_PI_2 + i * std::f32::consts::FRAC_PI_2) * r) };
                    draw::poly(&pts(120.0 * s), alpha(super::style::PLATE, 0.85 * a));
                    draw::outline(&pts(120.0 * s), 2.0, alpha(WHITE, 0.7 * a), true);
                    draw::outline(&pts(134.0 * s + 30.0 * k), 1.5, alpha(acc, (1.0 - k) * a), true);
                    draw::text_t(g, F::Light, &n.to_string(), c.x, c.y + 4.0, 130.0 * s, 0.0, alpha(WHITE, a), Align::Center);
                }
            }
            Phase::Failed(ft) => {
                let a = clamp01(ft / 0.5);
                draw_rectangle(0.0, 0.0, vw, vh, alpha(hex(0x1a0008), 0.45 * a));
                let shake = if ft < 1.0 { (ft * 60.0).sin() * 10.0 * (1.0 - ft) } else { 0.0 };
                draw::text_fancy(g, F::Hero, t!("menus.results.failed"), vw / 2.0 + shake, vh / 2.0 - 40.0, 170.0 * (0.85 + 0.15 * ease_out_back(a)), 0.0, alpha(WHITE, a), alpha(CORAL, a), alpha(hex(0x3a0010), a), 0.0, Align::Center);
            }
            Phase::Cleared(ct) => {
                self.draw_clear(ctx, ct - self.clear_at);
            }
            Phase::Playing => {}
        }
        // Recording edits (TOKI_REC_EDIT=1): the theme's social-video layer over the HUD.
        if ctx.recording && std::env::var("TOKI_REC_EDIT").is_ok() {
            if let Some(v) = &self.viz {
                v.draw_edit(&ctx.gfx, tj, self.end_time, self.combo);
            }
        }
    }
}

// ====================================================================== loader

/// Loads a song in the background, then starts a game (used by the tutorial).
pub struct LoadThenPlay {
    entry: SongEntry,
    diff: Difficulty,
    chart: Chart,
    tutorial: bool,
    /// The controller tutorial: same song, captions in controller words.
    pad: bool,
    handle: Option<crate::song::LoadHandle>,
    t: f32,
    /// The Game was handed over (the transition keeps updating this scene).
    left: bool,
}

impl LoadThenPlay {
    pub fn tutorial(ctx: &mut Ctx) -> Option<LoadThenPlay> {
        let e = ctx.lib.songs.iter().find(|s| s.has_tutorial()).cloned()?;
        let chart = Chart::parse(&e.read_text("tutorial.json")?)?;
        let handle = if ctx.cached(&e.id).is_some() { None } else { Some(crate::song::load_async(&e)) };
        Some(LoadThenPlay { entry: e, diff: Difficulty::Easy, chart, tutorial: true, pad: false, handle, t: 0.0, left: false })
    }

    /// The tutorial explained for a controller (stick, A, MENU).
    pub fn pad_tutorial(ctx: &mut Ctx) -> Option<LoadThenPlay> {
        let mut l = LoadThenPlay::tutorial(ctx)?;
        l.pad = true;
        pad_captions(&mut l.chart.captions);
        Some(l)
    }

    /// Straight into a song from the main menu (JUMP BACK IN): load, READY, play (no mods).
    pub fn song(ctx: &mut Ctx, e: &SongEntry, d: Difficulty) -> Option<LoadThenPlay> {
        let chart = e.load_chart(d)?;
        let handle = if ctx.cached(&e.id).is_some() { None } else { Some(crate::song::load_async(e)) };
        Some(LoadThenPlay { entry: e.clone(), diff: d, chart, tutorial: false, pad: false, handle, t: 0.0, left: false })
    }
}

/// A tutorial caption in the current language: the captions come with the tutorial song in
/// English, so known ones (by title; the sub in keyboard or controller words) are looked up,
/// anything newer shows as written.
fn caption_words(title: &str, sub: &str) -> (String, String) {
    let (t, keys): (&str, &[(&str, &str)]) = match title {
        // Tutorial songs from before the rename say TOKI.
        "WELCOME TO EUPHONIA" | "WELCOME TO TOKI" => (t!("menus.tut.welcome"), &[("Balls fly at you on the beat. Send every one of them back.", t!("menus.tut.welcome_sub")), ("Balls fly at you on the beat. Send every one back - this time with your controller.", t!("menus.tut.welcome_sub_pad"))]),
        "MOVE YOUR PADDLE" => (t!("menus.tut.move"), &[("Mouse - or the arrow keys / A and D. Hold SHIFT to dash.", t!("menus.tut.move_sub")), ("Left stick: the paddle follows it 1:1. All the way right = the right edge.", t!("menus.tut.move_sub_pad"))]),
        "FOLLOW THE LIGHT" => (t!("menus.tut.light"), &[("A pool of light marks where each ball lands. Line your paddle's ticks up with it.", t!("menus.tut.light_sub"))]),
        "HERE COMES THE DROP" => (t!("menus.tut.drop"), &[]),
        "CATCH IT CENTERED" => (t!("menus.tut.centered"), &[("Middle of the paddle = PERFECT. Edges = GOOD.", t!("menus.tut.centered_sub"))]),
        "SMASH!" => (t!("menus.tut.smash"), &[("Pink balls: catch them AND press SPACE (or click) the moment they land.", t!("menus.tut.smash_sub")), ("Pink balls: catch them AND press A the moment they land.", t!("menus.tut.smash_sub_pad"))]),
        "SLIDES" => (t!("menus.tut.slides"), &[("Some balls stick to your paddle and slide. Stay under them until they let go.", t!("menus.tut.slides_sub"))]),
        "CHAINS & SPIKES" => (t!("menus.tut.chains"), &[("Sweep through the small chain orbs. Red spiked balls: get OUT of the way!", t!("menus.tut.chains_sub"))]),
        "COMET INCOMING" => (t!("menus.tut.comet"), &[("It waits on the horizon, then streaks in. Be on its burning lane.", t!("menus.tut.comet_sub"))]),
        "NOW YOU" => (t!("menus.tut.now"), &[("PERFECTs fill the DRIVE meter - when it fires, your score doubles. Go!", t!("menus.tut.now_sub"))]),
        "PRISM" => (t!("menus.tut.prism"), &[("A glass sphere shatters on the beat. Catch every shard.", t!("menus.tut.prism_sub"))]),
        "TUTORIAL COMPLETE" => (t!("menus.tut.complete"), &[("You're ready. Pick a song and go.", t!("menus.tut.complete_sub")), ("You're ready. MENU pauses any song. Pick one and go.", t!("menus.tut.complete_sub_pad"))]),
        _ => return (title.to_string(), sub.to_string()),
    };
    let s = keys.iter().find(|(en, _)| *en == sub).map(|(_, tr)| tr.to_string()).unwrap_or_else(|| sub.to_string());
    (t.to_string(), s)
}

/// Tutorial captions in controller words. The captions come with the tutorial song (written
/// for mouse and keyboard); the ones that name keys are reworded by their title, anything else
/// stays as it is.
pub fn pad_captions(caps: &mut [crate::chart::Caption]) {
    for c in caps.iter_mut() {
        let sub = match c.title.as_str() {
            "WELCOME TO EUPHONIA" | "WELCOME TO TOKI" => Some("Balls fly at you on the beat. Send every one back - this time with your controller."),
            "MOVE YOUR PADDLE" => Some("Left stick: the paddle follows it 1:1. All the way right = the right edge."),
            "SMASH!" => Some("Pink balls: catch them AND press A the moment they land."),
            "TUTORIAL COMPLETE" => Some("You're ready. MENU pauses any song. Pick one and go."),
            _ => None,
        };
        if let Some(s) = sub {
            c.sub = s.to_string();
        } else {
            // Unknown wording from a newer tutorial: swap the obvious key names.
            c.sub = c.sub.replace("SPACE (or click)", "A").replace("press SPACE", "press A").replace("Hold SHIFT to dash.", "").trim().to_string();
        }
    }
}

impl Scene for LoadThenPlay {
    fn name(&self) -> &'static str {
        "loading"
    }
    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        let song = match &mut self.handle {
            None => ctx.cached(&self.entry.id),
            Some(h) => match h.poll().cloned() {
                Some(Ok(s)) => {
                    ctx.put_cache(s.clone());
                    Some(s)
                }
                Some(Err(e)) => {
                    elog!("load failed: {e}");
                    return Some(Box::new(super::title::Title::new(ctx)));
                }
                None => None,
            },
        };
        if self.t < 0.6 || self.left {
            return None;
        }
        let s = song?;
        self.left = true;
        if self.pad {
            crate::input::force_pad_prompts(true);
        }
        Some(Box::new(Game::new(
            ctx,
            Launch {
                entry: self.entry.clone(),
                diff: self.diff,
                chart: self.chart.clone(),
                song: s,
                mods: if self.tutorial { Mods { no_fail: true, ..Default::default() } } else { Mods::default() },
                start_at: 0.0,
                return_to: None,
                tutorial: self.tutorial,
            },
        )))
    }
    fn draw(&mut self, ctx: &mut Ctx) {
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        let p = self.handle.as_ref().map(|h| h.progress()).unwrap_or(1.0);
        draw::text_fancy(g, F::Hero, if self.pad { t!("menus.settings.pad_tutorial") } else if self.tutorial { t!("menus.title.tutorial") } else { t!("menus.select.get_ready") }, g.vw / 2.0, g.vh / 2.0 - 30.0, 84.0, 0.0, WHITE, brighten(acc, 0.4), scale_rgb(acc, 0.3), 0.0, Align::Center);
        let bar = Rect::new(g.vw / 2.0 - 220.0, g.vh / 2.0 + 40.0, 440.0, 8.0);
        draw::skew(bar, 6.0, alpha(WHITE, 0.15));
        draw::skew(Rect::new(bar.x, bar.y, bar.w * p, bar.h), 6.0, acc);
        draw::text_t(g, F::UiBold, &format!("{}  -  {}", self.entry.meta.artist.to_uppercase(), self.entry.meta.title.to_uppercase()), g.vw / 2.0, g.vh / 2.0 + 80.0, 16.0, 0.3, TEXT_DIM, Align::Center);
    }
}

/// Has the song ended? The music running out only counts once this run started its own music
/// (before that `music_finished` still describes whatever played last).
fn song_over(notes_done: bool, started: bool, music_finished: bool, chart_end_passed: bool) -> bool {
    notes_done || (started && music_finished) || chart_end_passed
}

/// True the first time only: a run ends once, however many frames still ask.
/// Score digits the HUD can bump (7 shown, more once a score passes 9,999,999).
const SCORE_DIGITS_MAX: usize = 10;

pub(super) fn claim_end(finished: &mut bool) -> bool {
    !std::mem::replace(finished, true)
}

#[cfg(test)]
mod finish_tests {
    use super::claim_end;

    /// One clear = one upload: the old Game is updated every frame until the transition swaps
    /// scenes (0.32 s, more frames at high refresh rates, fewer on a hitch), and its clear timer
    /// is past 2.4 s on all of them. Simulates that loop at 240 fps with the real cover time.
    #[test]
    fn a_run_ends_once_while_the_transition_keeps_updating_it() {
        let dt = 1.0 / 240.0;
        let (mut finished, mut ends, mut ct, mut cover) = (false, 0, 2.3f32, None::<f32>);
        loop {
            ct += dt;
            if ct > 2.4 && claim_end(&mut finished) {
                ends += 1;
                cover = Some(0.0); // ctx.go(next): the transition starts
            }
            match cover.as_mut() {
                Some(t) if *t >= 0.32 => break, // swapped: the old scene is gone
                Some(t) => *t += dt,
                None => {}
            }
        }
        assert_eq!(ends, 1);
        // A restart is a fresh Game: its run can end again.
        let mut fresh = false;
        assert!(claim_end(&mut fresh));
    }

    /// klokwark/toki#1: RETRY right after a clear started a run whose lead-in saw the previous
    /// song's "music finished" and cleared with nothing judged.
    #[test]
    fn the_last_songs_end_doesnt_clear_a_new_run() {
        use super::song_over;
        assert!(!song_over(false, false, true, false), "lead-in: the old track ending means nothing");
        assert!(song_over(false, true, true, false), "this run's music ran out: over");
        assert!(song_over(true, false, false, false));
        assert!(song_over(false, false, false, true));
    }
}

#[cfg(test)]
mod pad_tutorial_tests {
    use super::pad_captions;
    use crate::chart::Caption;

    #[test]
    fn captions_speak_controller() {
        let cap = |title: &str, sub: &str| Caption { t: 0.0, d: 1.0, title: title.into(), sub: sub.into(), focus: String::new() };
        let mut caps = vec![
            cap("MOVE YOUR PADDLE", "Mouse - or the arrow keys / A and D. Hold SHIFT to dash."),
            cap("SMASH!", "Pink balls: catch them AND press SPACE (or click) the moment they land."),
            cap("NEW THING", "Then press SPACE (or click) twice. Hold SHIFT to dash."),
            cap("PRISM", "A glass sphere shatters on the beat."),
        ];
        pad_captions(&mut caps);
        assert!(caps[0].sub.contains("Left stick") && !caps[0].sub.contains("SHIFT"));
        assert!(caps[1].sub.contains("press A"));
        assert_eq!(caps[2].sub, "Then press A twice.");
        assert_eq!(caps[3].sub, "A glass sphere shatters on the beat.");
    }
}
