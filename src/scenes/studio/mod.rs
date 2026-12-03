//! The Studio: Toki's in-game level editor. One level open at a time:
//!
//!   * menu bar and toolbar on top (chrome.rs): every action is a command (commands.rs,
//!     actions.rs), tools with their options, transport;
//!   * left dock: Scene / Balls / History (panels.rs);
//!   * centre: the viewport (viewport.rs): the real game at the playhead, a top and a side view,
//!     click balls to select them, drag their paths and speed;
//!   * right dock: Inspector / Validate / Stats (panels.rs);
//!   * bottom: the timeline (timeline.rs): ruler, overview, markers, sections, balls, lyrics,
//!     keyframes;
//!   * status bar.
//!
//! Everything is data in the song folder (project.rs); the format is docs/LEVEL_V2.md and the
//! editor's own spec is docs/STUDIO.md.

mod actions;
mod balls;
mod claude;
mod chrome;
mod commands;
pub mod demo;
// The vector icons live in gfx (Settings draws them too); `studio::icons` still names them.
pub(crate) use crate::gfx::icons;
pub(crate) mod kit;
pub use kit::BG;
mod lyrics_panel;
mod panels;
pub mod project;
mod timeline;
mod viewport;
pub mod transforms;
pub mod patterns;
pub mod validate;
pub mod stats;

use std::sync::Arc;

use macroquad::prelude::*;

use crate::app::{Ctx, Scene};
use crate::chart::{Difficulty, Note, NoteKind};
use crate::gfx::draw::{self, Align, F};
use crate::sfx::Sfx;
use crate::song::{LoadedSong, SongEntry};
use crate::ui::theme::*;
use crate::util::*;
use commands::Command;
use icons::Icon;
use kit::Level;
use project::Project;

/// What a prop track belongs to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Camera,
    Lane,
    Stage,
    Post,
    Layer(String),
}

impl Target {
    /// In capitals (headers, the timeline).
    pub fn label(&self, p: &Project) -> String {
        match self {
            Target::Camera => t!("editor.target.camera").into(),
            Target::Lane => t!("editor.target.lane").into(),
            Target::Stage => t!("editor.target.stage").into(),
            Target::Post => t!("editor.target.post").into(),
            Target::Layer(id) => p.level.doc.layer(id).map(|l| crate::i18n::upper(if l.name.is_empty() { &l.id } else { &l.name })).unwrap_or_default(),
        }
    }

    /// As a name ("Camera", a layer's name): outliner rows, messages.
    pub fn name(&self, p: &Project) -> String {
        match self {
            Target::Camera => t!("editor.scene.camera").into(),
            Target::Lane => t!("editor.scene.lane").into(),
            Target::Stage => t!("editor.scene.stage").into(),
            Target::Post => t!("editor.scene.post").into(),
            Target::Layer(id) => p.level.doc.layer(id).map(|l| if l.name.is_empty() { l.id.clone() } else { l.name.clone() }).unwrap_or_default(),
        }
    }
}

/// What's selected (the inspector shows it).
#[derive(Clone, Debug, PartialEq)]
pub enum Sel {
    /// Nothing: the inspector shows the level (timing, charts).
    None,
    Lyrics,
    Notes(Vec<usize>),
    Target(Target),
    Key { target: Target, prop: String, idx: usize },
    Section(usize),
    Word(usize),
    Modulator(usize),
    Trigger(usize),
    Marker(usize),
}

impl Sel {
    pub fn notes(&self) -> &[usize] {
        match self {
            Sel::Notes(v) => v,
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Draw,
    Path,
    Speed,
    Erase,
    Knife,
    Pattern,
    Stretch,
    Hand,
}

/// (tool, icon, id, shortcut). The id is English: studio.json keeps it and QA picks tools by it
/// (`TOKI_SHOT_TOOL`); the UI shows `tool_text`.
pub const TOOLS: [(Tool, Icon, &str, &str); 9] = [
    (Tool::Select, Icon::Select, "Select", "V"),
    (Tool::Draw, Icon::Pen, "Draw", "D"),
    (Tool::Path, Icon::Path, "Path", "P"),
    (Tool::Speed, Icon::Speed, "Speed", "S"),
    (Tool::Erase, Icon::Eraser, "Erase", "E"),
    (Tool::Knife, Icon::Knife, "Knife", "J"),
    (Tool::Pattern, Icon::Brush, "Pattern", "B"),
    (Tool::Stretch, Icon::Stretch, "Stretch", "T"),
    (Tool::Hand, Icon::Hand, "Hand", "H"),
];

/// A tool's (name, toolbar tooltip, status-bar hint) in the player's language.
pub fn tool_text(t: Tool) -> (&'static str, &'static str, &'static str) {
    match t {
        Tool::Select => (t!("editor.tool.select"), t!("editor.cmd.tool_select"), t!("editor.tool.select_hint")),
        Tool::Draw => (t!("editor.tool.draw"), t!("editor.cmd.tool_draw"), t!("editor.tool.draw_hint")),
        Tool::Path => (t!("editor.tool.path"), t!("editor.cmd.tool_path"), t!("editor.tool.path_hint")),
        Tool::Speed => (t!("editor.tool.speed"), t!("editor.cmd.tool_speed"), t!("editor.tool.speed_hint")),
        Tool::Erase => (t!("editor.tool.erase"), t!("editor.cmd.tool_erase"), t!("editor.tool.erase_hint")),
        Tool::Knife => (t!("editor.tool.knife"), t!("editor.cmd.tool_knife"), t!("editor.tool.knife_hint")),
        Tool::Pattern => (t!("editor.tool.pattern"), t!("editor.cmd.tool_pattern"), t!("editor.tool.pattern_hint")),
        Tool::Stretch => (t!("editor.tool.stretch"), t!("editor.cmd.tool_stretch"), t!("editor.tool.stretch_hint")),
        Tool::Hand => (t!("editor.tool.hand"), t!("editor.cmd.tool_hand"), t!("editor.tool.hand_hint")),
    }
}

/// Snap steps per beat.
const SNAPS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];
/// Note kinds the Draw tool places (1-9).
const KINDS: [NoteKind; 9] = [NoteKind::Tap, NoteKind::Smash, NoteKind::Chain, NoteKind::Spike, NoteKind::Slide, NoteKind::Curve, NoteKind::Prism, NoteKind::Comet, NoteKind::Eclipse];

/// A named spot on the timeline (studio.json).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Marker {
    pub t: f64,
    pub name: String,
}

/// Deferred work: clicks happen while drawing, changes happen in update.
pub enum Do {
    Cmd(&'static str),
    Seek(f64),
    Back,
}

/// Panel rects for this frame.
#[derive(Clone, Copy)]
pub struct Layout {
    pub menu: Rect,
    pub tools: Rect,
    pub left: Rect,
    pub view: Rect,
    pub right: Rect,
    pub tl: Rect,
    pub status: Rect,
}

pub struct Studio {
    p: Project,
    diff: Difficulty,
    /// The playhead (song seconds).
    t: f64,
    playing: bool,
    // ---- playback
    rate: f32,
    looping: bool,
    /// Loop region (start < end when set).
    loop_in: f64,
    loop_out: f64,
    metronome: bool,
    hitsounds: bool,
    /// Song time up to which ticks are scheduled.
    sched: f64,
    // ---- tools
    tool: Tool,
    kind: usize,
    snap: usize,
    snap_on: bool,
    /// Speed the Speed tool applies.
    speed_set: f32,
    /// Pattern brush: index into patterns::PATTERNS, width.
    pattern: usize,
    pattern_width: f32,
    sel: Sel,
    // ---- parts
    tl: timeline::View,
    view: viewport::View,
    kit: kit::Kit,
    lyr: lyrics_panel::State,
    cmds: Vec<Command>,
    // ---- docks
    left_tab: usize,
    right_tab: usize,
    out_scroll: f32,
    ins_scroll: f32,
    left_w: f32,
    right_w: f32,
    tl_h: f32,
    open: std::collections::HashMap<&'static str, bool>,
    // ---- misc
    markers: Vec<Marker>,
    taps: Vec<f64>,
    /// "Click again" window for replacing a chart (seconds left).
    confirm: f32,
    clip: Vec<Note>,
    pending: Vec<Do>,
    back: bool,
    /// Command palette (query, highlighted row) while open.
    palette: Option<(String, usize)>,
    help: bool,
    /// The add-layer menu in the outliner.
    add_open: bool,
    autosave_t: f32,
    /// A scene to switch to (play-test), picked up by update.
    next: Option<Box<dyn Scene>>,
    /// The timeline's width last frame (zoom / fit commands).
    view_w_cache: f32,
    /// Validation results and when they were computed (panels.rs `issues`).
    issues: Vec<validate::Issue>,
    issues_diff: Difficulty,
    issues_at: f64,
    /// The scripted demo, when recording one.
    demo: Option<demo::Demo>,
    /// The selection last frame (typing in a field ends when it changes).
    last_sel: Sel,
    /// Claude (the MCP server): a screenshot waiting for the preview, the Claude panel.
    mcp_shot: Option<claude::Shot>,
    mcp_panel: bool,
}

impl Studio {
    pub fn new(ctx: &mut Ctx, entry: SongEntry, diff: Difficulty, song: Arc<LoadedSong>) -> Studio {
        Studio::open(ctx, entry, diff, song, true)
    }

    /// `check_autosave`: offer a newer autosave (not when coming back from a play-test).
    pub(super) fn open(ctx: &mut Ctx, entry: SongEntry, diff: Difficulty, song: Arc<LoadedSong>, check_autosave: bool) -> Studio {
        ctx.stage.set_colors(entry.accent(), entry.accent2());
        let p = Project::open(entry, song);
        let mut s = Studio {
            p,
            diff,
            t: 0.0,
            playing: false,
            rate: 1.0,
            looping: false,
            loop_in: 0.0,
            loop_out: 0.0,
            metronome: false,
            hitsounds: true,
            sched: 0.0,
            tool: Tool::Select,
            kind: 0,
            snap: 3,
            snap_on: true,
            speed_set: 1.5,
            pattern: 0,
            pattern_width: 1.2,
            sel: Sel::None,
            tl: timeline::View::default(),
            view: viewport::View::default(),
            kit: kit::Kit::new(),
            lyr: lyrics_panel::State::default(),
            cmds: commands::all(),
            left_tab: 0,
            right_tab: 0,
            out_scroll: 0.0,
            ins_scroll: 0.0,
            left_w: 300.0,
            right_w: 400.0,
            tl_h: 400.0,
            open: Default::default(),
            markers: Vec::new(),
            taps: Vec::new(),
            confirm: 0.0,
            clip: Vec::new(),
            pending: Vec::new(),
            back: false,
            palette: None,
            help: false,
            add_open: false,
            autosave_t: 0.0,
            next: None,
            view_w_cache: 1600.0,
            issues: Vec::new(),
            issues_diff: diff,
            issues_at: -10.0,
            demo: None,
            last_sel: Sel::None,
            mcp_shot: None,
            mcp_panel: false,
        };
        s.load_meta(check_autosave);
        s
    }

    pub(super) fn say(&mut self, m: impl Into<String>, c: Color) {
        let level = if c == CORAL {
            Level::Error
        } else if c == AMBER {
            Level::Warn
        } else if c == MINT {
            Level::Ok
        } else {
            Level::Info
        };
        self.kit.toast(m, level);
    }

    fn snap_div(&self) -> u32 {
        if self.snap_on {
            SNAPS[self.snap]
        } else {
            48
        }
    }

    fn notes(&self) -> &Vec<Note> {
        &self.p.level.notes[self.diff.index()]
    }

    fn notes_mut(&mut self) -> &mut Vec<Note> {
        &mut self.p.level.notes[self.diff.index()]
    }

    fn sort_notes(&mut self) {
        // Keep the selection on the same notes after sorting.
        let sel: Vec<Note> = self.sel.notes().iter().filter_map(|&i| self.notes().get(i).cloned()).collect();
        self.notes_mut().sort_by(|a, b| a.t.total_cmp(&b.t));
        if !sel.is_empty() {
            let mut used = vec![false; self.notes().len()];
            let mut idx = Vec::new();
            for n in &sel {
                if let Some(i) = self.notes().iter().enumerate().position(|(i, m)| !used[i] && m == n) {
                    used[i] = true;
                    idx.push(i);
                }
            }
            self.sel = Sel::Notes(idx);
        }
    }

    /// Selection indices that still exist, sorted.
    fn sel_notes(&self) -> Vec<usize> {
        let n = self.notes().len();
        let mut v: Vec<usize> = self.sel.notes().iter().copied().filter(|&i| i < n).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn layout(&self, g: &crate::gfx::Gfx) -> Layout {
        let (vw, vh) = (g.vw, g.vh);
        let menu = Rect::new(0.0, 0.0, vw, 30.0);
        let tools = Rect::new(0.0, menu.h, vw, 52.0);
        let status = Rect::new(0.0, vh - 26.0, vw, 26.0);
        let tl_h = self.tl_h.clamp(220.0, vh * 0.6);
        let tl = Rect::new(0.0, status.y - tl_h, vw, tl_h);
        let top = tools.y + tools.h;
        let mid_h = tl.y - top;
        let lw = self.left_w.clamp(220.0, (vw * 0.3).max(220.0));
        let rw = self.right_w.clamp(300.0, (vw * 0.35).max(300.0));
        let left = Rect::new(0.0, top, lw, mid_h);
        let right = Rect::new(vw - rw, top, rw, mid_h);
        let view = Rect::new(lw, top, vw - lw - rw, mid_h);
        Layout { menu, tools, left, view, right, tl, status }
    }

    fn is_open(&self, key: &'static str, default: bool) -> bool {
        *self.open.get(key).unwrap_or(&default)
    }
}

/// QA (`--shot studio`): a song open in the Studio. Env: TOKI_SHOT_SONG, TOKI_SHOT_START,
/// TOKI_SHOT_SEL (camera | lyrics | notes | note | <layer id>), TOKI_SHOT_TOOL (select, draw,
/// path, …), TOKI_SHOT_VIEW (game | top | side), TOKI_SHOT_PANEL (validate | stats | balls |
/// history), TOKI_SHOT_MENU (file, edit, balls, …), TOKI_SHOT_PALETTE=1 (+ TOKI_SHOT_QUERY),
/// TOKI_SHOT_HELP=1.
pub fn debug_studio(ctx: &mut Ctx) -> Box<dyn Scene> {
    let id = std::env::var("TOKI_SHOT_SONG").unwrap_or_else(|_| "rezadead-pretend".into());
    let e = ctx.lib.find(&id).cloned().or_else(|| ctx.lib.songs.iter().find(|s| !s.protected()).cloned()).expect("songs");
    let (buf, _) = crate::audio::decode_file(&e.audio_path()).expect("decode");
    let a = crate::analysis::analyze(&buf, &|_| {});
    let song = Arc::new(LoadedSong { id: e.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(a) });
    ctx.cache.push(song.clone());
    let mut st = Studio::new(ctx, e, Difficulty::Hard, song);
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    st.t = env("TOKI_SHOT_START").parse().unwrap_or(30.0);
    st.tl.t0 = st.t - 3.0;
    st.sel = match env("TOKI_SHOT_SEL").as_str() {
        "" => Sel::None,
        "camera" => Sel::Target(Target::Camera),
        "lyrics" => Sel::Lyrics,
        "notes" | "note" => {
            let t = st.t;
            let v: Vec<usize> = st.notes().iter().enumerate().filter(|(_, n)| n.t > t + 0.2 && n.t < t + 1.4).map(|(i, _)| i).collect();
            Sel::Notes(if env("TOKI_SHOT_SEL") == "note" { v.into_iter().take(1).collect() } else { v })
        }
        id => Sel::Target(Target::Layer(id.to_string())),
    };
    if let Some(t) = TOOLS.iter().find(|t| t.2.eq_ignore_ascii_case(&env("TOKI_SHOT_TOOL"))) {
        st.tool = t.0;
    }
    st.view.mode = match env("TOKI_SHOT_VIEW").as_str() {
        "top" => viewport::Mode::Top,
        "side" => viewport::Mode::Side,
        _ => viewport::Mode::Game,
    };
    match env("TOKI_SHOT_PANEL").as_str() {
        "validate" => st.right_tab = 1,
        "stats" => st.right_tab = 2,
        "balls" => st.left_tab = 1,
        "history" => st.left_tab = 2,
        _ => {}
    }
    if env("TOKI_SHOT_PALETTE") == "1" {
        st.palette = Some((env("TOKI_SHOT_QUERY"), 0));
    }
    st.help = env("TOKI_SHOT_HELP") == "1";
    if let Some((i, _)) = commands::MENUS.iter().enumerate().find(|(_, (_, n))| n.eq_ignore_ascii_case(&env("TOKI_SHOT_MENU"))) {
        st.view.shot_menu = Some(i);
    }
    Box::new(st)
}

fn fmt_clock(t: f64) -> String {
    let t = t.max(0.0);
    format!("{}:{:05.2}", (t / 60.0) as u32, t % 60.0)
}

pub fn kind_label(k: NoteKind) -> &'static str {
    match k {
        NoteKind::Tap => "TAP",
        NoteKind::Smash => "SMASH",
        NoteKind::Chain => "CHAIN",
        NoteKind::Spike => "SPIKE",
        NoteKind::Slide => "SLIDE",
        NoteKind::Curve => "CURVE",
        NoteKind::Prism => "PRISM",
        NoteKind::Comet => "COMET",
        NoteKind::Eclipse => "ECLIPSE",
    }
}

/// A kind's name as a word ("Tap"; kinds keep their English names).
pub fn kind_name(k: NoteKind) -> String {
    let l = kind_label(k);
    format!("{}{}", &l[..1], l[1..].to_lowercase())
}

/// What each kind does, for tooltips.
pub fn kind_hint(k: NoteKind) -> &'static str {
    match k {
        NoteKind::Tap => t!("editor.kind_hint.tap"),
        NoteKind::Smash => t!("editor.kind_hint.smash"),
        NoteKind::Chain => t!("editor.kind_hint.chain"),
        NoteKind::Spike => t!("editor.kind_hint.spike"),
        NoteKind::Slide => t!("editor.kind_hint.slide"),
        NoteKind::Curve => t!("editor.kind_hint.curve"),
        NoteKind::Prism => t!("editor.kind_hint.prism"),
        NoteKind::Comet => t!("editor.kind_hint.comet"),
        NoteKind::Eclipse => t!("editor.kind_hint.eclipse"),
    }
}

pub fn kind_color(k: NoteKind) -> Color {
    match k {
        NoteKind::Tap => hex(0xf2f0ff),
        NoteKind::Smash => hex(0xff3d84),
        NoteKind::Chain => hex(0x3df2ff),
        NoteKind::Spike => hex(0xff2a2a),
        NoteKind::Slide => hex(0xa6ff3d),
        NoteKind::Curve => hex(0xffcf3d),
        NoteKind::Prism => hex(0xc08bff),
        NoteKind::Comet => hex(0xff9e3d),
        NoteKind::Eclipse => hex(0x9aa4ff),
    }
}

/// A ball as the UI shows it: the game's own sprite (assets/balls). Kinds the game tints by
/// the level's colours get the Studio's colour code for that kind, so they stay apart.
pub fn draw_ball(g: &crate::gfx::Gfx, k: NoteKind, c: Vec2, size: f32, a: f32) {
    let tint = if crate::gfx::balls::tintable(k) { kind_color(k) } else { WHITE };
    draw::ball_icon(g, k, c, size, Color { a, ..tint });
}

impl Scene for Studio {
    fn name(&self) -> &'static str {
        "studio"
    }

    fn mcp_call(&mut self, ctx: &mut Ctx, call: crate::mcp::Call) -> Option<crate::mcp::Call> {
        self.handle_mcp(ctx, call)
    }
    fn presence(&self, ctx: &Ctx) -> Option<crate::presence::State> {
        Some(crate::presence::State::Charting { song: Some(crate::presence::song(ctx, &self.p.entry)) })
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.demo_tick(ctx);
        if self.demo_done() {
            ctx.quit = true;
        }
        self.confirm = (self.confirm - ctx.dt).max(0.0);
        let lyr = crate::ui::id("lyr_text");
        if ctx.ui.focus == lyr {
            let inside = self.kit.anchors.get("lyr_text").is_some_and(|r| r.contains(ctx.ui.mouse));
            if self.sel != Sel::Lyrics || crate::input::is_key_pressed(KeyCode::Escape) || (ctx.ui.pressed || ctx.ui.rpressed) && !inside {
                ctx.ui.focus = 0;
            }
        }
        if self.sel != self.last_sel {
            self.kit.cancel_edits(&mut ctx.ui);
            self.last_sel = self.sel.clone();
        }
        self.transport_update(ctx);
        self.poll_lyrics();
        self.mcp_tick();
        self.keys(ctx);
        self.view_update(ctx);
        for d in std::mem::take(&mut self.pending) {
            match d {
                Do::Cmd(id) => self.run_cmd(ctx, id),
                Do::Seek(t) => self.seek(ctx, t),
                Do::Back => self.back = true,
            }
        }
        if let Some(next) = self.next.take() {
            return Some(next);
        }
        self.autosave_tick(ctx);
        if std::mem::take(&mut self.back) {
            self.stop(ctx);
            if self.p.dirty() {
                // Leaving keeps the work: save first; if that fails, stay.
                self.save(ctx);
                if self.p.dirty() {
                    self.autosave_now();
                    self.say(t!("editor.toast.leave_unsaved"), CORAL);
                    return None;
                }
            }
            self.save_meta();
            return Some(Box::new(crate::scenes::editor::EditorHub::new(ctx)));
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        clear_background(kit::BG);
        let l = self.layout(&ctx.gfx);
        self.view_render(ctx, l.view);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let l = self.layout(&ctx.gfx);
        // The palette and the shortcut sheet sit over everything: the panels get no pointer.
        let held = (self.palette.is_some() || self.help).then(|| {
            let m = ctx.ui.mouse;
            let input = ctx.ui.take_input();
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
            (input, m)
        });
        self.kit.begin(&mut ctx.ui, ctx.stage.accent);
        self.draw_viewport(ctx, l.view);
        self.draw_timeline(ctx, l.tl);
        self.draw_left(ctx, l.left);
        self.draw_right(ctx, l.right);
        self.draw_toolbar(ctx, l.tools);
        self.draw_menubar(ctx, l.menu);
        self.draw_status(ctx, l.status);
        self.draw_splitters(ctx, &l);
        self.kit.end(&mut ctx.ui, &ctx.gfx);
        if let Some((input, m)) = held {
            ctx.ui.put_input(input);
            ctx.ui.mouse = m;
        }
        self.draw_palette(ctx);
        self.draw_help(ctx);
        self.draw_claude_panel(ctx);
        self.demo_draw(ctx);
    }
}
