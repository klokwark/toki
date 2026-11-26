//! The timeline along the bottom of the Studio. Top to bottom:
//!
//!   overview   the whole song: sections, ball density, markers, loop, the visible window
//!              (drag it to move around)
//!   ruler      bars; the upper half scrubs, the lower half drags a loop region; markers
//!   song       the waveform
//!   onsets     kick and snare hits (snap targets with the onset magnet)
//!   sections   intro / build / drop …: drag edges, double-click splits, right-click retypes
//!   balls      this difficulty (lane position up / down), every tool works here; a ghost of
//!              another difficulty on request; right-click a ball for its menu
//!   lyrics     the sung words: drag to retime
//!   animation  a group per target, a row per prop with its keys; the graph editor shows the
//!              selected prop's curve instead
//!
//! Wheel scrolls time, Ctrl + wheel zooms around the pointer, Shift + wheel scrolls the
//! animation rows. While playing, the view follows the playhead.

use std::collections::HashSet;

use super::commands::{Command, Menu};
use super::icons::{self, Icon};
use super::kit::{self, hair, HAIR, HAIR_HI, PANEL_HI};
use super::*;
use crate::show::{Part, Section};
use crate::ui::id as uid;
use toki_level::doc::{Ease, Track, Value};

pub struct View {
    /// Time at the left edge of the tracks.
    pub t0: f64,
    /// Virtual units per second.
    pub pps: f32,
    /// Animation rows' scroll.
    pub vscroll: f32,
    pub follow: bool,
    pub graph: bool,
    /// Snap to drum hits instead of the grid.
    pub snap_onsets: bool,
    /// Show another difficulty faintly in the ball track.
    pub ghost: Option<Difficulty>,
    /// Collapsed animation groups (target labels).
    collapsed: HashSet<String>,
    drag: Option<Drag>,
    /// Last press (time, position) for double-clicks.
    last_press: (f64, Vec2),
    /// Kick / snare hits (from show.json or found in the audio), computed once.
    hits: Option<Vec<(f64, f32, bool)>>,
}

impl Default for View {
    fn default() -> View {
        View { t0: -0.5, pps: 170.0, vscroll: 0.0, follow: true, graph: false, snap_onsets: false, ghost: None, collapsed: HashSet::new(), drag: None, last_press: (-10.0, Vec2::ZERO), hits: None }
    }
}

enum Drag {
    Scrub,
    Overview,
    Loop { start: f64 },
    Marker { idx: usize, grab: f64 },
    Pan { x0: f32, t0: f64 },
    Notes { start: Vec2, orig: Vec<(usize, Note)>, dup: bool },
    SlideEnd { idx: usize },
    Box { start: Vec2 },
    Erase,
    Pattern { t0: f64, x: f32 },
    Stretch { left: bool, anchor: f64, span: f64, orig: Vec<Note>, sel: Vec<usize> },
    SpeedT { idx: usize, y0: f32, v0: f32 },
    Key { target: Target, prop: String, idx: usize, grab: f64 },
    GraphKey { target: Target, prop: String, idx: usize, lo: f32, hi: f32 },
    SectionEdge { idx: usize },
    Word { idx: usize, grab: f64, len: f64 },
}

const LABEL_W: f32 = 196.0;
const OVER_H: f32 = 22.0;
const RULER_H: f32 = 28.0;
const WAVE_H: f32 = 40.0;
const HITS_H: f32 = 18.0;
const SECT_H: f32 = 24.0;
const BALLS_H: f32 = 124.0;
const WORDS_H: f32 = 24.0;
const KEY_H: f32 = 22.0;

const BALL_MENU: &str = "tl_ball_menu";

pub fn section_color(s: Section) -> Color {
    match s {
        Section::Intro => hex(0x6d6a8f),
        Section::Calm => hex(0x3db7ff),
        Section::Build => hex(0xffb23d),
        Section::Drop => hex(0xff3d84),
        Section::Groove => hex(0x8b5cff),
        Section::Break => hex(0x3dffa8),
        Section::Outro => hex(0x4a4670),
    }
}

pub fn section_name(s: Section) -> &'static str {
    match s {
        Section::Intro => t!("editor.section.intro"),
        Section::Calm => t!("editor.section.calm"),
        Section::Build => t!("editor.section.build"),
        Section::Drop => t!("editor.section.drop"),
        Section::Groove => t!("editor.section.groove"),
        Section::Break => t!("editor.section.break"),
        Section::Outro => t!("editor.section.outro"),
    }
}

pub const SECTIONS: [Section; 7] = [Section::Intro, Section::Calm, Section::Build, Section::Drop, Section::Groove, Section::Break, Section::Outro];

pub(super) fn commands() -> Vec<Command> {
    vec![
        Command::new("snap_toggle", "Snap to the grid", Menu::View, "Shift+G", |s, _| s.snap_on = !s.snap_on).icon(Icon::Magnet).sep().check(|s| s.snap_on),
        Command::new("snap_finer", "Finer snap", Menu::View, "G", |s, _| s.snap = (s.snap + 1) % SNAPS.len()),
        Command::new("snap_onsets", "Snap to drum hits", Menu::View, "Alt+G", |s, _| s.tl.snap_onsets = !s.tl.snap_onsets).check(|s| s.tl.snap_onsets),
        Command::new("zoom_in", "Zoom in", Menu::View, "=", |s, _| s.zoom_by(1.4)).icon(Icon::ZoomIn).sep(),
        Command::new("zoom_out", "Zoom out", Menu::View, "-", |s, _| s.zoom_by(1.0 / 1.4)).icon(Icon::ZoomOut),
        Command::new("fit_song", "Fit the whole song", Menu::View, "\\", |s, _| s.fit_song()).icon(Icon::Fit),
        Command::new("fit_sel", "Fit the selection", Menu::View, "F", |s, _| s.fit_selection()),
        Command::new("follow", "Follow the playhead", Menu::View, "", |s, _| s.tl.follow = !s.tl.follow).check(|s| s.tl.follow),
        Command::new("graph", "Graph editor", Menu::Animate, "Shift+E", |s, _| s.tl.graph = !s.tl.graph).icon(Icon::Graph).sep().check(|s| s.tl.graph),
    ]
}

/// An animation row: which track, and its label.
struct KeyRow {
    target: Target,
    /// None = the group's header row.
    prop: Option<String>,
    label: String,
}

impl Studio {
    fn tl_width(&self) -> f32 {
        (self.layout_width() - LABEL_W - 10.0).max(100.0)
    }

    fn layout_width(&self) -> f32 {
        self.view_w_cache
    }

    pub(super) fn zoom_by(&mut self, k: f32) {
        let w = self.tl_width();
        let mid = self.tl.t0 + (w / 2.0 / self.tl.pps) as f64;
        self.tl.pps = (self.tl.pps * k).clamp(8.0, 4000.0);
        self.tl.t0 = mid - (w / 2.0 / self.tl.pps) as f64;
        self.tl.follow = false;
    }

    pub(super) fn fit_song(&mut self) {
        let w = self.tl_width();
        self.tl.pps = (w / self.p.duration() as f32).clamp(8.0, 4000.0);
        self.tl.t0 = 0.0;
    }

    pub(super) fn fit_selection(&mut self) {
        let sel = self.sel_notes();
        let (Some(&a), Some(&b)) = (sel.first(), sel.last()) else {
            self.say(t!("editor.toast.select_balls_first"), AMBER);
            return;
        };
        let (t0, t1) = (self.notes()[a].t, self.notes()[b].end());
        let span = (t1 - t0).max(self.p.beat_len() * 2.0) * 1.2;
        let w = self.tl_width();
        self.tl.pps = (w / span as f32).clamp(8.0, 4000.0);
        self.tl.t0 = t0 - span * 0.08;
        self.tl.follow = false;
    }

    /// Kick / snare hits for the onsets track and the onset magnet.
    pub(super) fn drum_hits(&mut self) -> &[(f64, f32, bool)] {
        if self.tl.hits.is_none() {
            let show = &self.p.level.show;
            let a = &self.p.song.analysis;
            let kicks = if show.kicks.is_empty() { crate::scenes::datalevel::onset_peaks(&a.low, a.fps, a.t0, 0.55, 0.12) } else { show.kicks.clone() };
            let snares = if show.snares.is_empty() { crate::scenes::datalevel::onset_peaks(&a.mid, a.fps, a.t0, 0.6, 0.12) } else { show.snares.clone() };
            let mut v: Vec<(f64, f32, bool)> = kicks.into_iter().map(|(t, s)| (t, s, true)).chain(snares.into_iter().map(|(t, s)| (t, s, false))).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            self.tl.hits = Some(v);
        }
        self.tl.hits.as_deref().unwrap_or(&[])
    }

    /// Snaps a time the way the timeline does: to a drum hit when the onset magnet is on and
    /// one is close, else to the grid.
    fn snap_t(&mut self, t: f64) -> f64 {
        if self.tl.snap_onsets {
            let near = self.drum_hits().iter().map(|h| h.0).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()));
            if let Some(h) = near.filter(|h| (h - t).abs() < 0.08) {
                return h;
            }
        }
        if self.snap_on {
            self.p.snap(t, self.snap_div())
        } else {
            t
        }
    }

    /// The animation rows: per target a header, then its animated props (all props when the
    /// target is selected), unless collapsed.
    fn key_rows(&self) -> Vec<KeyRow> {
        let mut rows = Vec::new();
        let sel_target = match &self.sel {
            Sel::Target(t) | Sel::Key { target: t, .. } => Some(t.clone()),
            _ => None,
        };
        let mut targets: Vec<Target> = vec![Target::Camera, Target::Lane, Target::Stage, Target::Post];
        targets.extend(self.p.level.doc.layers.iter().rev().map(|l| Target::Layer(l.id.clone())));
        for t in targets {
            let all = sel_target.as_ref() == Some(&t);
            let props = panels::props(&self.p, &t);
            let names: Vec<&str> = panels::specs_for(&self.p, &t).iter().map(|s| s.0).filter(|n| all || props.and_then(|p| p.get(*n)).is_some_and(|tr| !tr.keys.is_empty())).collect();
            if names.is_empty() {
                continue;
            }
            let label = t.label(&self.p);
            let collapsed = self.tl.collapsed.contains(&label) && !all;
            rows.push(KeyRow { target: t.clone(), prop: None, label: label.clone() });
            if !collapsed {
                for n in names {
                    rows.push(KeyRow { target: t.clone(), prop: Some(n.to_string()), label: panels::prop_label(n) });
                }
            }
        }
        rows
    }

    pub(super) fn draw_timeline(&mut self, ctx: &mut Ctx, r: Rect) {
        self.view_w_cache = r.w;
        let acc = ctx.stage.accent;
        draw_rectangle(r.x, r.y, r.w, r.h, hex(0x1a1d20));
        draw_rectangle(r.x, r.y, r.w, 1.0, HAIR_HI);
        let x0 = r.x + LABEL_W;
        let x1 = r.x + r.w - 10.0;
        let width = x1 - x0;
        let m = ctx.ui.mouse;
        let over = r.contains(m);
        let dur = self.p.duration();
        // Menu picks from last frame.
        if let Some(i) = self.kit.menu_pick(uid(BALL_MENU)) {
            self.ball_menu_action(ctx, i);
        }
        self.key_menu_poll();

        // ---- view: wheel scrolls / zooms, follow while playing
        if over && ctx.ui.wheel != 0.0 && m.x > x0 {
            if kit::ctrl() {
                let tm = self.tl.t0 + ((m.x - x0) / self.tl.pps) as f64;
                self.tl.pps = (self.tl.pps * 1.15f32.powf(ctx.ui.wheel)).clamp(8.0, 4000.0);
                self.tl.t0 = tm - ((m.x - x0) / self.tl.pps) as f64;
            } else if kit::shift() {
                self.tl.vscroll = (self.tl.vscroll - ctx.ui.wheel * 40.0).max(0.0);
            } else {
                self.tl.t0 -= (ctx.ui.wheel * 90.0 / self.tl.pps) as f64;
                self.tl.follow = false;
            }
        }
        let span = (width / self.tl.pps) as f64;
        if self.playing && (self.tl.follow || self.t > self.tl.t0 + span || self.t < self.tl.t0) && (self.t > self.tl.t0 + span * 0.85 || self.t < self.tl.t0) {
            self.tl.t0 = self.t - span * 0.15;
        }
        self.tl.t0 = self.tl.t0.clamp(-span * 0.5, (dur - span * 0.5).max(0.0));
        let t0 = self.tl.t0;
        let pps = self.tl.pps;
        let tx = move |t: f64| x0 + ((t - t0) as f32) * pps;
        let xt = move |x: f32| t0 + ((x - x0) / pps) as f64;

        // ---- rows
        let mut y = r.y + 6.0;
        let overview = Rect::new(x0, y, width, OVER_H);
        y += OVER_H + 4.0;
        let ruler = Rect::new(x0, y, width, RULER_H);
        y += RULER_H;
        let wave = Rect::new(x0, y, width, WAVE_H);
        y += WAVE_H + 2.0;
        let hits_r = Rect::new(x0, y, width, HITS_H);
        y += HITS_H + 2.0;
        let sect = Rect::new(x0, y, width, SECT_H);
        y += SECT_H + 3.0;
        let balls = Rect::new(x0, y, width, BALLS_H);
        y += BALLS_H + 3.0;
        let words = Rect::new(x0, y, width, WORDS_H);
        y += WORDS_H + 6.0;
        let anim = Rect::new(x0, y, width, r.y + r.h - y - 4.0);

        // Track backgrounds (alternating).
        for (i, tr) in [wave, hits_r, sect, balls, words].iter().enumerate() {
            draw_rectangle(r.x, tr.y, r.w, tr.h, if i % 2 == 0 { hex(0x1e2124) } else { hex(0x1b1e21) });
        }
        draw_rectangle(r.x, anim.y - 3.0, r.w, anim.h + 3.0, hex(0x191c1f));

        // Grid: beats faint, bars brighter.
        let beat = self.p.beat_len();
        let beat_px = beat as f32 * pps;
        let every = if beat_px < 5.0 { 16 } else if beat_px < 12.0 { 4 } else { 1 };
        let sub = if beat_px > 90.0 { self.snap_div().min(16) as i64 } else { 1 };
        let off = self.p.level.offset;
        let first = ((t0 - off) / beat).floor() as i64;
        let last = ((xt(x1) - off) / beat).ceil() as i64;
        for b in first..=last {
            for s in 0..sub {
                let bt = off + (b as f64 + s as f64 / sub as f64) * beat;
                let bx = tx(bt);
                if bx < x0 || bx > x1 {
                    continue;
                }
                if s > 0 {
                    draw_rectangle(bx, wave.y, 1.0, words.y + words.h - wave.y, alpha(WHITE, 0.02));
                    continue;
                }
                if b % every != 0 {
                    continue;
                }
                let bar = b.rem_euclid(4) == 0;
                draw_rectangle(bx, ruler.y + if bar { 8.0 } else { 18.0 }, 1.0, if bar { 20.0 } else { 10.0 }, alpha(WHITE, if bar { 0.45 } else { 0.2 }));
                draw_rectangle(bx, wave.y, 1.0, r.y + r.h - wave.y, alpha(WHITE, if bar { 0.07 } else { 0.03 }));
                if bar && (beat_px * 4.0 > 28.0 || b.div_euclid(4) % 4 == 0) {
                    draw::text_t(&ctx.gfx, F::Mono, &format!("{}", b.div_euclid(4) + 1), bx + 4.0, ruler.y + 9.0, 12.0, 0.0, TEXT_DIM, Align::Left);
                }
            }
        }

        // ---- overview
        draw_rectangle(overview.x, overview.y, overview.w, overview.h, kit::FIELD);
        let ox = |t: f64| overview.x + (t / dur) as f32 * overview.w;
        for part in &self.p.level.show.parts {
            draw_rectangle(ox(part.t), overview.y, (ox(part.end) - ox(part.t) - 1.0).max(1.0), overview.h, alpha(section_color(part.section), 0.3));
        }
        // Ball density per pixel column.
        let n_cols = (overview.w / 3.0) as usize;
        let mut dens = vec![0u32; n_cols.max(1)];
        for n in self.notes() {
            let c = ((n.t / dur) * n_cols as f64) as usize;
            if let Some(d) = dens.get_mut(c.min(n_cols.saturating_sub(1))) {
                *d += 1;
            }
        }
        let maxd = dens.iter().copied().max().unwrap_or(1).max(1) as f32;
        for (i, d) in dens.iter().enumerate() {
            if *d > 0 {
                let h = (*d as f32 / maxd) * (overview.h - 4.0);
                draw_rectangle(overview.x + i as f32 * 3.0, overview.y + overview.h - 2.0 - h, 2.0, h, alpha(self.diff.color(), 0.75));
            }
        }
        for mk in &self.markers {
            draw_rectangle(ox(mk.t), overview.y, 1.0, overview.h, AMBER);
        }
        if self.loop_out > self.loop_in {
            draw_rectangle(ox(self.loop_in), overview.y, ox(self.loop_out) - ox(self.loop_in), 3.0, alpha(acc, 0.9));
        }
        let win = Rect::new(ox(t0.max(0.0)), overview.y, ((span / dur) as f32 * overview.w).max(4.0), overview.h);
        draw_rectangle(win.x, win.y, win.w, win.h, alpha(WHITE, 0.07));
        hair(win, alpha(WHITE, 0.55));
        draw_rectangle(ox(self.t), overview.y - 2.0, 2.0, overview.h + 4.0, WHITE);

        // ---- waveform
        // One column per physical pixel, drawn as one smooth filled band.
        let mid = wave.y + wave.h / 2.0;
        let step = (1.0 / ctx.gfx.scale).max(0.25);
        let cols = (wave.w / step).ceil() as usize + 1;
        let (mut top, mut bot, mut cs) = (Vec::with_capacity(cols), Vec::with_capacity(cols), Vec::with_capacity(cols));
        for i in 0..cols {
            let x = (wave.x + i as f32 * step).min(wave.x + wave.w);
            let a = xt(x - step * 0.5).max(0.0);
            let b = xt(x + step * 0.5).max(0.0);
            let h = (self.p.song.analysis.peak_range(a, b) * (wave.h / 2.0 - 2.0)).max(step * 0.5);
            top.push(vec2(x, mid - h));
            bot.push(vec2(x, mid + h));
            cs.push(alpha(acc, if a < self.t { 0.75 } else { 0.45 }));
        }
        draw::band(&top, &bot, &cs);

        // ---- onsets
        let hits: Vec<(f64, f32, bool)> = {
            let tmin = t0 - 0.1;
            let tmax = xt(x1) + 0.1;
            self.drum_hits().iter().copied().filter(|h| h.0 >= tmin && h.0 <= tmax).collect()
        };
        for (t, s, kick) in &hits {
            let hx = tx(*t);
            let h = (hits_r.h - 4.0) * (0.35 + 0.65 * s.clamp(0.0, 1.0)) * if *kick { 1.0 } else { 0.6 };
            draw_rectangle(hx - 0.5, hits_r.y + hits_r.h - 2.0 - h, if *kick { 2.0 } else { 1.0 }, h, alpha(if *kick { CORAL } else { CYAN }, 0.7));
        }

        // ---- sections
        for (i, part) in self.p.level.show.parts.iter().enumerate() {
            let (a, b) = (tx(part.t).max(x0), tx(part.end).min(x1));
            if b <= a {
                continue;
            }
            let col = section_color(part.section);
            let selected = self.sel == Sel::Section(i);
            draw_rectangle(a, sect.y + 2.0, b - a - 1.0, sect.h - 4.0, alpha(col, if selected { 0.6 } else { 0.28 }));
            draw_rectangle(a, sect.y + 2.0, 2.0, sect.h - 4.0, col);
            if b - a > 46.0 {
                draw::text_t(&ctx.gfx, F::UiBold, section_name(part.section), a + 8.0, sect.y + sect.h / 2.0 + 1.0, 11.0, 0.2, WHITE, Align::Left);
            }
        }

        // ---- balls
        let ny = |x: f32| balls.y + balls.h / 2.0 - x * (balls.h / 2.0 - 14.0);
        for lx in [-1.0f32, 0.0, 1.0] {
            draw_rectangle(balls.x, ny(lx), balls.w, 1.0, alpha(WHITE, if lx == 0.0 { 0.08 } else { 0.04 }));
        }
        if let Some(gd) = self.tl.ghost.filter(|d| *d != self.diff) {
            for n in self.p.level.notes[gd.index()].iter() {
                let p = vec2(tx(n.t), ny(n.x));
                if p.x > x0 - 10.0 && p.x < x1 + 10.0 {
                    draw::aa_ring(p, 7.0, 1.5, alpha(gd.color(), 0.4));
                }
            }
        }
        let sel = self.sel_notes();
        let notes = self.notes().clone();
        let start = notes.partition_point(|n| n.end() < t0 - 0.5);
        // Selection span (Stretch tool handles).
        let span_sel = match (sel.first(), sel.last()) {
            (Some(&a), Some(&b)) if sel.len() > 1 && b < notes.len() => Some((notes[a].t, notes[sel.iter().map(|&i| i).max_by(|i, j| notes[*i].end().total_cmp(&notes[*j].end())).unwrap_or(b)].end())),
            _ => None,
        };
        if let (Some((sa, sb)), Tool::Stretch) = (span_sel, self.tool) {
            let (xa, xb) = (tx(sa), tx(sb));
            draw_rectangle(xa, balls.y, xb - xa, balls.h, alpha(acc, 0.08));
            for xe in [xa, xb] {
                draw_rectangle(xe - 2.0, balls.y, 4.0, balls.h, alpha(acc, 0.9));
                draw_rectangle(xe - 5.0, balls.y + balls.h / 2.0 - 12.0, 10.0, 24.0, acc);
            }
        }
        self.kit.anchor("tlballs", balls);
        let mut next_set = false;
        for (i, n) in notes.iter().enumerate().skip(start) {
            if n.t > xt(x1) + 0.5 {
                break;
            }
            let p = vec2(tx(n.t), ny(n.x));
            if !next_set && n.t > self.t + 0.6 && p.x > x0 && p.x < x1 {
                next_set = true;
                self.kit.anchor("tlball:next", Rect::new(p.x - 8.0, p.y - 8.0, 16.0, 16.0));
            }
            let col = kind_color(n.kind);
            let on = sel.binary_search(&i).is_ok();
            if let (Some(et), Some(ex)) = (n.end_t, n.end_x) {
                let q = vec2(tx(et), ny(ex));
                let steps = 12;
                let pts: Vec<Vec2> = (0..=steps).map(|k| {
                    let tt = n.t + (et - n.t) * k as f64 / steps as f64;
                    vec2(tx(tt), ny(n.slide_x(tt)))
                }).collect();
                draw::aa_outline(&pts, 7.0, alpha(col, if on { 0.7 } else { 0.4 }), false);
                draw::aa_disc(q, 5.0, alpha(col, 0.95));
            }
            if p.x < x0 - 14.0 || p.x > x1 + 14.0 {
                continue;
            }
            let size = if n.kind == NoteKind::Chain { 13.0 } else { 19.0 };
            draw_ball(&ctx.gfx, n.kind, p, size, 1.0);
            if on {
                draw::aa_ring(p, size * 0.72, 2.0, WHITE);
            }
            // Badges: a custom path, a custom speed.
            if n.from.is_some() || n.curve.is_some() || n.swing.is_some() || n.bank.is_some() || n.arc.is_some() {
                icons::draw(Icon::Path, p + vec2(10.0, -11.0), 10.0, CYAN);
            }
            if let Some(s) = n.speed {
                draw::text_t(&ctx.gfx, F::Mono, &format!("{s:.1}"), p.x + 10.0, p.y + 11.0, 9.0, 0.0, AMBER, Align::Left);
            }
        }

        // ---- lyrics
        for (i, w) in self.p.level.words.iter().enumerate() {
            let (a, b) = (tx(w.t), tx(w.e.max(w.t + 0.05)));
            if b < x0 || a > x1 {
                continue;
            }
            let selected = self.sel == Sel::Word(i);
            let col = if w.b { IRIS } else { CYAN };
            let a2 = a.max(x0);
            draw_rectangle(a2, words.y + 3.0, (b - a2).max(2.0), words.h - 6.0, alpha(col, if selected { 0.7 } else { 0.25 }));
            if b - a > 22.0 {
                let txt = draw::fit(&ctx.gfx, F::UiSemi, &w.w, 12.0, 0.0, b - a2 - 6.0);
                draw::text_t(&ctx.gfx, F::UiSemi, &txt, a2 + 4.0, words.y + words.h / 2.0 + 1.0, 12.0, 0.0, WHITE, Align::Left);
            }
        }

        // ---- animation rows or graph
        let rows = self.key_rows();
        if self.tl.graph {
            self.draw_graph(ctx, anim, tx, xt);
        } else {
            let max_scroll = (rows.len() as f32 * KEY_H - anim.h).max(0.0);
            self.tl.vscroll = self.tl.vscroll.min(max_scroll);
            for (i, kr) in rows.iter().enumerate() {
                let rr = Rect::new(anim.x, anim.y + i as f32 * KEY_H - self.tl.vscroll, anim.w, KEY_H - 2.0);
                if rr.y < anim.y - 1.0 || rr.y + rr.h > anim.y + anim.h + 1.0 {
                    continue;
                }
                let selected_target = matches!(&self.sel, Sel::Target(t) | Sel::Key { target: t, .. } if *t == kr.target);
                if kr.prop.is_none() {
                    draw_rectangle(r.x, rr.y, r.w, rr.h, alpha(if selected_target { alpha(acc, 0.18) } else { PANEL_HI }, 0.8));
                    continue;
                }
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, alpha(BG0, 0.5));
                let prop = kr.prop.as_deref().unwrap_or("");
                if let Some(tr) = panels::props(&self.p, &kr.target).and_then(|p| p.get(prop)) {
                    for (k, key) in tr.keys.iter().enumerate() {
                        let kx = tx(key.t);
                        if let Some(next) = tr.keys.get(k + 1) {
                            let nx = tx(next.t);
                            if nx > x0 && kx < x1 {
                                // The ease's shape between the keys.
                                let cr = Rect::new(kx.max(x0), rr.y + 3.0, (nx.min(x1) - kx.max(x0)).max(0.0), rr.h - 6.0);
                                if nx - kx > 16.0 {
                                    let full = Rect::new(kx, rr.y + 3.0, nx - kx, rr.h - 6.0);
                                    draw_rectangle(cr.x, cr.y, cr.w, cr.h, alpha(acc, 0.08));
                                    let up = matches!((key.v, next.v), (Value::F(a), Value::F(b)) if b >= a);
                                    let pts: Vec<Vec2> = (0..=16)
                                        .filter_map(|j| {
                                            let u = j as f32 / 16.0;
                                            let x = full.x + u * full.w;
                                            (x >= x0 && x <= x1).then(|| vec2(x, if up { full.y + full.h - key.ease.apply(u) * full.h } else { full.y + key.ease.apply(u) * full.h }))
                                        })
                                        .collect();
                                    if pts.len() > 1 {
                                        draw::aa_outline(&pts, 1.2, alpha(acc, 0.55), false);
                                    }
                                }
                            }
                        }
                        if kx < x0 - 8.0 || kx > x1 + 8.0 {
                            continue;
                        }
                        let on = matches!(&self.sel, Sel::Key { target, prop: p, idx } if *target == kr.target && p == prop && *idx == k);
                        draw::aa_diamond(vec2(kx, rr.y + rr.h / 2.0), if on { 7.5 } else { 6.0 }, if on { WHITE } else { acc });
                    }
                }
            }
            if rows.is_empty() {
                draw::text_t(&ctx.gfx, F::Ui, t!("editor.tl.no_animation"), anim.x + 10.0, anim.y + 16.0, 13.0, 0.0, TEXT_FAINT, Align::Left);
            }
        }

        // Loop region and markers over the tracks.
        if self.loop_out > self.loop_in {
            let (a, b) = (tx(self.loop_in).max(x0), tx(self.loop_out).min(x1));
            if b > a {
                draw_rectangle(a, ruler.y + RULER_H * 0.55, b - a, RULER_H * 0.45, alpha(acc, if self.looping { 0.55 } else { 0.22 }));
                draw_rectangle(a, wave.y, b - a, r.y + r.h - wave.y, alpha(acc, if self.looping { 0.05 } else { 0.02 }));
            }
        }
        for (i, mk) in self.markers.iter().enumerate() {
            let mx = tx(mk.t);
            if mx < x0 || mx > x1 {
                continue;
            }
            let on = self.sel == Sel::Marker(i);
            draw_rectangle(mx, ruler.y, 1.0, r.y + r.h - ruler.y, alpha(AMBER, if on { 0.6 } else { 0.25 }));
            draw::aa_poly(&[vec2(mx, ruler.y), vec2(mx + 10.0, ruler.y), vec2(mx + 7.0, ruler.y + 5.0), vec2(mx + 10.0, ruler.y + 10.0), vec2(mx, ruler.y + 10.0)], AMBER);
            let name = draw::fit(&ctx.gfx, F::UiSemi, &mk.name, 11.0, 0.0, 140.0);
            draw::text_t(&ctx.gfx, F::UiSemi, &name, mx + 13.0, ruler.y + 5.0, 11.0, 0.0, AMBER, Align::Left);
        }

        // Playhead.
        let phx = tx(self.t);
        if phx >= x0 && phx <= x1 {
            draw_rectangle(phx - 1.0, ruler.y, 2.0, r.y + r.h - ruler.y, alpha(WHITE, 0.9));
            draw::aa_poly(&[vec2(phx - 7.0, ruler.y + RULER_H - 10.0), vec2(phx + 7.0, ruler.y + RULER_H - 10.0), vec2(phx, ruler.y + RULER_H)], WHITE);
        }

        // ---- label column (drawn last: masks anything that scrolled under it)
        let g = &ctx.gfx;
        draw_rectangle(r.x, r.y + 1.0, LABEL_W, r.h - 1.0, hex(0x25292d));
        draw_rectangle(r.x + LABEL_W - 1.0, r.y, 1.0, r.h, HAIR);
        let label = |text: &str, row: Rect, col: Color, icon: Icon| {
            icons::draw(icon, vec2(r.x + 18.0, row.y + row.h / 2.0), 13.0, col);
            draw::text_t(g, F::UiBold, text, r.x + 32.0, row.y + row.h / 2.0 + 1.0, 11.0, 0.2, col, Align::Left);
        };
        label(t!("editor.tl.song"), wave, TEXT_DIM, Icon::Wave);
        label(t!("editor.tl.drums"), hits_r, TEXT_DIM, Icon::Metronome);
        label(t!("editor.tl.sections"), sect, TEXT_DIM, Icon::Section);
        label(&format!("{}  {}", self.diff.name(), notes.len()), Rect::new(balls.x, balls.y, balls.w, 30.0), self.diff.color(), Icon::Ball);
        label(t!("editor.tl.lyrics"), words, TEXT_DIM, Icon::Mic);
        draw::text_t(g, F::Mono, &format!("{}", fmt_clock(self.t)), r.x + 14.0, ruler.y + RULER_H / 2.0 + 1.0, 17.0, 0.0, WHITE, Align::Left);
        // Animation row labels.
        if !self.tl.graph {
            for (i, kr) in rows.iter().enumerate() {
                let rr = Rect::new(r.x, anim.y + i as f32 * KEY_H - self.tl.vscroll, LABEL_W, KEY_H - 2.0);
                if rr.y < anim.y - 1.0 || rr.y + rr.h > anim.y + anim.h + 1.0 {
                    continue;
                }
                let selected_target = matches!(&self.sel, Sel::Target(t) | Sel::Key { target: t, .. } if *t == kr.target);
                if kr.prop.is_none() {
                    let collapsed = self.tl.collapsed.contains(&kr.label);
                    icons::draw(if collapsed { Icon::Right } else { Icon::Down }, vec2(r.x + 14.0, rr.y + rr.h / 2.0), 11.0, TEXT_DIM);
                    let t = draw::fit(g, F::UiBold, &kr.label, 11.0, 0.18, LABEL_W - 40.0);
                    draw::text_t(g, F::UiBold, &t, r.x + 26.0, rr.y + rr.h / 2.0 + 1.0, 11.0, 0.18, if selected_target { WHITE } else { TEXT }, Align::Left);
                } else {
                    let t = draw::fit(g, F::Ui, &kr.label, 12.0, 0.0, LABEL_W - 44.0);
                    draw::text_t(g, F::Ui, &t, r.x + 36.0, rr.y + rr.h / 2.0 + 1.0, 12.0, 0.0, if selected_target { TEXT } else { TEXT_DIM }, Align::Left);
                }
            }
        }
        // Header controls (left of the overview).
        let hb = 22.0;
        let mut hx = r.x + 8.0;
        let hy = overview.y;
        for (key, icon, tip, keys, on, id) in [
            ("tl_fit", Icon::Fit, t!("editor.cmd.fit_song"), "\\", false, "fit_song"),
            ("tl_zout", Icon::ZoomOut, t!("editor.cmd.zoom_out"), "-", false, "zoom_out"),
            ("tl_zin", Icon::ZoomIn, t!("editor.cmd.zoom_in"), "=", false, "zoom_in"),
            ("tl_follow", Icon::Play, t!("editor.cmd.follow"), "", self.tl.follow, "follow"),
            ("tl_onsets", Icon::Magnet, t!("editor.cmd.snap_onsets"), "Alt+G", self.tl.snap_onsets, "snap_onsets"),
            ("tl_graph", Icon::Graph, t!("editor.cmd.graph"), "Shift+E", self.tl.graph, "graph"),
        ] {
            if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, key, Rect::new(hx, hy, hb, hb), icon, tip, keys, on, true) {
                self.pending.push(Do::Cmd(id));
            }
            hx += hb + 6.0;
        }
        // Ghost difficulty picker in the ball track's header.
        let gr = Rect::new(r.x + 12.0, balls.y + balls.h - 30.0, LABEL_W - 24.0, 24.0);
        let mut gopts = vec![t!("editor.tl.no_ghost").to_string()];
        gopts.extend(Difficulty::WITH_ULTRA.iter().map(|d| t!("editor.tl.ghost", diff = d.name())));
        let gnames: Vec<&str> = gopts.iter().map(|s| s.as_str()).collect();
        let mut gi = self.tl.ghost.map(|d| d.index() + 1).unwrap_or(0);
        if self.kit.dropdown(&mut ctx.ui, &ctx.gfx, "tl_ghost", gr, "", &gnames, &mut gi) {
            self.tl.ghost = if gi == 0 { None } else { Some(Difficulty::WITH_ULTRA[gi - 1]) };
        }

        // ---- input
        self.kit.anchor("tl_ruler", ruler);
        self.kit.anchor("tl_words", words);
        self.timeline_input(ctx, TlRects { r, x0, x1, overview, ruler, sect, balls, words, anim }, &rows, &notes, start, span_sel);
    }

    fn timeline_input(&mut self, ctx: &mut Ctx, rc: TlRects, rows: &[KeyRow], notes: &[Note], start: usize, span_sel: Option<(f64, f64)>) {
        let TlRects { r, x0, x1, overview, ruler, sect, balls, words, anim } = rc;
        let (t0, pps) = (self.tl.t0, self.tl.pps);
        let tx = move |t: f64| x0 + ((t - t0) as f32) * pps;
        let xt = move |x: f32| t0 + ((x - x0) / pps) as f64;
        let ny = |x: f32| balls.y + balls.h / 2.0 - x * (balls.h / 2.0 - 14.0);
        let yx = |y: f32| ((balls.y + balls.h / 2.0 - y) / (balls.h / 2.0 - 14.0)).clamp(-1.0, 1.0);
        let m = ctx.ui.mouse;
        let dur = self.p.duration();
        let pressed = ctx.ui.pressed && !ctx.ui.consumed && r.contains(m);
        let rpressed = ctx.ui.rpressed && r.contains(m);
        let now = ctx.time as f64;
        let double = pressed && now - self.tl.last_press.0 < 0.35 && (m - self.tl.last_press.1).length() < 8.0;
        if pressed {
            self.tl.last_press = (now, m);
        }
        let shift = kit::shift();
        let hit_ball = |p: Vec2| notes.iter().enumerate().skip(start).take_while(|(_, n)| n.t < xt(x1) + 1.0).filter(|(_, n)| (vec2(tx(n.t), ny(n.x)) - p).length() < 11.0).map(|(i, _)| i).last();

        // Overview: jump / drag the window.
        if pressed && overview.contains(m) {
            ctx.ui.consumed = true;
            self.tl.drag = Some(Drag::Overview);
        }
        // Ruler: upper half scrubs (markers drag), lower half sets the loop.
        if pressed && ruler.contains(m) {
            ctx.ui.consumed = true;
            if let Some(i) = self.markers.iter().position(|mk| m.x >= tx(mk.t) - 3.0 && m.x <= tx(mk.t) + 12.0 && m.y < ruler.y + 12.0) {
                self.sel = Sel::Marker(i);
                self.right_tab = 0;
                self.tl.drag = Some(Drag::Marker { idx: i, grab: xt(m.x) - self.markers[i].t });
            } else if m.y > ruler.y + RULER_H * 0.55 {
                let at = self.snap_t(xt(m.x)).clamp(0.0, dur);
                self.loop_in = at;
                self.loop_out = at;
                self.tl.drag = Some(Drag::Loop { start: at });
            } else {
                if self.playing {
                    self.pending.push(Do::Cmd("play"));
                }
                self.tl.drag = Some(Drag::Scrub);
            }
        }
        // Sections.
        if pressed && sect.contains(m) {
            ctx.ui.consumed = true;
            let t = xt(m.x);
            let edge = self.p.level.show.parts.iter().enumerate().skip(1).find(|(_, p)| (tx(p.t) - m.x).abs() < 6.0).map(|(i, _)| i);
            if let Some(i) = edge {
                self.p.checkpoint_named(t!("editor.hist.section_edge"));
                self.tl.drag = Some(Drag::SectionEdge { idx: i });
            } else if let Some(i) = self.p.level.show.parts.iter().position(|p| t >= p.t && t < p.end) {
                if double {
                    self.p.checkpoint_named(t!("editor.hist.split_section"));
                    let at = self.p.snap(t, 1);
                    let part = self.p.level.show.parts[i].clone();
                    if at > part.t + 0.1 && at < part.end - 0.1 {
                        self.p.level.show.parts[i].end = at;
                        self.p.level.show.parts.insert(i + 1, Part { t: at, end: part.end, section: part.section });
                    }
                }
                self.sel = Sel::Section(i);
                self.right_tab = 0;
            }
        }
        if rpressed && sect.contains(m) {
            let t = xt(m.x);
            if let Some(i) = self.p.level.show.parts.iter().position(|p| t >= p.t && t < p.end) {
                self.p.checkpoint_named(t!("editor.hist.section_type"));
                let cur = self.p.level.show.parts[i].section;
                let k = SECTIONS.iter().position(|s| *s == cur).unwrap_or(0);
                self.p.level.show.parts[i].section = SECTIONS[(k + 1) % SECTIONS.len()];
                self.sel = Sel::Section(i);
            }
        }
        // Balls.
        if rpressed && balls.contains(m) {
            if let Some(i) = hit_ball(m) {
                if self.sel_notes().binary_search(&i).is_err() {
                    self.sel = Sel::Notes(vec![i]);
                }
                self.open_ball_menu(m);
            }
        }
        if pressed && balls.contains(m) && m.x > x0 {
            ctx.ui.consumed = true;
            let hit = hit_ball(m);
            let end_hit = notes.iter().enumerate().skip(start).find(|(_, n)| n.end_t.is_some() && (vec2(tx(n.end_t.unwrap_or(0.0)), ny(n.end_x.unwrap_or(0.0))) - m).length() < 8.0).map(|(i, _)| i);
            match self.tool {
                Tool::Hand => self.tl.drag = Some(Drag::Pan { x0: m.x, t0: self.tl.t0 }),
                Tool::Erase => {
                    self.p.checkpoint_named(t!("editor.hist.erase_balls"));
                    self.tl.drag = Some(Drag::Erase);
                }
                Tool::Knife => {
                    let t = self.snap_t(xt(m.x));
                    let slide = notes.iter().position(|n| n.end_t.is_some_and(|e| t > n.t + 0.02 && t < e - 0.02) && (ny(n.slide_x(t)) - m.y).abs() < 16.0);
                    if let Some(i) = slide {
                        self.p.checkpoint_named(t!("editor.hist.cut_slide"));
                        let n = self.notes()[i];
                        let xm = n.slide_x(t);
                        let mut b = n;
                        b.t = t;
                        b.x = xm;
                        self.notes_mut()[i].end_t = Some(t);
                        self.notes_mut()[i].end_x = Some(xm);
                        self.notes_mut().push(b);
                        self.sort_notes();
                        self.say(t!("editor.toast.cut_slide"), TEXT_DIM);
                    } else {
                        self.say(t!("editor.toast.click_slide"), AMBER);
                    }
                }
                Tool::Pattern => {
                    let t = self.snap_t(xt(m.x));
                    self.tl.drag = Some(Drag::Pattern { t0: t, x: yx(m.y) });
                }
                Tool::Stretch => {
                    if let Some((sa, sb)) = span_sel.filter(|(sa, sb)| (tx(*sa) - m.x).abs() < 8.0 || (tx(*sb) - m.x).abs() < 8.0) {
                        let left = (tx(sa) - m.x).abs() < (tx(sb) - m.x).abs();
                        self.p.checkpoint_named(t!("editor.hist.stretch"));
                        let sel = self.sel_notes();
                        self.tl.drag = Some(Drag::Stretch { left, anchor: if left { sb } else { sa }, span: sb - sa, orig: self.notes().clone(), sel });
                    } else {
                        self.tl.drag = Some(Drag::Box { start: m });
                    }
                }
                Tool::Speed => {
                    if let Some(i) = hit {
                        self.sel = Sel::Notes(vec![i]);
                        self.p.checkpoint_named(t!("editor.hist.ball_speed"));
                        let v0 = self.notes()[i].speed.unwrap_or(1.0);
                        self.tl.drag = Some(Drag::SpeedT { idx: i, y0: m.y, v0 });
                    }
                }
                Tool::Draw if hit.is_none() && end_hit.is_none() => {
                    let t = self.snap_t(xt(m.x));
                    let x = (yx(m.y) * 20.0).round() / 20.0;
                    let kind = KINDS[self.kind];
                    self.p.checkpoint_named(t!("editor.hist.place_ball"));
                    let mut n = Note::new(t, x, kind);
                    if kind == NoteKind::Slide {
                        n.end_t = Some(t);
                        n.end_x = Some(x);
                    }
                    self.notes_mut().push(n);
                    self.sel = Sel::Notes(Vec::new());
                    self.notes_mut().sort_by(|a, b| a.t.total_cmp(&b.t));
                    let idx = self.notes().iter().position(|q| *q == n).unwrap_or(0);
                    self.sel = Sel::Notes(vec![idx]);
                    self.right_tab = 0;
                    if kind == NoteKind::Slide {
                        self.tl.drag = Some(Drag::SlideEnd { idx });
                    }
                    ctx.ui.sounds.push(Sfx::UiToggle);
                }
                _ => {
                    if let Some(i) = end_hit.filter(|_| hit.is_none()) {
                        self.p.checkpoint_named(t!("editor.hist.slide_end"));
                        self.tl.drag = Some(Drag::SlideEnd { idx: i });
                    } else if let Some(i) = hit {
                        let mut v = self.sel_notes();
                        if shift {
                            match v.binary_search(&i) {
                                Ok(k) => {
                                    v.remove(k);
                                }
                                Err(k) => v.insert(k, i),
                            }
                            self.sel = Sel::Notes(v);
                        } else {
                            if v.binary_search(&i).is_err() {
                                v = vec![i];
                            }
                            self.sel = Sel::Notes(v.clone());
                            self.right_tab = 0;
                            let dup = kit::ctrl();
                            self.p.checkpoint_named(if dup { t!("editor.hist.duplicate_balls") } else { t!("editor.hist.move_balls") });
                            let orig = v.iter().filter_map(|&j| self.notes().get(j).map(|n| (j, *n))).collect();
                            self.tl.drag = Some(Drag::Notes { start: m, orig, dup });
                        }
                    } else {
                        if !shift && matches!(self.sel, Sel::Notes(_)) {
                            self.sel = Sel::None;
                        }
                        self.tl.drag = Some(Drag::Box { start: m });
                    }
                }
            }
        }
        // Lyrics.
        if pressed && words.contains(m) {
            ctx.ui.consumed = true;
            let t = xt(m.x);
            if let Some(i) = self.p.level.words.iter().position(|w| t >= w.t && t <= w.e.max(w.t + 0.05)) {
                self.sel = Sel::Word(i);
                self.right_tab = 0;
                self.p.checkpoint_named(t!("editor.hist.move_word"));
                let w = &self.p.level.words[i];
                self.tl.drag = Some(Drag::Word { idx: i, grab: t - w.t, len: w.e - w.t });
            }
        }
        // Animation rows.
        if !self.tl.graph && (pressed || rpressed) && m.y >= anim.y && m.y < anim.y + anim.h && m.x > r.x && m.x < x1 {
            let i = ((m.y - anim.y + self.tl.vscroll) / KEY_H) as usize;
            if let Some(kr) = rows.get(i) {
                ctx.ui.consumed = true;
                match &kr.prop {
                    None => {
                        if pressed {
                            if m.x < x0 {
                                if !self.tl.collapsed.remove(&kr.label) {
                                    self.tl.collapsed.insert(kr.label.clone());
                                }
                            } else {
                                self.sel = Sel::Target(kr.target.clone());
                                self.right_tab = 0;
                            }
                        }
                    }
                    Some(prop) => {
                        let t = xt(m.x);
                        let key = panels::props(&self.p, &kr.target).and_then(|p| p.get(prop)).and_then(|tr| tr.keys.iter().position(|k| (tx(k.t) - m.x).abs() < 8.0));
                        if rpressed {
                            if let Some(k) = key {
                                self.sel = Sel::Key { target: kr.target.clone(), prop: prop.clone(), idx: k };
                                self.open_key_menu(m);
                            }
                        } else if let Some(k) = key {
                            self.sel = Sel::Key { target: kr.target.clone(), prop: prop.clone(), idx: k };
                            self.right_tab = 0;
                            self.p.checkpoint_named(t!("editor.hist.move_key"));
                            let kt = panels::props(&self.p, &kr.target).and_then(|p| p.get(prop)).map(|tr| tr.keys[k].t).unwrap_or(t);
                            self.tl.drag = Some(Drag::Key { target: kr.target.clone(), prop: prop.clone(), idx: k, grab: t - kt });
                        } else if double && m.x > x0 {
                            self.p.checkpoint_named(t!("editor.hist.add_key"));
                            let at = self.snap_t(t);
                            let def = panels::default_value(&self.p, &kr.target, prop);
                            if let Some(props) = panels::props_mut(&mut self.p, &kr.target) {
                                let tr = props.entry(prop.clone()).or_insert_with(|| Track::constant(def));
                                let v = tr.sample(at);
                                tr.set_key(at, v, Ease::OutCubic, 1e-3);
                                let idx = tr.key_at(at, 1e-3).unwrap_or(0);
                                self.sel = Sel::Key { target: kr.target.clone(), prop: prop.clone(), idx };
                            }
                        } else {
                            self.sel = Sel::Target(kr.target.clone());
                            self.right_tab = 0;
                        }
                    }
                }
            }
        }

        // ---- drags
        let Some(d) = self.tl.drag.take() else { return };
        let keep = ctx.ui.down;
        let t_now = xt(m.x);
        let d = match d {
            Drag::Scrub => {
                self.t = t_now.clamp(0.0, dur);
                Some(Drag::Scrub)
            }
            Drag::Overview => {
                let span = ((x1 - x0) / pps) as f64;
                let t = ((m.x - overview.x) / overview.w) as f64 * dur;
                self.tl.t0 = t - span / 2.0;
                self.tl.follow = false;
                Some(Drag::Overview)
            }
            Drag::Loop { start } => {
                let at = self.snap_t(t_now).clamp(0.0, dur);
                self.loop_in = start.min(at);
                self.loop_out = start.max(at);
                if !keep && self.loop_out - self.loop_in > 0.05 {
                    self.looping = true;
                }
                Some(Drag::Loop { start })
            }
            Drag::Marker { idx, grab } => {
                let at = self.snap_t(t_now - grab).clamp(0.0, dur);
                if let Some(mk) = self.markers.get_mut(idx) {
                    mk.t = at;
                }
                Some(Drag::Marker { idx, grab })
            }
            Drag::Pan { x0: px, t0: pt } => {
                self.tl.t0 = pt - ((m.x - px) / pps) as f64;
                self.tl.follow = false;
                Some(Drag::Pan { x0: px, t0: pt })
            }
            Drag::Erase => {
                if let Some(i) = notes.iter().enumerate().filter(|(_, n)| (vec2(tx(n.t), ny(n.x)) - m).length() < 12.0).map(|(i, _)| i).next() {
                    let n = notes[i];
                    if let Some(j) = self.notes().iter().position(|q| *q == n) {
                        self.notes_mut().remove(j);
                        self.sel = Sel::None;
                    }
                }
                Some(Drag::Erase)
            }
            Drag::Pattern { t0: pt0, x } => {
                let t1 = self.snap_t(t_now).max(pt0);
                let spec = self.pattern_spec(pt0, t1, x);
                let preview = super::patterns::generate(&spec);
                for n in &preview {
                    draw_ball(&ctx.gfx, n.kind, vec2(tx(n.t), ny(n.x)), 17.0, 0.5);
                }
                draw_rectangle(tx(pt0), balls.y, tx(t1) - tx(pt0), balls.h, alpha(ctx.stage.accent, 0.08));
                if !keep && !preview.is_empty() {
                    self.p.checkpoint_named(t!("editor.tool.pattern"));
                    let n = preview.len();
                    let sel = super::transforms::merge_into(self.notes_mut(), &preview);
                    self.sel = Sel::Notes(sel);
                    self.say(tn!("editor.toast.placed", n, pattern = super::patterns::PATTERNS[self.pattern].0.name()), TEXT_DIM);
                }
                Some(Drag::Pattern { t0: pt0, x })
            }
            Drag::Stretch { left, anchor, span, orig, sel } => {
                let edge = self.snap_t(t_now);
                let new_span = if left { anchor - edge } else { edge - anchor };
                if span > 1e-3 && new_span > 0.05 {
                    let k = new_span / span;
                    let mut ns = orig.clone();
                    let new_sel = super::transforms::stretch(&mut ns, &sel, anchor, k);
                    *self.notes_mut() = ns;
                    self.sel = Sel::Notes(new_sel);
                    draw::text_t(&ctx.gfx, F::Mono, &format!("x{k:.2}"), m.x + 12.0, m.y - 12.0, 13.0, 0.0, WHITE, Align::Left);
                }
                Some(Drag::Stretch { left, anchor, span, orig, sel })
            }
            Drag::SpeedT { idx, y0, v0 } => {
                if idx < self.notes().len() {
                    let v = (v0 * (1.0 + (y0 - m.y) / 150.0)).clamp(crate::chart::SPEED_RANGE.0, crate::chart::SPEED_RANGE.1);
                    let v = (v * 20.0).round() / 20.0;
                    self.notes_mut()[idx].speed = if (v - 1.0).abs() < 1e-3 { None } else { Some(v) };
                    draw::text_t(&ctx.gfx, F::Mono, &t!("editor.speed_x", v = format!("{v:.2}")), m.x + 14.0, m.y - 12.0, 13.0, 0.0, WHITE, Align::Left);
                }
                Some(Drag::SpeedT { idx, y0, v0 })
            }
            Drag::Notes { start, orig, dup } => {
                let dt = self.snap_t(xt(m.x)) - self.snap_t(xt(start.x));
                let lock_lane = kit::alt();
                let dx = if lock_lane { 0.0 } else { ((start.y - m.y) / (balls.h / 2.0 - 14.0) * 20.0).round() / 20.0 };
                if dup && (m - start).length() > 4.0 {
                    // Ctrl-drag: leave the originals where they are, drag copies of them.
                    let copies: Vec<Note> = orig.iter().map(|(_, n)| *n).collect();
                    self.notes_mut().extend(copies.iter().copied());
                    self.notes_mut().sort_by(|a, b| a.t.total_cmp(&b.t));
                    // The copies equal the originals: take the second of each equal pair.
                    let mut used = vec![false; self.notes().len()];
                    for (j, _) in &orig {
                        if let Some(u) = used.get_mut(*j) {
                            *u = true;
                        }
                    }
                    let mut pairs = Vec::new();
                    for n in &copies {
                        if let Some(i) = (0..self.notes().len()).find(|&i| !used[i] && self.notes()[i] == *n) {
                            used[i] = true;
                            pairs.push((i, *n));
                        }
                    }
                    self.sel = Sel::Notes(pairs.iter().map(|p| p.0).collect());
                    self.tl.drag = Some(Drag::Notes { start, orig: pairs, dup: false });
                    return;
                }
                let moved = (m - start).length() > 3.0;
                for (j, n) in orig.iter().filter(|_| moved) {
                    if let Some(cur) = self.notes_mut().get_mut(*j) {
                        cur.t = (n.t + dt).clamp(0.0, dur);
                        cur.x = (n.x + dx).clamp(-1.0, 1.0);
                        cur.end_t = n.end_t.map(|e| e + dt);
                        cur.end_x = n.end_x.map(|e| (e + dx).clamp(-1.0, 1.0));
                    }
                }
                Some(Drag::Notes { start, orig, dup })
            }
            Drag::SlideEnd { idx } => {
                let snapped = self.snap_t(t_now);
                let x = (yx(m.y) * 20.0).round() / 20.0;
                if let Some(n) = self.notes_mut().get_mut(idx) {
                    n.end_t = Some(snapped.max(n.t));
                    n.end_x = Some(x);
                }
                Some(Drag::SlideEnd { idx })
            }
            Drag::Box { start } => {
                let b = Rect::new(start.x.min(m.x), start.y.min(m.y), (start.x - m.x).abs(), (start.y - m.y).abs());
                draw_rectangle(b.x, b.y, b.w, b.h, alpha(ctx.stage.accent, 0.12));
                draw_rectangle_lines(b.x, b.y, b.w, b.h, 1.5, alpha(ctx.stage.accent, 0.8));
                if !keep {
                    let mut picked: Vec<usize> = notes.iter().enumerate().filter(|(_, n)| b.contains(vec2(tx(n.t), ny(n.x)))).map(|(i, _)| i).collect();
                    if shift {
                        picked.extend(self.sel_notes());
                        picked.sort_unstable();
                        picked.dedup();
                    }
                    if !picked.is_empty() || !shift {
                        self.sel = Sel::Notes(picked);
                        self.right_tab = 0;
                    }
                }
                Some(Drag::Box { start })
            }
            Drag::Key { target, prop, idx, grab } => {
                let at = self.snap_t(t_now - grab).max(0.0);
                let mut new_idx = idx;
                if let Some(tr) = panels::props_mut(&mut self.p, &target).and_then(|p| p.get_mut(&prop)) {
                    if let Some(k) = tr.keys.get_mut(idx) {
                        k.t = at;
                        let moved = *k;
                        tr.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
                        new_idx = tr.keys.iter().position(|k| *k == moved).unwrap_or(idx);
                    }
                }
                self.sel = Sel::Key { target: target.clone(), prop: prop.clone(), idx: new_idx };
                Some(Drag::Key { target, prop, idx: new_idx, grab })
            }
            Drag::GraphKey { target, prop, idx, lo, hi } => Some(self.drag_graph_key(target, prop, idx, (lo, hi), m, anim, tx, xt)),
            Drag::SectionEdge { idx } => {
                let parts = &self.p.level.show.parts;
                if idx < parts.len() && idx > 0 {
                    let lo = parts[idx - 1].t + 0.2;
                    let hi = parts[idx].end - 0.2;
                    let at = self.p.snap(t_now, 1).clamp(lo, hi);
                    let parts = &mut self.p.level.show.parts;
                    parts[idx - 1].end = at;
                    parts[idx].t = at;
                }
                Some(Drag::SectionEdge { idx })
            }
            Drag::Word { idx, grab, len } => {
                let at = (t_now - grab).clamp(0.0, (dur - len).max(0.0));
                if let Some(w) = self.p.level.words.get_mut(idx) {
                    w.t = (at * 1000.0).round() / 1000.0;
                    w.e = w.t + len;
                }
                Some(Drag::Word { idx, grab, len })
            }
        };
        if keep {
            self.tl.drag = d;
        } else {
            if matches!(d, Some(Drag::Notes { .. }) | Some(Drag::SlideEnd { .. }) | Some(Drag::SpeedT { .. })) {
                self.sort_notes();
            }
            if matches!(d, Some(Drag::Scrub)) {
                self.pending.push(Do::Seek(self.t));
            }
            if let Some(Drag::Marker { idx, .. }) = &d {
                let moved = self.markers.get(*idx).cloned();
                self.markers.sort_by(|a, b| a.t.total_cmp(&b.t));
                if let Some(mk) = moved {
                    if let Some(i) = self.markers.iter().position(|x| *x == mk) {
                        self.sel = Sel::Marker(i);
                    }
                }
            }
            self.p.drop_checkpoint_if_same();
        }
    }

    fn pattern_spec(&self, t0: f64, t1: f64, x: f32) -> super::patterns::PatternSpec {
        super::patterns::PatternSpec {
            kind: super::patterns::PATTERNS[self.pattern].0,
            t0,
            t1,
            step: self.p.beat_len() / self.snap_div() as f64,
            width: self.pattern_width,
            start: x,
            note: KINDS[self.kind],
            seed: (t0 * 1000.0) as u64,
        }
    }

    // ------------------------------------------------------------ context menus

    fn open_ball_menu(&mut self, at: Vec2) {
        use kit::MenuItem;
        let mut items = vec![
            MenuItem::new(0, t!("editor.cmd.copy")).icon(Icon::Duplicate).keys("Ctrl+C"),
            MenuItem::new(1, t!("editor.menu_item.duplicate")).icon(Icon::Duplicate).keys("Ctrl+D"),
            MenuItem::new(2, t!("editor.cmd.mirror")).icon(Icon::Mirror).keys("Shift+M"),
            MenuItem::new(3, t!("editor.cmd.delete")).icon(Icon::Trash).keys("Delete"),
        ];
        for (i, (p, _)) in super::transforms::PATH_PRESETS.iter().enumerate() {
            let mut it = MenuItem::new(100 + i as u32, t!("editor.menu_item.path", name = p.name())).icon(Icon::Path);
            if i == 0 {
                it = it.sep();
            }
            items.push(it);
        }
        for (i, (s, name)) in [(Some(0.75f32), "0.75"), (None, "1"), (Some(1.25), "1.25"), (Some(1.5), "1.5"), (Some(2.0), "2")].iter().enumerate() {
            let mut it = MenuItem::new(200 + i as u32, t!("editor.menu_item.speed", v = name)).icon(Icon::Speed);
            if i == 0 {
                it = it.sep();
            }
            let _ = s;
            items.push(it);
        }
        for (i, k) in KINDS.iter().enumerate() {
            let mut it = MenuItem::new(300 + i as u32, t!("editor.menu_item.make", kind = kind_name(*k))).keys(&format!("{}", i + 1));
            if i == 0 {
                it = it.sep();
            }
            items.push(it);
        }
        self.kit.open_menu(uid(BALL_MENU), at, items);
    }

    fn ball_menu_action(&mut self, ctx: &mut Ctx, i: u32) {
        match i {
            0 => self.run_cmd(ctx, "copy"),
            1 => self.run_cmd(ctx, "duplicate"),
            2 => self.run_cmd(ctx, "mirror"),
            3 => self.run_cmd(ctx, "delete"),
            100..=199 => {
                if let Some((p, _)) = super::transforms::PATH_PRESETS.get((i - 100) as usize) {
                    self.p.checkpoint_named(p.name());
                    let sel = self.sel_notes();
                    let new = super::transforms::apply_path(self.notes_mut(), &sel, *p);
                    self.sel = Sel::Notes(new);
                }
            }
            200..=299 => {
                let v = [Some(0.75f32), None, Some(1.25), Some(1.5), Some(2.0)][((i - 200) as usize).min(4)];
                self.set_speed_selected(v);
            }
            300..=399 => {
                let k = (i - 300) as usize;
                let sel = self.sel_notes();
                if k < KINDS.len() {
                    self.p.checkpoint_named(t!("editor.hist.ball_kind"));
                    let beat = self.p.beat_len();
                    let new = super::transforms::set_kind_beat(self.notes_mut(), &sel, KINDS[k], beat);
                    self.sel = Sel::Notes(new);
                }
            }
            _ => {}
        }
    }

    fn open_key_menu(&mut self, at: Vec2) {
        use kit::MenuItem;
        let mut items = vec![MenuItem::new(0, t!("editor.menu_item.go_to_key")).icon(Icon::Right), MenuItem::new(1, t!("editor.menu_item.delete_key")).icon(Icon::Trash).keys("Delete")];
        for (i, e) in Ease::NAMED.iter().enumerate() {
            let mut it = MenuItem::new(10 + i as u32, kit::ease_label(*e)).icon(Icon::Ease);
            if i == 0 {
                it = it.sep();
            }
            items.push(it);
        }
        self.kit.open_menu(uid("tl_key_menu"), at, items);
    }

    /// Picks from the key menu (polled every frame from draw_timeline's caller order).
    pub(super) fn key_menu_poll(&mut self) {
        let Some(i) = self.kit.menu_pick(uid("tl_key_menu")) else { return };
        let Sel::Key { target, prop, idx } = self.sel.clone() else { return };
        match i {
            0 => {
                if let Some(t) = panels::props(&self.p, &target).and_then(|p| p.get(&prop)).and_then(|tr| tr.keys.get(idx)).map(|k| k.t) {
                    self.pending.push(Do::Seek(t));
                }
            }
            1 => self.delete_selection(),
            _ => {
                if let Some(e) = Ease::NAMED.get((i - 10) as usize) {
                    self.p.checkpoint_named(t!("editor.hist.key_ease"));
                    if let Some(k) = panels::props_mut(&mut self.p, &target).and_then(|p| p.get_mut(&prop)).and_then(|tr| tr.keys.get_mut(idx)) {
                        k.ease = *e;
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ graph editor

    /// The prop the graph editor shows: the selected key's, else the selected target's first
    /// animated number prop.
    fn graph_prop(&self) -> Option<(Target, String)> {
        match &self.sel {
            Sel::Key { target, prop, .. } => Some((target.clone(), prop.clone())),
            Sel::Target(t) => {
                let props = panels::props(&self.p, t)?;
                panels::specs_for(&self.p, t).iter().find(|s| matches!(s.1, Value::F(_)) && props.get(s.0).is_some_and(|tr| !tr.keys.is_empty())).map(|s| (t.clone(), s.0.to_string()))
            }
            _ => None,
        }
    }

    /// Value range shown by the graph for a track (keys' min / max with some room).
    fn graph_range(tr: &Track) -> (f32, f32) {
        let vals: Vec<f32> = tr.keys.iter().map(|k| k.v.f()).chain(std::iter::once(tr.base.f())).collect();
        let lo = vals.iter().copied().fold(f32::MAX, f32::min);
        let hi = vals.iter().copied().fold(f32::MIN, f32::max);
        let pad = ((hi - lo) * 0.15).max(0.05);
        (lo - pad, hi + pad)
    }

    fn draw_graph(&mut self, ctx: &mut Ctx, area: Rect, tx: impl Fn(f64) -> f32 + Copy, xt: impl Fn(f32) -> f64 + Copy) {
        let acc = ctx.stage.accent;
        draw_rectangle(area.x, area.y, area.w, area.h, hex(0x16181b));
        let Some((target, prop)) = self.graph_prop() else {
            draw::text_t(&ctx.gfx, F::Ui, t!("editor.tl.graph_empty"), area.x + 10.0, area.y + 16.0, 13.0, 0.0, TEXT_FAINT, Align::Left);
            return;
        };
        let Some(tr) = panels::props(&self.p, &target).and_then(|p| p.get(&prop)).cloned() else { return };
        if matches!(tr.base, Value::C(_)) {
            draw::text_t(&ctx.gfx, F::Ui, t!("editor.tl.graph_colour"), area.x + 10.0, area.y + 16.0, 13.0, 0.0, TEXT_FAINT, Align::Left);
            return;
        }
        let (lo, hi) = Self::graph_range(&tr);
        let vy = |v: f32| area.y + area.h - 8.0 - (v - lo) / (hi - lo).max(1e-6) * (area.h - 16.0);
        for k in 0..=4 {
            let v = lo + (hi - lo) * k as f32 / 4.0;
            let y = vy(v);
            draw_rectangle(area.x, y, area.w, 1.0, alpha(WHITE, 0.05));
            draw::text_t(&ctx.gfx, F::Mono, &format!("{v:.2}"), area.x + 4.0, y - 6.0, 10.0, 0.0, TEXT_FAINT, Align::Left);
        }
        let mut pts = Vec::new();
        let mut x = area.x;
        while x <= area.x + area.w {
            let v = tr.sample(xt(x)).f();
            pts.push(vec2(x, vy(v)));
            x += 3.0;
        }
        draw::aa_outline(&pts, 2.0, acc, false);
        let m = ctx.ui.mouse;
        let sel_idx = match &self.sel {
            Sel::Key { idx, .. } => Some(*idx),
            _ => None,
        };
        let mut grab: Option<usize> = None;
        for (i, k) in tr.keys.iter().enumerate() {
            let p = vec2(tx(k.t), vy(k.v.f()));
            if p.x < area.x - 8.0 || p.x > area.x + area.w + 8.0 {
                continue;
            }
            let on = sel_idx == Some(i);
            draw::aa_diamond(p, if on { 8.0 } else { 6.5 }, if on { WHITE } else { acc });
            if (m - p).length() < 9.0 && ctx.ui.pressed && !ctx.ui.consumed {
                grab = Some(i);
            }
        }
        draw::text_t(&ctx.gfx, F::UiBold, &format!("{}  ·  {}", target.label(&self.p), panels::prop_label(&prop).to_uppercase()), area.x + area.w - 10.0, area.y + 12.0, 11.0, 0.18, TEXT_DIM, Align::Right);
        if let Some(i) = grab {
            ctx.ui.consumed = true;
            self.p.checkpoint_named(t!("editor.hist.move_key"));
            self.sel = Sel::Key { target: target.clone(), prop: prop.clone(), idx: i };
            // The scale is fixed for the whole drag (else the dragged key would rescale it).
            self.tl.drag = Some(Drag::GraphKey { target, prop, idx: i, lo, hi });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn drag_graph_key(&mut self, target: Target, prop: String, idx: usize, (lo, hi): (f32, f32), m: Vec2, area: Rect, _tx: impl Fn(f64) -> f32, xt: impl Fn(f32) -> f64) -> Drag {
        let spec = panels::specs_for(&self.p, &target).into_iter().find(|s| s.0 == prop);
        let (smin, smax) = spec.map(|s| (s.2, s.3)).unwrap_or((f32::MIN, f32::MAX));
        let v = lo + (area.y + area.h - 8.0 - m.y) / (area.h - 16.0).max(1.0) * (hi - lo);
        let v = if v.is_finite() { v.clamp(smin, smax) } else { lo };
        let at = self.snap_t(xt(m.x)).max(0.0);
        let mut new_idx = idx;
        if let Some(tr) = panels::props_mut(&mut self.p, &target).and_then(|p| p.get_mut(&prop)) {
            if let Some(k) = tr.keys.get_mut(idx) {
                k.t = at;
                k.v = Value::F(v);
                let moved = *k;
                tr.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
                new_idx = tr.keys.iter().position(|k| *k == moved).unwrap_or(idx);
            }
        }
        self.sel = Sel::Key { target: target.clone(), prop: prop.clone(), idx: new_idx };
        Drag::GraphKey { target, prop, idx: new_idx, lo, hi }
    }
}

#[derive(Clone, Copy)]
struct TlRects {
    r: Rect,
    x0: f32,
    x1: f32,
    overview: Rect,
    ruler: Rect,
    sect: Rect,
    balls: Rect,
    words: Rect,
    anim: Rect,
}
