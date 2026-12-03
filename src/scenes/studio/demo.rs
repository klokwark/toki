//! The Studio's demo: a scripted session played through the real UI. A virtual pointer moves,
//! clicks and drags the actual widgets (aimed at the anchors they register each frame), commands
//! run as if their keys were pressed, and captions explain each feature. Recorded with
//! `TOKI_REC_STUDIO=1 toki --record <song> <difficulty> <out>`.

use super::*;
use crate::input::script_press;

/// One scripted step, at a song-independent time (seconds since the demo started).
#[derive(Clone, Copy)]
enum Act {
    /// Glide to an anchor's centre (+ offset) over `dur` seconds.
    Move(&'static str, f32, f32, f32),
    /// Glide by an offset from where the pointer is.
    MoveBy(f32, f32, f32),
    Click,
    Down,
    Up,
    /// Run a command, showing its keys like a keypress.
    Cmd(&'static str, &'static str),
    /// Press a key (the palette's Enter).
    Key(KeyCode),
    /// Type text, a character every few frames.
    Type(&'static str),
    Caption(&'static str, &'static str),
    /// Move the playhead (relative to where it is).
    Nudge(f64),
    /// Put the playhead shortly before the selected ball lands.
    BeforeSelected(f64),
}

use Act::*;

const SCRIPT: &[(f64, Act)] = &[
    (0.0, Caption("EUPHONIA STUDIO", "The level editor, built into the game")),
    (0.6, Move("tb_play", 0.0, 0.0, 1.0)),
    (1.8, Click),
    (2.2, Caption("THE REAL GAME, LIVE", "What you see is exactly what players get")),
    (6.6, Move("tb_play", 0.0, 0.0, 0.4)),
    (7.1, Click),
    (7.4, Caption("CLICK ANY BALL", "In the game view, the timeline or the ball list")),
    (7.6, Move("tlball:next", 0.0, 0.0, 0.9)),
    (8.7, Click),
    (9.4, Cmd("tool_path", "P")),
    (9.5, Caption("SHAPE ITS FLIGHT", "Launch point, curve, swing, wall bounces, lob")),
    (9.8, Move("handle:CURVE", 0.0, 0.0, 0.8)),
    (10.7, Down),
    (10.8, MoveBy(-150.0, 0.0, 1.0)),
    (11.9, Up),
    (12.3, Move("handle:FROM", 0.0, 0.0, 0.6)),
    (13.0, Down),
    (13.1, MoveBy(130.0, 0.0, 0.8)),
    (14.0, Up),
    (14.4, Move("vp_tabs#1", 0.0, 0.0, 0.6)),
    (15.1, Click),
    (15.2, Caption("TOP VIEW", "Every path at a glance, drag to reshape")),
    (15.7, Move("handle:SWING", 0.0, 0.0, 0.6)),
    (16.4, Down),
    (16.5, MoveBy(110.0, 0.0, 0.8)),
    (17.4, Up),
    (17.8, Cmd("tool_speed", "S")),
    (17.9, Caption("SPEED PER BALL", "Faster balls appear later and hit harder")),
    (18.1, Move("vball:sel", 0.0, 0.0, 0.6)),
    (18.8, Down),
    (18.9, MoveBy(0.0, -110.0, 0.9)),
    (19.9, Up),
    (20.3, Move("vp_tabs#2", 0.0, 0.0, 0.5)),
    (20.9, Click),
    (21.0, Caption("SIDE VIEW", "Lob height and flight time")),
    (21.4, Cmd("tool_path", "P")),
    (21.6, Move("handle:LOB", 0.0, 0.0, 0.5)),
    (22.2, Down),
    (22.3, MoveBy(0.0, -70.0, 0.7)),
    (23.1, Up),
    (23.5, Move("vp_tabs#0", 0.0, 0.0, 0.5)),
    (24.1, Click),
    (24.2, BeforeSelected(1.4)),
    (24.4, Cmd("play", "SPACE")),
    (24.5, Caption("WATCH IT FLY", "")),
    (27.6, Cmd("play", "SPACE")),
    (28.0, Cmd("tool_pattern", "B")),
    (28.1, Caption("PATTERN BRUSH", "Drag across the timeline: streams, stairs, zigzags, spirals")),
    (28.3, Move("tlballs", 120.0, -30.0, 0.8)),
    (29.2, Down),
    (29.3, MoveBy(240.0, 0.0, 1.1)),
    (30.5, Up),
    (31.0, Cmd("palette", "CTRL K")),
    (31.1, Caption("EVERY ACTION, ONE KEYSTROKE AWAY", "The command palette finds all 120+ commands")),
    (31.6, Type("mirror")),
    (32.8, Key(KeyCode::Enter)),
    (33.4, Cmd("tool_select", "V")),
    (33.5, Caption("ANIMATE ANYTHING", "Keyframes, easing curves, music-driven modulators")),
    (33.7, Move("row:Camera", 0.0, 0.0, 0.7)),
    (34.5, Click),
    (34.9, Move("keytog:zoom", 0.0, 0.0, 0.6)),
    (35.6, Click),
    (35.8, Nudge(2.0)),
    (36.0, Move("pr_camera_zoom", 0.0, 0.0, 0.5)),
    (36.6, Down),
    (36.7, MoveBy(110.0, 0.0, 0.8)),
    (37.6, Up),
    (37.9, Move("tl_graph", 0.0, 0.0, 0.5)),
    (38.5, Click),
    (38.6, Caption("GRAPH EDITOR", "Shape the motion between keys")),
    (40.4, Move("tl_graph", 0.0, 0.0, 0.2)),
    (40.7, Click),
    (41.0, Move("o_add_layer", 0.0, 0.0, 0.7)),
    (41.8, Click),
    (41.9, Caption("LAYERS", "Shapes, text, pictures, particles, spectrum bars, lasers")),
    (42.2, Move("menu:Text", 0.0, 0.0, 0.5)),
    (42.8, Click),
    (43.3, Move("gizmo:center", 0.0, 0.0, 0.6)),
    (44.0, Down),
    (44.1, MoveBy(0.0, -150.0, 0.9)),
    (45.1, Up),
    (45.4, Move("gizmo:corner2", 0.0, 0.0, 0.5)),
    (46.0, Down),
    (46.1, MoveBy(50.0, 28.0, 0.8)),
    (47.0, Up),
    (47.2, Move("layer_text", 30.0, 0.0, 0.5)),
    (47.8, Click),
    (48.0, Key(KeyCode::Backspace)),
    (48.1, Key(KeyCode::Backspace)),
    (48.2, Key(KeyCode::Backspace)),
    (48.3, Key(KeyCode::Backspace)),
    (48.5, Type("PRETEND")),
    (49.5, Key(KeyCode::Enter)),
    (49.7, Move("right_tabs#1", 0.0, 0.0, 0.6)),
    (50.4, Click),
    (50.5, Caption("VALIDATE", "Finds what players would trip over, fixes it in one click")),
    (51.8, Move("val_fixall", 0.0, 0.0, 0.6)),
    (52.5, Click),
    (53.5, Move("right_tabs#2", 0.0, 0.0, 0.5)),
    (54.1, Click),
    (54.2, Caption("STATS", "Density, ball kinds, sections, every difficulty side by side")),
    (56.4, Move("row:Lyrics", 0.0, 0.0, 0.6)),
    (57.1, Click),
    (57.2, Caption("LYRICS, TIMED FOR YOU", "Built in: paste the words, it times every one")),
    (59.8, Move("tb_test", 0.0, 0.0, 0.7)),
    (60.6, Caption("PLAY-TEST FROM THE PLAYHEAD", "")),
    (60.7, Click),
];

/// More footage for edits (TOKI_DEMO_SCRIPT=edit): moving a ball across the lane, a wall bounce,
/// a slower ball, scrubbing, every tool, transforms from the menus, a reduced chart, the history,
/// the shortcut sheet, a modulator and a trigger.
const SCRIPT_EDIT: &[(f64, Act)] = &[
    (0.4, Move("tlball:next", 0.0, 0.0, 0.8)),
    (1.3, Click),
    (1.5, BeforeSelected(0.9)),
    (1.8, Move("vball:sel", 0.0, 0.0, 0.8)),
    (2.7, Down),
    (2.8, MoveBy(-260.0, 0.0, 1.4)),
    (4.3, Up),
    (5.7, Move("mb:Shape", 0.0, 0.0, 0.7)),
    (6.5, Click),
    (6.9, Move("menu:Path: bank off the left wall", 0.0, 0.0, 0.6)),
    (7.6, Click),
    (8.0, BeforeSelected(1.6)),
    (8.2, Cmd("play", "SPACE")),
    (10.6, Cmd("play", "SPACE")),
    (11.0, Cmd("tool_speed", "S")),
    (11.1, BeforeSelected(0.9)),
    (11.3, Move("vball:sel", 0.0, 0.0, 0.5)),
    (11.9, Down),
    (12.0, MoveBy(0.0, 130.0, 0.9)),
    (13.0, Up),
    (13.3, BeforeSelected(2.4)),
    (13.5, Cmd("play", "SPACE")),
    (16.4, Cmd("play", "SPACE")),
    (16.6, Cmd("tool_select", "V")),
    (16.8, Move("tl_ruler", -260.0, -6.0, 0.7)),
    (17.6, Down),
    (17.7, MoveBy(520.0, 0.0, 1.5)),
    (19.3, MoveBy(-340.0, 0.0, 1.0)),
    (20.4, Up),
    (20.8, Cmd("tool_draw", "D")),
    (21.0, Move("tlballs", 640.0, 40.0, 0.6)),
    (21.7, Click),
    (22.2, Cmd("tool_erase", "E")),
    (22.5, Click),
    (23.0, Cmd("tool_path", "P")),
    (23.5, Cmd("tool_speed", "S")),
    (24.0, Cmd("tool_knife", "J")),
    (24.5, Cmd("tool_pattern", "B")),
    (25.0, Cmd("tool_stretch", "T")),
    (25.5, Cmd("tool_hand", "H")),
    (26.0, Cmd("tool_select", "V")),
    (26.3, Move("tlballs", 180.0, -55.0, 0.6)),
    (27.0, Down),
    (27.1, MoveBy(520.0, 110.0, 0.8)),
    (28.0, Up),
    (28.3, Move("mb:Balls", 0.0, 0.0, 0.7)),
    (29.1, Click),
    (29.5, Move("menu:Mirror", 0.0, 0.0, 0.5)),
    (30.1, Click),
    (30.7, Cmd("randomize", "R")),
    (31.6, Cmd("quantize", "Q")),
    (32.4, Move("mb:Balls", 0.0, 0.0, 0.6)),
    (33.1, Click),
    (33.5, Move("menu:Humanize (tiny random offsets)", 0.0, 0.0, 0.6)),
    (34.2, Click),
    (34.8, Move("mb:Chart", 0.0, 0.0, 0.6)),
    (35.5, Click),
    (35.9, Move("menu:Make this from the next harder chart", 0.0, 0.0, 0.6)),
    (36.6, Click),
    (37.0, Move("mb:Chart", 0.0, 0.0, 0.4)),
    (37.5, Click),
    (37.9, Move("menu:Make this from the next harder chart", 0.0, 0.0, 0.4)),
    (38.4, Click),
    (39.2, Move("left_tabs#2", 0.0, 0.0, 0.7)),
    (40.0, Click),
    (40.5, Move("row:Mirror", 0.0, 0.0, 0.7)),
    (41.3, Click),
    (42.3, Move("row:Reduce chart", 0.0, 0.0, 0.6)),
    (43.0, Click),
    (43.8, Cmd("help", "F1")),
    (46.2, Key(KeyCode::Escape)),
    (46.6, Move("mb:Animate", 0.0, 0.0, 0.7)),
    (47.4, Click),
    (47.8, Move("menu:Add a modulator", 0.0, 0.0, 0.6)),
    (48.5, Click),
    (49.6, Move("mb:Animate", 0.0, 0.0, 0.6)),
    (50.3, Click),
    (50.7, Move("menu:Add a trigger", 0.0, 0.0, 0.6)),
    (51.4, Click),
    (52.4, Cmd("play", "SPACE")),
];

/// Lyrics (TOKI_DEMO_SCRIPT=lyrics, on a song with timed words): retime a word, paste a line,
/// TRANSCRIBE.
const SCRIPT_LYRICS: &[(f64, Act)] = &[
    (0.4, Move("tl_words", -180.0, 0.0, 0.9)),
    (1.4, Down),
    (1.5, MoveBy(46.0, 0.0, 0.7)),
    (2.3, Up),
    (2.8, Move("row:Lyrics", 0.0, 0.0, 0.8)),
    (3.7, Click),
    (4.1, Move("lyr_text", 0.0, -40.0, 0.7)),
    (4.9, Click),
    (5.2, Type("The storms we chase are leading us")),
    (9.6, Move("lyr_go", 0.0, 0.0, 0.7)),
    (10.4, Click),
];

/// Just play (TOKI_DEMO_SCRIPT=play): a level running in the Studio.
const SCRIPT_PLAY: &[(f64, Act)] = &[(0.3, Cmd("play", "SPACE"))];

fn script() -> &'static [(f64, Act)] {
    match std::env::var("TOKI_DEMO_SCRIPT").as_deref() {
        Ok("edit") => SCRIPT_EDIT,
        Ok("lyrics") => SCRIPT_LYRICS,
        Ok("play") => SCRIPT_PLAY,
        _ => SCRIPT,
    }
}

/// How long the demo runs (the recording stops a little after).
pub fn length() -> f64 {
    match std::env::var("TOKI_DEMO_SCRIPT").as_deref() {
        Ok("edit") => 57.0,
        Ok("lyrics") => 22.0,
        Ok("play") => 8.0,
        _ => 68.0,
    }
}

pub struct Demo {
    t: f64,
    next: usize,
    cur: Vec2,
    /// Glide: from, target anchor (or None = fixed point), offset / point, start, duration, bend
    /// (sideways bow of the path, as a fraction of its length; 0 for drags).
    glide: Option<(Vec2, Option<&'static str>, Vec2, f64, f32, f32)>,
    /// Alternates the side moves bow to.
    moves: u32,
    down: bool,
    press: bool,
    release: bool,
    typing: Vec<char>,
    caption: Option<(&'static str, &'static str, f64)>,
    keycap: Option<(&'static str, f64)>,
    ripples: Vec<(Vec2, f64)>,
}

impl Demo {
    pub fn new() -> Demo {
        Demo { t: 0.0, next: 0, cur: vec2(960.0, 600.0), glide: None, moves: 0, down: false, press: false, release: false, typing: Vec::new(), caption: None, keycap: None, ripples: Vec::new() }
    }
}

impl Studio {
    /// Every frame, first thing in update: advance the script and feed its pointer to the UI.
    pub(super) fn demo_tick(&mut self, ctx: &mut Ctx) {
        let Some(mut d) = self.demo.take() else { return };
        for (k, r) in panels::take_rows() {
            self.kit.anchor(&k, r);
        }
        d.t += ctx.dt as f64;
        d.press = false;
        d.release = false;
        while let Some((at, act)) = script().get(d.next).copied() {
            if at > d.t {
                break;
            }
            d.next += 1;
            match act {
                Move(a, dx, dy, dur) => {
                    d.moves += 1;
                    let bend = if d.moves % 2 == 0 { 0.16 } else { -0.12 };
                    d.glide = Some((d.cur, Some(a), vec2(dx, dy), d.t, dur, bend));
                }
                MoveBy(dx, dy, dur) => {
                    let to = d.cur + vec2(dx, dy);
                    // Drags go straight (they edit something); free moves bow a little.
                    d.moves += 1;
                    let bend = if d.down { 0.0 } else if d.moves % 2 == 0 { 0.1 } else { -0.1 };
                    d.glide = Some((d.cur, None, to, d.t, dur, bend));
                }
                Click => {
                    d.press = true;
                    d.release = true;
                    d.ripples.push((d.cur, d.t));
                }
                Down => {
                    d.press = true;
                    d.down = true;
                    d.ripples.push((d.cur, d.t));
                }
                Up => {
                    d.release = true;
                    d.down = false;
                }
                Cmd(id, keys) => {
                    self.pending.push(Do::Cmd(id));
                    d.keycap = Some((keys, d.t));
                }
                Key(k) => script_press(k),
                Type(s) => d.typing.extend(s.chars()),
                Caption(a, b) => d.caption = Some((a, b, d.t)),
                Nudge(dt) => {
                    let t = self.t + dt;
                    self.pending.push(Do::Seek(t));
                }
                BeforeSelected(dt) => {
                    if let Some(&i) = self.sel_notes().first() {
                        let t = (self.notes()[i].t - dt).max(0.0);
                        self.pending.push(Do::Seek(t));
                    }
                }
            }
        }
        // The glide (eased, following a moving target).
        let mut moving = false;
        if let Some((from, anchor, off, t0, dur, bend)) = d.glide {
            let target = match anchor {
                Some(a) => match self.kit.anchors.get(a) {
                    Some(r) if a == "tlballs" => vec2(r.x, r.y + r.h / 2.0) + off,
                    Some(r) => vec2(r.x + r.w / 2.0, r.y + r.h / 2.0) + off,
                    None => d.cur,
                },
                None => off,
            };
            let k = (((d.t - t0) / dur.max(0.01) as f64) as f32).clamp(0.0, 1.0);
            // A hand's move: quick start, long soft landing; free moves overshoot a touch and
            // settle back, drags land exactly.
            let u = k - 1.0;
            let e = if d.down { 1.0 + u * u * u } else { 1.0 + 1.9 * u * u * u + 0.9 * u * u };
            // Along a gentle arc (a quadratic curve bowed sideways), not a ruler line.
            let dir = target - from;
            let ctrl = from + dir * 0.5 + vec2(-dir.y, dir.x) * bend;
            let w = 1.0 - e;
            d.cur = from * (w * w) + ctrl * (2.0 * w * e) + target * (e * e);
            moving = true;
            if k >= 1.0 {
                d.glide = None;
            }
        }
        // Typing: one character every 0.12 s.
        let mut chars = Vec::new();
        if !d.typing.is_empty() && ((d.t * 60.0) as u64).is_multiple_of(7) {
            chars.push(d.typing.remove(0));
        }
        let ui = &mut ctx.ui;
        ui.mouse = d.cur;
        ui.mouse_moved = moving;
        ui.down = d.down;
        ui.pressed = d.press;
        ui.released = d.release;
        ui.rpressed = false;
        ui.chars = chars;
        self.demo = Some(d);
    }

    /// Last in draw: the pointer, click ripples, captions and keys.
    pub(super) fn demo_draw(&mut self, ctx: &mut Ctx) {
        let Some(d) = self.demo.as_mut() else { return };
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        d.ripples.retain(|(_, t)| d.t - t < 0.5);
        for (p, t) in &d.ripples {
            let k = ((d.t - t) / 0.5) as f32;
            draw::aa_ring(*p, 6.0 + 26.0 * k, 2.0, alpha(acc, 1.0 - k));
        }
        // Caption: lower third, over the viewport.
        // TOKI_DEMO_CLEAN=1: no captions (footage for an edit that adds its own titles).
        let caption = if std::env::var("TOKI_DEMO_CLEAN").is_ok() { None } else { d.caption };
        if let Some((title, sub, t0)) = caption {
            let age = (d.t - t0) as f32;
            let a = clamp01(age / 0.25);
            let x = 330.0 + (1.0 - a) * 20.0;
            let y = 600.0;
            let w = draw::measure(g, F::Hero, title, 34.0, 0.04).max(draw::measure(g, F::Ui, sub, 18.0, 0.0)) + 48.0;
            draw::chamfer(Rect::new(x - 18.0, y - 34.0, w, if sub.is_empty() { 54.0 } else { 84.0 }), 10.0, alpha(BG0, 0.82 * a));
            draw_rectangle(x - 18.0, y - 34.0, 4.0, if sub.is_empty() { 54.0 } else { 84.0 }, alpha(acc, a));
            draw::text_t(g, F::Hero, title, x, y - 6.0, 34.0, 0.04, alpha(WHITE, a), Align::Left);
            if !sub.is_empty() {
                draw::text_t(g, F::Ui, sub, x, y + 28.0, 18.0, 0.0, alpha(TEXT, a), Align::Left);
            }
        }
        // The key that was "pressed".
        let clean = std::env::var("TOKI_DEMO_CLEAN").is_ok();
        if let Some((keys, t0)) = d.keycap.filter(|_| !clean) {
            let age = (d.t - t0) as f32;
            if age < 1.1 {
                let a = clamp01((1.1 - age) / 0.3);
                let w = draw::measure(g, F::Mono, keys, 22.0, 0.0) + 30.0;
                let r = Rect::new(g.vw / 2.0 - w / 2.0, g.vh - 120.0, w, 46.0);
                draw::chamfer(r, 8.0, alpha(BG2, 0.92 * a));
                draw::chamfer_line(r, 8.0, 1.5, alpha(acc, a));
                draw::text_t(g, F::Mono, keys, r.x + w / 2.0, r.y + 24.0, 22.0, 0.0, alpha(WHITE, a), Align::Center);
            }
        }
        // The pointer: Toki's own (as in the game), a touch larger for video, dipping while held.
        let t = &g.tex_cursor;
        let k = 46.0 / t.height() * if d.down { 0.88 } else { 1.0 };
        let size = vec2(t.width(), t.height()) * k;
        let pos = d.cur - crate::gfx::CURSOR_TIP * k;
        g.additive(true);
        draw::glow_raw(g, d.cur + size * 0.3, size.y * 0.7, alpha(acc, 0.22));
        g.additive(false);
        draw_texture_ex(t, pos.x, pos.y, WHITE, DrawTextureParams { dest_size: Some(size), ..Default::default() });
    }

    pub(super) fn demo_done(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.t > length())
    }
}

/// The recorder's Studio scene: `song` open at its first drop, with the demo script running.
pub fn demo_scene(ctx: &mut Ctx, song: &str, diff: usize) -> Box<dyn Scene> {
    let e = ctx.lib.find(song).cloned().or_else(|| ctx.lib.songs.iter().find(|s| !s.protected()).cloned()).expect("songs");
    let (buf, _) = crate::audio::decode_file(&e.audio_path()).expect("decode");
    let a = crate::analysis::analyze(&buf, &|_| {});
    let loaded = Arc::new(LoadedSong { id: e.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(a) });
    ctx.put_cache(loaded.clone());
    ctx.dev.bot = true;
    let mut st = Studio::new(ctx, e, Difficulty::from_index(diff), loaded);
    let drop = st.p.level.show.parts.iter().find(|p| matches!(p.section, crate::show::Section::Drop)).map(|p| p.t).unwrap_or(30.0);
    // TOKI_DEMO_AT=<seconds>: start somewhere else than the first drop.
    st.t = std::env::var("TOKI_DEMO_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(drop + 2.0);
    st.tl.t0 = st.t - 3.0;
    st.tl.pps = 190.0;
    st.markers.clear();
    st.demo = Some(Demo::new());
    Box::new(st)
}
