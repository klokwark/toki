//! The sequencer along the bottom of the Studio. Rows, top to bottom:
//!
//!   ruler       bars and beats; click or drag to move the playhead
//!   waveform    the song
//!   sections    intro / build / drop …: drag the edges, double-click splits, right-click
//!               changes the type
//!   balls       this difficulty's notes, lane position up / down: SELECT moves and box-selects,
//!               DRAW places (drag a slide to its end), right-click deletes
//!   lyrics      the sung words: drag to retime
//!   props       one row per animated prop (and every prop of the selected layer / target):
//!               diamonds are keys; double-click adds one at the current value, drag retimes,
//!               right-click deletes
//!
//! Wheel scrolls time, Ctrl / Cmd + wheel zooms around the pointer, Shift + wheel scrolls the
//! prop rows. While playing, the view follows the playhead.

use super::*;
use crate::show::{Part, Section};
use toki_level::doc::{Ease, Track};

pub struct View {
    /// Time at the left edge of the rows.
    pub t0: f64,
    /// Virtual units per second.
    pub pps: f32,
    /// Prop rows' scroll.
    pub vscroll: f32,
    drag: Option<Drag>,
    /// Last press (time, position) for double-clicks.
    last_press: (f64, Vec2),
}

impl Default for View {
    fn default() -> View {
        View { t0: -0.5, pps: 170.0, vscroll: 0.0, drag: None, last_press: (-10.0, Vec2::ZERO) }
    }
}

enum Drag {
    Scrub,
    Notes { start: Vec2, orig: Vec<(usize, Note)> },
    NewSlide { idx: usize },
    SlideEnd { idx: usize },
    Box { start: Vec2 },
    Key { target: Target, prop: String, idx: usize, grab: f64 },
    SectionEdge { idx: usize },
    Word { idx: usize, grab: f64, len: f64 },
}

const LABEL_W: f32 = 210.0;
const RULER_H: f32 = 30.0;
const WAVE_H: f32 = 50.0;
const SECT_H: f32 = 30.0;
const NOTES_H: f32 = 132.0;
const WORDS_H: f32 = 30.0;
const KEY_H: f32 = 26.0;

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
        Section::Intro => "INTRO",
        Section::Calm => "CALM",
        Section::Build => "BUILD",
        Section::Drop => "DROP",
        Section::Groove => "GROOVE",
        Section::Break => "BREAK",
        Section::Outro => "OUTRO",
    }
}

pub const SECTIONS: [Section; 7] = [Section::Intro, Section::Calm, Section::Build, Section::Drop, Section::Groove, Section::Break, Section::Outro];

/// A prop row: which track, and its label.
struct KeyRow {
    target: Target,
    prop: String,
    label: String,
}

impl Studio {
    /// The prop rows: every animated track, plus all props of the selected target.
    fn key_rows(&self) -> Vec<KeyRow> {
        let mut rows = Vec::new();
        let sel_target = match &self.sel {
            Sel::Target(t) | Sel::Key { target: t, .. } => Some(t.clone()),
            _ => None,
        };
        let mut targets: Vec<Target> = vec![Target::Camera, Target::Lane, Target::Stage, Target::Post];
        targets.extend(self.p.level.doc.layers.iter().map(|l| Target::Layer(l.id.clone())));
        for t in targets {
            let all = sel_target.as_ref() == Some(&t);
            let label = t.label(&self.p);
            let specs = panels::specs_for(&self.p, &t);
            let props = panels::props(&self.p, &t);
            for (name, _, _, _) in specs {
                let animated = props.and_then(|p| p.get(name)).is_some_and(|tr| !tr.keys.is_empty());
                if animated || all {
                    rows.push(KeyRow { target: t.clone(), prop: name.to_string(), label: format!("{label} · {}", name.to_uppercase()) });
                }
            }
        }
        rows
    }

    pub(super) fn draw_timeline(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        draw_rectangle(r.x, r.y, r.w, r.h, alpha(hex(0x0a0818), 0.97));
        draw_rectangle(r.x, r.y, r.w, 2.0, LINE);
        draw_rectangle(r.x, r.y, LABEL_W, r.h, alpha(BG1, 0.9));
        let x0 = r.x + LABEL_W;
        let x1 = r.x + r.w - 8.0;
        let width = x1 - x0;
        let m = ctx.ui.mouse;
        let over = r.contains(m);
        let cmd = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl) || is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper);
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let dur = self.p.duration();

        // ---- view: wheel scrolls / zooms, the playhead pulls the view along while playing
        if over && ctx.ui.wheel != 0.0 {
            if cmd {
                let tm = self.tl.t0 + ((m.x - x0) / self.tl.pps) as f64;
                self.tl.pps = (self.tl.pps * 1.15f32.powf(ctx.ui.wheel)).clamp(12.0, 3000.0);
                self.tl.t0 = tm - ((m.x - x0) / self.tl.pps) as f64;
            } else if shift {
                self.tl.vscroll = (self.tl.vscroll - ctx.ui.wheel * 40.0).max(0.0);
            } else {
                self.tl.t0 -= (ctx.ui.wheel * 90.0 / self.tl.pps) as f64;
            }
        }
        let span = (width / self.tl.pps) as f64;
        if self.playing {
            if self.t > self.tl.t0 + span * 0.85 || self.t < self.tl.t0 {
                self.tl.t0 = self.t - span * 0.15;
            }
        }
        self.tl.t0 = self.tl.t0.clamp(-span * 0.5, (dur - span * 0.5).max(0.0));
        let t0 = self.tl.t0;
        let pps = self.tl.pps;
        let tx = move |t: f64| x0 + ((t - t0) as f32) * pps;
        let xt = move |x: f32| t0 + ((x - x0) / pps) as f64;

        // ---- rows
        let mut y = r.y + 4.0;
        let ruler = Rect::new(x0, y, width, RULER_H);
        y += RULER_H;
        let wave = Rect::new(x0, y, width, WAVE_H);
        y += WAVE_H + 4.0;
        let sect = Rect::new(x0, y, width, SECT_H);
        y += SECT_H + 4.0;
        let notes = Rect::new(x0, y, width, NOTES_H);
        y += NOTES_H + 4.0;
        let words = Rect::new(x0, y, width, WORDS_H);
        y += WORDS_H + 6.0;
        let keys_area = Rect::new(x0, y, width, r.y + r.h - y - 4.0);
        let g = &ctx.gfx;
        let label = |text: &str, row: Rect, col: Color| draw::text_t(g, F::UiBold, text, r.x + 16.0, row.y + row.h / 2.0, 13.0, 0.22, col, Align::Left);
        let (bar, beat_no, _) = self.p.bar_beat(self.t);
        draw::text_t(g, F::Mono, &format!("{}  {bar}.{beat_no}", fmt_clock(self.t)), r.x + 16.0, ruler.y + ruler.h / 2.0, 18.0, 0.0, WHITE, Align::Left);
        label("SONG", wave, TEXT_DIM);
        label("SECTIONS", sect, TEXT_DIM);
        label(&format!("{} BALLS  {}", self.diff.name(), self.notes().len()), notes, self.diff.color());
        label("LYRICS", words, TEXT_DIM);

        // Grid: beats faint, bars brighter (behind every row).
        let beat = self.p.beat_len();
        let beat_px = beat as f32 * pps;
        let every = if beat_px < 6.0 { 16 } else if beat_px < 14.0 { 4 } else { 1 };
        let first = ((t0 - self.p.level.offset) / beat).floor() as i64;
        let last = ((xt(x1) - self.p.level.offset) / beat).ceil() as i64;
        for b in first..=last {
            if b % every != 0 {
                continue;
            }
            let bx = tx(self.p.level.offset + b as f64 * beat);
            if bx < x0 || bx > x1 {
                continue;
            }
            let bar = b.rem_euclid(4) == 0;
            draw_rectangle(bx, ruler.y + RULER_H * 0.45, 1.0, r.y + r.h - ruler.y, alpha(WHITE, if bar { 0.10 } else { 0.04 }));
            if bar {
                draw::text_t(g, F::Mono, &format!("{}", b.div_euclid(4) + 1), bx + 4.0, ruler.y + 10.0, 13.0, 0.0, TEXT_DIM, Align::Left);
            }
        }
        // Waveform.
        draw_rectangle(wave.x, wave.y, wave.w, wave.h, alpha(BG0, 0.6));
        let mid = wave.y + wave.h / 2.0;
        let mut px = 0.0;
        while px < wave.w {
            let peak = self.p.song.analysis.peak_range(xt(wave.x + px).max(0.0), xt(wave.x + px + 2.0).max(0.0));
            let h = peak * (wave.h / 2.0 - 2.0);
            if h > 0.5 {
                draw_rectangle(wave.x + px, mid - h, 2.0, h * 2.0, alpha(acc, 0.55));
            }
            px += 2.0;
        }

        // Sections.
        for (i, part) in self.p.level.show.parts.iter().enumerate() {
            let (a, b) = (tx(part.t).max(x0), tx(part.end).min(x1));
            if b <= a {
                continue;
            }
            let col = section_color(part.section);
            let selected = self.sel == Sel::Section(i);
            draw_rectangle(a, sect.y, b - a - 2.0, sect.h, alpha(col, if selected { 0.65 } else { 0.32 }));
            draw_rectangle(a, sect.y, 2.0, sect.h, col);
            if b - a > 50.0 {
                draw::text_t(g, F::UiBold, section_name(part.section), a + 8.0, sect.y + sect.h / 2.0, 12.0, 0.2, WHITE, Align::Left);
            }
        }

        // Balls: x = lane position (up = right side of the lane).
        draw_rectangle(notes.x, notes.y, notes.w, notes.h, alpha(BG0, 0.5));
        let ny = |x: f32| notes.y + notes.h / 2.0 - x * (notes.h / 2.0 - 12.0);
        draw_rectangle(notes.x, ny(0.0), notes.w, 1.0, alpha(WHITE, 0.08));
        for lx in [-1.0f32, 1.0] {
            draw_rectangle(notes.x, ny(lx), notes.w, 1.0, alpha(WHITE, 0.05));
        }
        let selected_notes: Vec<usize> = match &self.sel {
            Sel::Notes(v) => v.clone(),
            _ => Vec::new(),
        };
        let start = self.notes().partition_point(|n| n.end() < t0 - 0.5);
        for (i, n) in self.notes().iter().enumerate().skip(start) {
            if n.t > xt(x1) + 0.5 {
                break;
            }
            let p = vec2(tx(n.t), ny(n.x));
            let col = kind_color(n.kind);
            let sel = selected_notes.contains(&i);
            if let (Some(et), Some(ex)) = (n.end_t, n.end_x) {
                let q = vec2(tx(et), ny(ex));
                draw_line(p.x, p.y, q.x, q.y, 5.0, alpha(col, 0.6));
                draw_circle(q.x, q.y, 5.0, alpha(col, 0.9));
            }
            if p.x < x0 - 10.0 || p.x > x1 + 10.0 {
                continue;
            }
            match n.kind {
                NoteKind::Smash => draw::diamond(p, 10.0, col),
                NoteKind::Spike => draw::poly(&[p + vec2(0.0, -10.0), p + vec2(9.0, 7.0), p + vec2(-9.0, 7.0)], col),
                _ => draw_circle(p.x, p.y, if n.kind == NoteKind::Chain { 4.5 } else { 7.0 }, col),
            }
            if sel {
                draw_circle_lines(p.x, p.y, 11.0, 2.0, WHITE);
            }
        }

        // Lyrics.
        draw_rectangle(words.x, words.y, words.w, words.h, alpha(BG0, 0.4));
        for (i, w) in self.p.level.words.iter().enumerate() {
            let (a, b) = (tx(w.t), tx(w.e.max(w.t + 0.05)));
            if b < x0 || a > x1 {
                continue;
            }
            let selected = self.sel == Sel::Word(i);
            let col = if w.b { IRIS } else { CYAN };
            draw_rectangle(a.max(x0), words.y + 3.0, (b - a.max(x0)).max(2.0), words.h - 6.0, alpha(col, if selected { 0.7 } else { 0.28 }));
            if b - a > 24.0 {
                let txt = draw::fit(g, F::UiSemi, &w.w, 13.0, 0.0, b - a - 6.0);
                draw::text_t(g, F::UiSemi, &txt, a.max(x0) + 4.0, words.y + words.h / 2.0, 13.0, 0.0, WHITE, Align::Left);
            }
        }

        // Prop rows (scroll).
        let rows = self.key_rows();
        let max_scroll = (rows.len() as f32 * KEY_H - keys_area.h).max(0.0);
        self.tl.vscroll = self.tl.vscroll.min(max_scroll);
        let row_rect = |i: usize| Rect::new(keys_area.x, keys_area.y + i as f32 * KEY_H - self.tl.vscroll, keys_area.w, KEY_H - 2.0);
        for (i, kr) in rows.iter().enumerate() {
            let rr = row_rect(i);
            if rr.y + rr.h < keys_area.y || rr.y > keys_area.y + keys_area.h {
                continue;
            }
            let selected_target = matches!(&self.sel, Sel::Target(t) | Sel::Key { target: t, .. } if *t == kr.target);
            draw_rectangle(rr.x, rr.y, rr.w, rr.h, alpha(if selected_target { BG2 } else { BG0 }, 0.55));
            let lab = draw::fit(g, F::UiBold, &kr.label, 12.0, 0.1, LABEL_W - 24.0);
            draw::text_t(g, F::UiBold, &lab, r.x + 16.0, rr.y + rr.h / 2.0, 12.0, 0.1, if selected_target { WHITE } else { TEXT_DIM }, Align::Left);
            if let Some(tr) = panels::props(&self.p, &kr.target).and_then(|p| p.get(&kr.prop)) {
                for (k, key) in tr.keys.iter().enumerate() {
                    let kx = tx(key.t);
                    if kx < x0 - 8.0 || kx > x1 + 8.0 {
                        continue;
                    }
                    let sel = matches!(&self.sel, Sel::Key { target, prop, idx } if *target == kr.target && *prop == kr.prop && *idx == k);
                    // A line to the next key: the animation span.
                    if let Some(next) = tr.keys.get(k + 1) {
                        draw_rectangle(kx, rr.y + rr.h / 2.0 - 1.0, tx(next.t) - kx, 2.0, alpha(acc, 0.35));
                    }
                    draw::diamond(vec2(kx, rr.y + rr.h / 2.0), if sel { 8.0 } else { 6.5 }, if sel { WHITE } else { acc });
                }
            }
        }
        if rows.is_empty() {
            draw::text_t(g, F::Ui, "Select a layer or the camera to see its props here; press K to key them all at the playhead.", keys_area.x + 10.0, keys_area.y + 18.0, 14.0, 0.0, TEXT_FAINT, Align::Left);
        }

        // Playhead.
        let phx = tx(self.t);
        if phx >= x0 && phx <= x1 {
            draw_rectangle(phx - 1.0, ruler.y, 2.0, r.y + r.h - ruler.y, alpha(WHITE, 0.85));
            draw::poly(&[vec2(phx - 7.0, ruler.y), vec2(phx + 7.0, ruler.y), vec2(phx, ruler.y + 10.0)], WHITE);
        }

        // ---- input
        let pressed = ctx.ui.pressed && !ctx.ui.consumed;
        let rpressed = ctx.ui.rpressed;
        let now = ctx.time as f64;
        let double = pressed && now - self.tl.last_press.0 < 0.35 && (m - self.tl.last_press.1).length() < 8.0;
        if pressed && over {
            self.tl.last_press = (now, m);
        }
        let snap = self.snap_div();
        let t_at = |x: f32| xt(x);

        if pressed && ruler.contains(m) {
            ctx.ui.consumed = true;
            if self.playing {
                self.pending.push(Do::TogglePlay);
            }
            self.tl.drag = Some(Drag::Scrub);
        }
        if pressed && sect.contains(m) {
            ctx.ui.consumed = true;
            let t = t_at(m.x);
            // Near an edge between two sections: drag it.
            let edge = self.p.level.show.parts.iter().enumerate().skip(1).find(|(_, p)| (tx(p.t) - m.x).abs() < 7.0).map(|(i, _)| i);
            if let Some(i) = edge {
                self.p.checkpoint();
                self.tl.drag = Some(Drag::SectionEdge { idx: i });
            } else if let Some(i) = self.p.level.show.parts.iter().position(|p| t >= p.t && t < p.end) {
                if double {
                    // Split here.
                    self.p.checkpoint();
                    let at = self.p.snap(t, 1);
                    let part = self.p.level.show.parts[i].clone();
                    if at > part.t + 0.1 && at < part.end - 0.1 {
                        self.p.level.show.parts[i].end = at;
                        self.p.level.show.parts.insert(i + 1, Part { t: at, end: part.end, section: part.section });
                    }
                }
                self.sel = Sel::Section(i);
            }
        }
        if rpressed && sect.contains(m) {
            let t = t_at(m.x);
            if let Some(i) = self.p.level.show.parts.iter().position(|p| t >= p.t && t < p.end) {
                self.p.checkpoint();
                let cur = self.p.level.show.parts[i].section;
                let k = SECTIONS.iter().position(|s| *s == cur).unwrap_or(0);
                self.p.level.show.parts[i].section = SECTIONS[(k + 1) % SECTIONS.len()];
                self.sel = Sel::Section(i);
            }
        }
        if (pressed || rpressed) && notes.contains(m) {
            ctx.ui.consumed = true;
            // Nearest note under the pointer (or a slide's end handle).
            let hit = self.notes().iter().enumerate().skip(start).take_while(|(_, n)| n.t < xt(x1) + 1.0).find(|(_, n)| (vec2(tx(n.t), ny(n.x)) - m).length() < 11.0).map(|(i, _)| i);
            let end_hit = self.notes().iter().enumerate().skip(start).find(|(_, n)| n.end_t.is_some() && (vec2(tx(n.end_t.unwrap_or(0.0)), ny(n.end_x.unwrap_or(0.0))) - m).length() < 9.0).map(|(i, _)| i);
            if rpressed {
                if let Some(i) = hit {
                    self.p.checkpoint();
                    self.notes_mut().remove(i);
                    self.sel = Sel::None;
                }
            } else if let Some(i) = end_hit.filter(|_| hit.is_none()) {
                self.p.checkpoint();
                self.tl.drag = Some(Drag::SlideEnd { idx: i });
            } else if let Some(i) = hit {
                let mut v = match &self.sel {
                    Sel::Notes(v) => v.clone(),
                    _ => Vec::new(),
                };
                if shift {
                    if let Some(k) = v.iter().position(|&j| j == i) {
                        v.remove(k);
                    } else {
                        v.push(i);
                    }
                } else if !v.contains(&i) {
                    v = vec![i];
                }
                self.sel = Sel::Notes(v.clone());
                self.p.checkpoint();
                let orig = v.iter().filter_map(|&j| self.notes().get(j).map(|n| (j, n.clone()))).collect();
                self.tl.drag = Some(Drag::Notes { start: m, orig });
            } else if self.tool == Tool::Draw {
                self.p.checkpoint();
                let t = self.p.snap(t_at(m.x), snap);
                let x = ((notes.y + notes.h / 2.0 - m.y) / (notes.h / 2.0 - 12.0)).clamp(-1.0, 1.0);
                let x = (x * 20.0).round() / 20.0;
                let kind = KINDS[self.kind];
                let mut n = Note { t, x, kind, end_t: None, end_x: None };
                if kind == NoteKind::Slide {
                    n.end_t = Some(t);
                    n.end_x = Some(x);
                }
                self.notes_mut().push(n.clone());
                self.notes_mut().sort_by(|a, b| a.t.total_cmp(&b.t));
                let idx = self.notes().iter().position(|m| *m == n).unwrap_or(0);
                self.sel = Sel::Notes(vec![idx]);
                if kind == NoteKind::Slide {
                    self.tl.drag = Some(Drag::NewSlide { idx });
                }
                ctx.ui.sounds.push(Sfx::UiToggle);
            } else {
                self.tl.drag = Some(Drag::Box { start: m });
            }
        }
        if pressed && words.contains(m) {
            ctx.ui.consumed = true;
            let t = t_at(m.x);
            if let Some(i) = self.p.level.words.iter().position(|w| t >= w.t && t <= w.e.max(w.t + 0.05)) {
                self.sel = Sel::Word(i);
                self.p.checkpoint();
                let w = &self.p.level.words[i];
                self.tl.drag = Some(Drag::Word { idx: i, grab: t - w.t, len: w.e - w.t });
            }
        }
        if (pressed || rpressed) && keys_area.contains(m) {
            ctx.ui.consumed = true;
            let i = ((m.y - keys_area.y + self.tl.vscroll) / KEY_H) as usize;
            if let Some(kr) = rows.get(i) {
                let t = t_at(m.x);
                let key = panels::props(&self.p, &kr.target).and_then(|p| p.get(&kr.prop)).and_then(|tr| tr.keys.iter().position(|k| (tx(k.t) - m.x).abs() < 8.0));
                if rpressed {
                    if let Some(k) = key {
                        self.p.checkpoint();
                        if let Some(tr) = panels::props_mut(&mut self.p, &kr.target).and_then(|p| p.get_mut(&kr.prop)) {
                            tr.keys.remove(k);
                        }
                        self.sel = Sel::Target(kr.target.clone());
                    }
                } else if let Some(k) = key {
                    self.sel = Sel::Key { target: kr.target.clone(), prop: kr.prop.clone(), idx: k };
                    self.p.checkpoint();
                    let kt = panels::props(&self.p, &kr.target).and_then(|p| p.get(&kr.prop)).map(|tr| tr.keys[k].t).unwrap_or(t);
                    self.tl.drag = Some(Drag::Key { target: kr.target.clone(), prop: kr.prop.clone(), idx: k, grab: t - kt });
                } else if double {
                    // New key at the current value.
                    self.p.checkpoint();
                    let at = self.p.snap(t, snap);
                    let def = panels::default_value(&self.p, &kr.target, &kr.prop);
                    if let Some(props) = panels::props_mut(&mut self.p, &kr.target) {
                        let tr = props.entry(kr.prop.clone()).or_insert_with(|| Track::constant(def));
                        let v = tr.sample(at);
                        tr.set_key(at, v, Ease::OutCubic, 1e-3);
                        let idx = tr.key_at(at, 1e-3).unwrap_or(0);
                        self.sel = Sel::Key { target: kr.target.clone(), prop: kr.prop.clone(), idx };
                    }
                } else {
                    self.sel = Sel::Target(kr.target.clone());
                }
            }
        }

        // ---- drags
        if let Some(d) = self.tl.drag.take() {
            let keep = ctx.ui.down;
            let t_now = t_at(m.x);
            let d = match d {
                Drag::Scrub => {
                    self.t = t_now.clamp(0.0, dur);
                    Some(Drag::Scrub)
                }
                Drag::Notes { start, orig } => {
                    let dt = self.p.snap(xt(m.x), snap) - self.p.snap(xt(start.x), snap);
                    let dx = ((start.y - m.y) / (notes.h / 2.0 - 12.0) * 20.0).round() / 20.0;
                    let alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
                    for (j, n) in &orig {
                        if let Some(cur) = self.notes_mut().get_mut(*j) {
                            cur.t = (n.t + dt).max(0.0);
                            if !alt {
                                cur.x = (n.x + dx).clamp(-1.0, 1.0);
                            }
                            if let Some(e) = n.end_t {
                                cur.end_t = Some(e + dt);
                            }
                            if let (Some(e), false) = (n.end_x, alt) {
                                cur.end_x = Some((e + dx).clamp(-1.0, 1.0));
                            }
                        }
                    }
                    Some(Drag::Notes { start, orig })
                }
                Drag::NewSlide { idx } | Drag::SlideEnd { idx } => {
                    let snapped = self.p.snap(t_now, snap);
                    let x = (((notes.y + notes.h / 2.0 - m.y) / (notes.h / 2.0 - 12.0)).clamp(-1.0, 1.0) * 20.0).round() / 20.0;
                    if let Some(n) = self.notes_mut().get_mut(idx) {
                        n.end_t = Some(snapped.max(n.t));
                        n.end_x = Some(x);
                    }
                    Some(Drag::SlideEnd { idx })
                }
                Drag::Box { start } => {
                    let b = Rect::new(start.x.min(m.x), start.y.min(m.y), (start.x - m.x).abs(), (start.y - m.y).abs());
                    draw_rectangle(b.x, b.y, b.w, b.h, alpha(acc, 0.12));
                    draw_rectangle_lines(b.x, b.y, b.w, b.h, 1.5, alpha(acc, 0.8));
                    if !keep {
                        let picked = self.notes().iter().enumerate().filter(|(_, n)| b.contains(vec2(tx(n.t), ny(n.x)))).map(|(i, _)| i).collect();
                        self.sel = Sel::Notes(picked);
                    }
                    Some(Drag::Box { start })
                }
                Drag::Key { target, prop, idx, grab } => {
                    let at = self.p.snap(t_now - grab, snap).max(0.0);
                    let mut new_idx = idx;
                    if let Some(tr) = panels::props_mut(&mut self.p, &target).and_then(|p| p.get_mut(&prop)) {
                        if let Some(k) = tr.keys.get_mut(idx) {
                            k.t = at;
                        }
                        // Keep keys sorted, following the dragged one.
                        let moved = tr.keys[idx];
                        tr.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
                        new_idx = tr.keys.iter().position(|k| *k == moved).unwrap_or(idx);
                    }
                    self.sel = Sel::Key { target: target.clone(), prop: prop.clone(), idx: new_idx };
                    Some(Drag::Key { target, prop, idx: new_idx, grab })
                }
                Drag::SectionEdge { idx } => {
                    let parts = &mut self.p.level.show.parts;
                    let lo = parts[idx - 1].t + 0.2;
                    let hi = parts[idx].end - 0.2;
                    let at = self.p.snap(t_now, 1).clamp(lo, hi);
                    let parts = &mut self.p.level.show.parts;
                    parts[idx - 1].end = at;
                    parts[idx].t = at;
                    Some(Drag::SectionEdge { idx })
                }
                Drag::Word { idx, grab, len } => {
                    let at = (t_now - grab).max(0.0);
                    if let Some(w) = self.p.level.words.get_mut(idx) {
                        w.t = (at * 100.0).round() / 100.0;
                        w.e = w.t + len;
                    }
                    Some(Drag::Word { idx, grab, len })
                }
            };
            if keep {
                self.tl.drag = d;
            } else {
                // Released: tidy up; a click that changed nothing leaves no undo step.
                if matches!(d, Some(Drag::Notes { .. }) | Some(Drag::SlideEnd { .. })) {
                    self.sort_notes();
                }
                if matches!(d, Some(Drag::Scrub)) {
                    self.pending.push(Do::Seek(self.t));
                }
                self.p.drop_checkpoint_if_same();
            }
        }
    }
}
