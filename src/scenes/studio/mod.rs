//! The Studio: Toki's in-game level editor (replaces the Song Builder's chart editor; the
//! Builder hub still lists your songs and publishes maps). One level open at a time:
//!
//!   * top bar: back, the level, difficulty, tools, note kind, snap, transport, save;
//!   * left: the outliner (level, camera / lane / stage / post, layers, modulators,
//!     triggers);
//!   * centre: the preview, the real game at the playhead (preview.rs);
//!   * right: the inspector for the selection (props with keyframe buttons, easing, …);
//!   * bottom: the sequencer (timeline.rs): ruler, waveform, sections, the difficulty's balls,
//!     lyrics, and a row per animated prop with its keys.
//!
//! Everything is data in the song folder (project.rs); the format is docs/LEVEL_V2.md.

mod lyrics_panel;
mod panels;
mod preview;
pub mod project;
mod timeline;

use std::sync::Arc;

use macroquad::prelude::*;

use crate::app::{Ctx, Scene};
use crate::audio::MusicOpts;
use crate::chart::{Difficulty, Note, NoteKind};
use crate::gfx::draw::{self, Align, F};
use crate::input::{is_key_down, is_key_pressed};
use crate::sfx::Sfx;
use crate::song::{LoadedSong, SongEntry};
use crate::ui::theme::*;
use crate::util::*;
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
    pub fn label(&self, p: &Project) -> String {
        match self {
            Target::Camera => "CAMERA".into(),
            Target::Lane => "LANE".into(),
            Target::Stage => "STAGE".into(),
            Target::Post => "POST".into(),
            Target::Layer(id) => p.level.doc.layer(id).map(|l| if l.name.is_empty() { l.id.to_uppercase() } else { l.name.to_uppercase() }).unwrap_or_default(),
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
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Select,
    Draw,
}

/// Snap steps per beat.
const SNAPS: [u32; 7] = [1, 2, 3, 4, 6, 8, 16];
/// Note kinds the Draw tool places (1-9).
const KINDS: [NoteKind; 9] = [NoteKind::Tap, NoteKind::Smash, NoteKind::Chain, NoteKind::Spike, NoteKind::Slide, NoteKind::Curve, NoteKind::Prism, NoteKind::Comet, NoteKind::Eclipse];

pub struct Studio {
    p: Project,
    diff: Difficulty,
    /// The playhead (song seconds).
    t: f64,
    playing: bool,
    tool: Tool,
    kind: usize,
    snap: usize,
    sel: Sel,
    tl: timeline::View,
    msg: Option<(String, Color, f32)>,
    back: bool,
    clip: Vec<Note>,
    /// Outliner / inspector scroll.
    out_scroll: f32,
    ins_scroll: f32,
    /// Something the update loop does next (set by clicks while drawing).
    pending: Vec<Do>,
    /// The outliner's add-layer menu is open.
    add_open: bool,
    /// Last pointer x of a scrub drag.
    grab: f32,
    /// Tap-tempo presses.
    taps: Vec<f64>,
    /// "Click again" window for replacing a chart (seconds left).
    confirm: f32,
    lyr: lyrics_panel::State,
    pre: preview::Preview,
}

/// Deferred actions (clicks happen while drawing; changes happen in update).
pub enum Do {
    Save,
    TogglePlay,
    Seek(f64),
    Undo,
    Redo,
    Back,
    Generate,
    Test,
    Export,
}

impl Studio {
    pub fn new(_ctx: &mut Ctx, entry: SongEntry, diff: Difficulty, song: Arc<LoadedSong>) -> Studio {
        let p = Project::open(entry, song);
        Studio {
            p,
            diff,
            t: 0.0,
            playing: false,
            tool: Tool::Select,
            kind: 0,
            snap: 3,
            sel: Sel::None,
            tl: timeline::View::default(),
            msg: None,
            back: false,
            clip: Vec::new(),
            out_scroll: 0.0,
            ins_scroll: 0.0,
            pending: Vec::new(),
            add_open: false,
            grab: 0.0,
            taps: Vec::new(),
            confirm: 0.0,
            lyr: lyrics_panel::State::default(),
            pre: preview::Preview::default(),
        }
    }

    fn say(&mut self, m: impl Into<String>, c: Color) {
        self.msg = Some((m.into(), c, 3.0));
    }

    fn snap_div(&self) -> u32 {
        SNAPS[self.snap]
    }

    fn notes(&self) -> &Vec<Note> {
        &self.p.level.notes[self.diff.index()]
    }

    fn notes_mut(&mut self) -> &mut Vec<Note> {
        &mut self.p.level.notes[self.diff.index()]
    }

    fn sort_notes(&mut self) {
        // Keep the selection on the same notes after sorting.
        let sel: Vec<Note> = match &self.sel {
            Sel::Notes(v) => v.iter().filter_map(|&i| self.notes().get(i).cloned()).collect(),
            _ => Vec::new(),
        };
        self.notes_mut().sort_by(|a, b| a.t.total_cmp(&b.t));
        if !sel.is_empty() {
            let idx = sel.iter().filter_map(|n| self.notes().iter().position(|m| m == n)).collect();
            self.sel = Sel::Notes(idx);
        }
    }

    // ------------------------------------------------------------ transport

    fn play(&mut self, ctx: &mut Ctx) {
        ctx.audio.play_music(self.p.song.buffer.clone(), self.t.max(0.0), MusicOpts { volume: 1.0, fade_in: 0.02, loop_region: None, rate: 1.0, seamless: false });
        ctx.audio.set_lowpass(22000.0, 0.0);
        self.playing = true;
    }

    fn stop(&mut self, ctx: &mut Ctx) {
        if self.playing {
            ctx.audio.stop_music(0.06);
            self.playing = false;
        }
    }

    fn seek(&mut self, ctx: &mut Ctx, t: f64) {
        self.t = t.clamp(0.0, self.p.duration());
        if self.playing {
            self.play(ctx);
        }
    }

    fn save(&mut self, ctx: &mut Ctx) {
        match self.p.save() {
            Ok(w) if w.is_empty() => self.say("NOTHING TO SAVE", TEXT_DIM),
            Ok(w) => {
                if let Some(e) = ctx.lib.find_mut(&self.p.entry.id) {
                    e.meta = self.p.entry.meta.clone();
                    e.refresh_charts();
                }
                self.say(format!("SAVED  {}", w.join(" · ").to_uppercase()), MINT);
                ctx.play(Sfx::UiSelect);
            }
            Err(e) => {
                self.say(format!("SAVE FAILED: {}", e.to_uppercase()), CORAL);
                ctx.play(Sfx::UiError);
            }
        }
    }

    /// Replace this difficulty's balls with a generated chart (asks once when it has balls).
    fn generate(&mut self) {
        if self.confirm <= 0.0 && !self.notes().is_empty() {
            self.confirm = 2.5;
            self.say("CLICK AGAIN TO REPLACE THIS CHART", AMBER);
            return;
        }
        self.confirm = 0.0;
        self.p.checkpoint();
        let c = crate::chart::generate(&self.p.song.analysis, self.p.level.bpm, self.p.level.offset, self.diff, &self.p.entry.id);
        *self.notes_mut() = c.notes;
        self.sel = Sel::None;
        self.say(format!("GENERATED {} BALLS · CTRL+Z UNDOES IT", self.notes().len()), MINT);
    }

    /// Play the current difficulty from two seconds before the playhead; ESC comes back here
    /// with everything as it was (nothing is saved for this).
    fn test_play(&mut self, ctx: &mut Ctx) -> Box<dyn Scene> {
        self.stop(ctx);
        let chart = self.p.chart(self.diff);
        let mut back = Studio::new(ctx, self.p.entry.clone(), self.diff, self.p.song.clone());
        back.p = self.p.clone();
        back.t = self.t;
        back.sel = self.sel.clone();
        back.tl.t0 = self.tl.t0;
        back.tl.pps = self.tl.pps;
        let mut entry = self.p.entry.clone();
        entry.meta.bpm = self.p.level.bpm;
        entry.meta.offset = self.p.level.offset;
        let launch = crate::scenes::game::Launch {
            entry,
            diff: self.diff,
            chart,
            song: self.p.song.clone(),
            mods: crate::scenes::game::Mods { no_fail: true, ..Default::default() },
            start_at: (self.t - 2.0).max(0.0),
            return_to: Some(Box::new(back)),
            tutorial: false,
        };
        Box::new(crate::scenes::game::Game::new(ctx, launch))
    }

    /// Dev machines: save, then seal the song folder as `<id>.toki` next to it with the first
    /// level key baked into this build.
    fn export(&mut self, ctx: &mut Ctx) {
        if !crate::dev::dev_machine() {
            return;
        }
        if self.p.dirty() {
            self.save(ctx);
        }
        let Some(key) = crate::level::keyring().0.first() else {
            self.say("THIS BUILD HAS NO LEVEL KEY (TOKI_LEVEL_KEYS)", CORAL);
            return;
        };
        let dir = self.p.entry.dir.clone();
        let out = dir.with_extension(toki_level::EXT);
        let created = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        match toki_level::pack_folder(&dir, &self.p.entry.id, key, "toki studio", created, &out) {
            Ok((_, report)) => self.say(format!("EXPORTED {} FILES → {}", report.included.len(), out.display()).to_uppercase(), MINT),
            Err(e) => self.say(format!("EXPORT FAILED: {e}").to_uppercase(), CORAL),
        }
    }

    // ------------------------------------------------------------ layout

    /// (top bar, outliner, preview, inspector, sequencer).
    fn layout(g: &crate::gfx::Gfx) -> (Rect, Rect, Rect, Rect, Rect) {
        let (vw, vh) = (g.vw, g.vh);
        let top = Rect::new(0.0, 0.0, vw, 72.0);
        let seq_h = (vh * 0.36).clamp(340.0, 520.0);
        let seq = Rect::new(0.0, vh - seq_h, vw, seq_h);
        let mid_y = top.h;
        let mid_h = seq.y - mid_y;
        let out = Rect::new(0.0, mid_y, 300.0, mid_h);
        let ins = Rect::new(vw - 400.0, mid_y, 400.0, mid_h);
        let pre = Rect::new(out.w, mid_y, vw - out.w - ins.w, mid_h);
        (top, out, pre, ins, seq)
    }

    fn keys(&mut self, ctx: &mut Ctx) {
        if ctx.ui.typing() {
            return;
        }
        let cmd = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl) || is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper);
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        if is_key_pressed(KeyCode::Space) {
            self.pending.push(Do::TogglePlay);
        }
        if cmd && is_key_pressed(KeyCode::S) {
            self.pending.push(Do::Save);
        }
        if cmd && is_key_pressed(KeyCode::Z) {
            self.pending.push(if shift { Do::Redo } else { Do::Undo });
        }
        if cmd && is_key_pressed(KeyCode::Y) {
            self.pending.push(Do::Redo);
        }
        if is_key_pressed(KeyCode::Escape) {
            if self.sel != Sel::None {
                self.sel = Sel::None;
            } else {
                self.pending.push(Do::Back);
            }
        }
        if !cmd && is_key_pressed(KeyCode::V) {
            self.tool = Tool::Select;
        }
        if !cmd && is_key_pressed(KeyCode::D) {
            self.tool = Tool::Draw;
        }
        if is_key_pressed(KeyCode::G) {
            self.snap = (self.snap + 1) % SNAPS.len();
        }
        let digits = [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6, KeyCode::Key7, KeyCode::Key8, KeyCode::Key9];
        for (i, k) in digits.iter().enumerate() {
            if is_key_pressed(*k) {
                self.kind = i;
                // With notes selected, the number changes their kind.
                if let Sel::Notes(v) = self.sel.clone() {
                    self.p.checkpoint();
                    for j in v {
                        if let Some(n) = self.notes_mut().get_mut(j) {
                            n.kind = KINDS[i];
                        }
                    }
                }
            }
        }
        if is_key_pressed(KeyCode::Home) {
            self.pending.push(Do::Seek(0.0));
        }
        // Step the playhead by the snap (arrows) when nothing is selected; with notes
        // selected the arrows nudge them.
        let step = self.p.beat_len() / self.snap_div() as f64;
        let left = is_key_pressed(KeyCode::Left);
        let right = is_key_pressed(KeyCode::Right);
        match self.sel.clone() {
            Sel::Notes(v) if left || right || is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::Down) => {
                self.p.checkpoint();
                let dt = if left { -step } else if right { step } else { 0.0 };
                let dx = if is_key_pressed(KeyCode::Up) { 0.05 } else if is_key_pressed(KeyCode::Down) { -0.05 } else { 0.0 };
                for &j in &v {
                    if let Some(n) = self.notes_mut().get_mut(j) {
                        n.t = (n.t + dt).max(0.0);
                        n.x = (n.x + dx).clamp(-1.0, 1.0);
                        if let Some(e) = n.end_t.as_mut() {
                            *e += dt;
                        }
                    }
                }
                self.sort_notes();
            }
            _ if left || right => {
                let t = self.p.snap(self.t + if left { -step } else { step }, self.snap_div());
                self.pending.push(Do::Seek(t));
            }
            _ => {}
        }
        if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) {
            self.delete_selection();
        }
        if cmd && is_key_pressed(KeyCode::C) {
            if let Sel::Notes(v) = &self.sel {
                self.clip = v.iter().filter_map(|&i| self.notes().get(i).cloned()).collect();
                self.say(format!("COPIED {}", self.clip.len()), TEXT_DIM);
            }
        }
        if cmd && is_key_pressed(KeyCode::V) && !self.clip.is_empty() {
            // Paste at the playhead, keeping the spacing.
            self.p.checkpoint();
            let first = self.clip.iter().map(|n| n.t).fold(f64::MAX, f64::min);
            let at = self.p.snap(self.t, self.snap_div());
            let pasted: Vec<Note> = self.clip.iter().map(|n| {
                let mut m = n.clone();
                m.t = n.t - first + at;
                if let Some(e) = m.end_t.as_mut() {
                    *e = *e - first + at;
                }
                m
            }).collect();
            self.notes_mut().extend(pasted.iter().cloned());
            self.notes_mut().sort_by(|a, b| a.t.total_cmp(&b.t));
            let idx = pasted.iter().filter_map(|n| self.notes().iter().position(|m| m == n)).collect();
            self.sel = Sel::Notes(idx);
        }
        if cmd && is_key_pressed(KeyCode::A) {
            self.sel = Sel::Notes((0..self.notes().len()).collect());
        }
        if is_key_pressed(KeyCode::M) {
            // Mirror the selected notes.
            if let Sel::Notes(v) = self.sel.clone() {
                self.p.checkpoint();
                for j in v {
                    if let Some(n) = self.notes_mut().get_mut(j) {
                        n.x = -n.x;
                        if let Some(e) = n.end_x.as_mut() {
                            *e = -*e;
                        }
                    }
                }
            }
        }
        if is_key_pressed(KeyCode::K) {
            self.key_selected_target_here();
        }
        if !cmd && is_key_pressed(KeyCode::B) {
            self.tap();
        }
        if is_key_pressed(KeyCode::Enter) {
            self.pending.push(Do::Test);
        }
    }

    fn delete_selection(&mut self) {
        match self.sel.clone() {
            Sel::Notes(v) if !v.is_empty() => {
                self.p.checkpoint();
                let mut v = v;
                v.sort_unstable();
                for j in v.into_iter().rev() {
                    if j < self.notes().len() {
                        self.notes_mut().remove(j);
                    }
                }
                self.sel = Sel::None;
            }
            Sel::Key { target, prop, idx } => {
                self.p.checkpoint();
                if let Some(tr) = panels::props_mut(&mut self.p, &target).and_then(|p| p.get_mut(&prop)) {
                    if idx < tr.keys.len() {
                        tr.keys.remove(idx);
                    }
                }
                self.sel = Sel::Target(target);
            }
            Sel::Target(Target::Layer(id)) => {
                self.p.checkpoint();
                self.p.level.doc.layers.retain(|l| l.id != id);
                self.sel = Sel::None;
            }
            Sel::Modulator(i) if i < self.p.level.doc.modulators.len() => {
                self.p.checkpoint();
                self.p.level.doc.modulators.remove(i);
                self.sel = Sel::None;
            }
            Sel::Trigger(i) if i < self.p.level.doc.triggers.len() => {
                self.p.checkpoint();
                self.p.level.doc.triggers.remove(i);
                self.sel = Sel::None;
            }
            Sel::Word(i) if i < self.p.level.words.len() => {
                self.p.checkpoint();
                self.p.level.words.remove(i);
                self.sel = Sel::None;
            }
            _ => {}
        }
    }

    /// K: key every animatable prop of the selected target at the playhead (its current value).
    fn key_selected_target_here(&mut self) {
        let target = match &self.sel {
            Sel::Target(t) | Sel::Key { target: t, .. } => t.clone(),
            _ => return,
        };
        let specs = panels::specs_for(&self.p, &target);
        let t = self.t;
        self.p.checkpoint();
        if let Some(props) = panels::props_mut(&mut self.p, &target) {
            for (name, def, _, _) in specs {
                let tr = props.entry(name.to_string()).or_insert_with(|| toki_level::doc::Track::constant(def));
                let v = tr.sample(t);
                tr.set_key(t, v, toki_level::doc::Ease::OutCubic, 1e-3);
            }
        }
        self.say("KEYED EVERY PROP AT THE PLAYHEAD", TEXT_DIM);
    }

    // ------------------------------------------------------------ top bar

    fn draw_top(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        draw_rectangle(r.x, r.y, r.w, r.h, alpha(BG0, 0.96));
        draw_rectangle(r.x, r.y + r.h - 2.0, r.w, 2.0, alpha(LINE, 1.0));
        let cy = r.y + r.h / 2.0;
        if ctx.ui.button(&ctx.gfx, "st_back", Rect::new(14.0, cy - 22.0, 110.0, 44.0), "BACK", false) {
            self.pending.push(Do::Back);
        }
        let title = format!("{}  ·  {}", self.p.entry.meta.title.to_uppercase(), self.p.entry.meta.artist.to_uppercase());
        let title = draw::fit(&ctx.gfx, F::Hero, &title, 28.0, 0.02, 420.0);
        draw::text_t(&ctx.gfx, F::Hero, &title, 140.0, cy - 6.0, 28.0, 0.02, WHITE, Align::Left);
        let dirty = if self.p.dirty() { "UNSAVED CHANGES" } else { "SAVED" };
        draw::text_t(&ctx.gfx, F::UiBold, dirty, 142.0, cy + 18.0, 12.0, 0.24, if self.p.dirty() { AMBER } else { TEXT_DIM }, Align::Left);

        // Difficulty chips.
        let mut x = 590.0;
        for d in Difficulty::WITH_ULTRA {
            if !self.p.level.has[d.index()] && d != Difficulty::Ultra {
                continue;
            }
            let w = draw::measure(&ctx.gfx, F::UiBold, d.name(), 14.0, 0.14) + 30.0;
            let on = d == self.diff;
            let label = if d == Difficulty::Ultra && !self.p.level.has[4] { "+ ULTRA" } else { d.name() };
            if ctx.ui.chip(&ctx.gfx, &format!("st_d{}", d.index()), Rect::new(x, cy - 18.0, w, 36.0), label, on, d.color()) {
                if d == Difficulty::Ultra && !self.p.level.has[4] {
                    self.p.checkpoint();
                    self.p.level.has[4] = true;
                }
                self.diff = d;
                if matches!(self.sel, Sel::Notes(_)) {
                    self.sel = Sel::None;
                }
            }
            x += w + 8.0;
        }
        x += 18.0;
        // Tools.
        for (tool, name, key) in [(Tool::Select, "SELECT", "V"), (Tool::Draw, "DRAW", "D")] {
            let w = 108.0;
            if ctx.ui.chip(&ctx.gfx, &format!("st_tool{name}"), Rect::new(x, cy - 18.0, w, 36.0), &format!("{name} {key}"), self.tool == tool, acc) {
                self.tool = tool;
            }
            x += w + 8.0;
        }
        // Note kind for DRAW (1-8).
        let kind_name = format!("{} · {}", self.kind + 1, kind_label(KINDS[self.kind]));
        if ctx.ui.chip(&ctx.gfx, "st_kind", Rect::new(x, cy - 18.0, 160.0, 36.0), &kind_name, false, kind_color(KINDS[self.kind])) {
            self.kind = (self.kind + 1) % KINDS.len();
        }
        x += 168.0;
        let snap = format!("SNAP 1/{}", self.snap_div() * 4);
        if ctx.ui.chip(&ctx.gfx, "st_snap", Rect::new(x, cy - 18.0, 130.0, 36.0), &snap, false, acc) {
            self.snap = (self.snap + 1) % SNAPS.len();
        }

        // Transport on the right (the clock is in the sequencer).
        let rx = r.w - 16.0;
        if ctx.ui.button(&ctx.gfx, "st_save", Rect::new(rx - 120.0, cy - 22.0, 120.0, 44.0), "SAVE", self.p.dirty()) {
            self.pending.push(Do::Save);
        }
        let pl = if self.playing { "PAUSE" } else { "PLAY" };
        if ctx.ui.button(&ctx.gfx, "st_play", Rect::new(rx - 250.0, cy - 22.0, 120.0, 44.0), pl, false) {
            self.pending.push(Do::TogglePlay);
        }
    }
}

/// QA (`--shot studio`): a song open in the Studio at 0:30 (`TOKI_SHOT_SONG`, `TOKI_SHOT_SEL`
/// = camera / lyrics / notes / a layer id).
pub fn debug_studio(ctx: &mut Ctx) -> Box<dyn Scene> {
    let id = std::env::var("TOKI_SHOT_SONG").unwrap_or_else(|_| "rezadead-pretend".into());
    let e = ctx.lib.find(&id).cloned().or_else(|| ctx.lib.songs.iter().find(|s| !s.protected()).cloned()).expect("songs");
    let (buf, _) = crate::audio::decode_file(&e.audio_path()).expect("decode");
    let a = crate::analysis::analyze(&buf, &|_| {});
    let song = Arc::new(LoadedSong { id: e.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(a) });
    let mut st = Studio::new(ctx, e, Difficulty::Hard, song);
    st.t = std::env::var("TOKI_SHOT_START").ok().and_then(|v| v.parse().ok()).unwrap_or(30.0);
    st.tl.t0 = st.t - 3.0;
    st.sel = match std::env::var("TOKI_SHOT_SEL").unwrap_or_default().as_str() {
        "" => Sel::None,
        "camera" => Sel::Target(Target::Camera),
        "lyrics" => Sel::Lyrics,
        "notes" => {
            let t = st.t;
            Sel::Notes(st.notes().iter().enumerate().filter(|(_, n)| n.t > t && n.t < t + 2.0).map(|(i, _)| i).collect())
        }
        id => Sel::Target(Target::Layer(id.to_string())),
    };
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

impl Scene for Studio {
    fn name(&self) -> &'static str {
        "studio"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        if let Some((_, _, t)) = &mut self.msg {
            *t -= ctx.dt;
            if *t <= 0.0 {
                self.msg = None;
            }
        }
        self.keys(ctx);
        self.poll_lyrics();
        if self.playing {
            match ctx.audio.music_time() {
                Some(mt) => self.t = mt,
                None => self.t += ctx.dt as f64,
            }
            if self.t >= self.p.duration() {
                self.stop(ctx);
            }
        }
        for d in std::mem::take(&mut self.pending) {
            match d {
                Do::Save => self.save(ctx),
                Do::TogglePlay => {
                    if self.playing {
                        self.stop(ctx);
                    } else {
                        self.play(ctx);
                    }
                }
                Do::Seek(t) => self.seek(ctx, t),
                Do::Undo => {
                    if self.p.undo() {
                        self.say("UNDO", TEXT_DIM);
                    }
                }
                Do::Redo => {
                    if self.p.redo() {
                        self.say("REDO", TEXT_DIM);
                    }
                }
                Do::Back => self.back = true,
                Do::Generate => self.generate(),
                Do::Test => return Some(self.test_play(ctx)),
                Do::Export => self.export(ctx),
            }
        }
        self.confirm = (self.confirm - ctx.dt).max(0.0);
        if std::mem::take(&mut self.back) {
            self.stop(ctx);
            if self.p.dirty() {
                // Leaving keeps the work: save first.
                self.save(ctx);
            }
            return Some(Box::new(crate::scenes::editor::EditorHub::new(ctx)));
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = crate::scenes::menu_look(ctx, 3);
        ctx.stage.draw(&ctx.gfx, &look);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (top, out, pre, ins, seq) = Self::layout(&ctx.gfx);
        self.draw_preview(ctx, pre);
        self.draw_timeline(ctx, seq);
        self.draw_outliner(ctx, out);
        self.draw_inspector(ctx, ins);
        self.draw_top(ctx, top);
        if let Some((m, c, t)) = &self.msg {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, m, pre.x + pre.w / 2.0, pre.y + 26.0, 16.0, 0.2, alpha(*c, clamp01(*t / 0.4)), Align::Center);
        }
    }
}
