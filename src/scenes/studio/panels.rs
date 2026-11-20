//! The Studio's side panels: the outliner (left: the level, lyrics, camera / lane / stage /
//! post, layers, modulators, triggers) and the inspector (right: whatever is selected).
//!
//! Numbers are After Effects style "scrubby" fields: drag sideways to change them (Shift =
//! fine), right-click resets. The diamond left of a prop keys it at the playhead (filled = a
//! key here, outlined = animated elsewhere); once a prop has keys, editing it at the playhead
//! adds or moves a key there. The MOD chip right of a prop assigns a modulator.

use super::*;
use crate::gfx::Gfx;
use crate::ui::{FieldOpts, Ui};
use toki_level::doc::{self, Action, Blend, Ease, Layer, LayerKind, LyricMode, ModRef, Modulator, PropSpec, Props, ShapeKind, Source, Space, Track, Trigger, Value, When};

// ------------------------------------------------------------------ targets

pub fn props<'a>(p: &'a Project, t: &Target) -> Option<&'a Props> {
    let d = &p.level.doc;
    match t {
        Target::Camera => Some(&d.camera),
        Target::Lane => Some(&d.lane),
        Target::Stage => Some(&d.stage),
        Target::Post => Some(&d.post),
        Target::Layer(id) => d.layer(id).map(|l| &l.props),
    }
}

pub fn props_mut<'a>(p: &'a mut Project, t: &Target) -> Option<&'a mut Props> {
    let d = &mut p.level.doc;
    match t {
        Target::Camera => Some(&mut d.camera),
        Target::Lane => Some(&mut d.lane),
        Target::Stage => Some(&mut d.stage),
        Target::Post => Some(&mut d.post),
        Target::Layer(id) => d.layer_mut(id).map(|l| &mut l.props),
    }
}

pub fn specs_for(p: &Project, t: &Target) -> Vec<PropSpec> {
    match t {
        Target::Camera => doc::CAMERA_PROPS.to_vec(),
        Target::Lane => doc::LANE_PROPS.to_vec(),
        Target::Stage => doc::STAGE_PROPS.to_vec(),
        Target::Post => doc::POST_PROPS.to_vec(),
        Target::Layer(id) => p.level.doc.layer(id).map(|l| doc::layer_specs(l.kind)).unwrap_or_default(),
    }
}

pub fn default_value(p: &Project, t: &Target, prop: &str) -> Value {
    doc::default_of(&specs_for(p, t), prop)
}

/// The name a Pulse trigger uses for a target.
fn target_key(t: &Target) -> String {
    match t {
        Target::Camera => "camera".into(),
        Target::Lane => "lane".into(),
        Target::Stage => "stage".into(),
        Target::Post => "post".into(),
        Target::Layer(id) => id.clone(),
    }
}

fn target_from_key(k: &str) -> Target {
    match k {
        "camera" => Target::Camera,
        "lane" => Target::Lane,
        "stage" => Target::Stage,
        "post" => Target::Post,
        id => Target::Layer(id.to_string()),
    }
}

/// Layer kinds the outliner adds, with their names.
pub const LAYER_KINDS: [(&str, LayerKind); 11] = [
    ("RECT", LayerKind::Shape(ShapeKind::Rect)),
    ("ELLIPSE", LayerKind::Shape(ShapeKind::Ellipse)),
    ("RING", LayerKind::Shape(ShapeKind::Ring)),
    ("POLYGON", LayerKind::Shape(ShapeKind::Polygon)),
    ("STAR", LayerKind::Shape(ShapeKind::Star)),
    ("LINE", LayerKind::Shape(ShapeKind::Line)),
    ("TEXT", LayerKind::Text),
    ("IMAGE", LayerKind::Image),
    ("PARTICLES", LayerKind::Particles),
    ("SPECTRUM", LayerKind::Spectrum),
    ("LASERS", LayerKind::Lasers),
];

pub fn kind_name(k: LayerKind) -> &'static str {
    LAYER_KINDS.iter().find(|(_, x)| *x == k).map(|(n, _)| *n).unwrap_or("LAYER")
}

const SOURCES: [&str; 12] = ["KICK", "SNARE", "BASS", "ENERGY", "BEAT PHASE", "BAR PHASE", "SECTION", "LFO", "NOISE", "CATCH", "MISS", "WORD"];

fn source_idx(s: Source) -> usize {
    match s {
        Source::Kick => 0,
        Source::Snare => 1,
        Source::Bass => 2,
        Source::Energy => 3,
        Source::BeatPhase => 4,
        Source::BarPhase => 5,
        Source::SectionProgress => 6,
        Source::Lfo(_) => 7,
        Source::Noise(_) => 8,
        Source::Catch => 9,
        Source::Miss => 10,
        Source::Word => 11,
    }
}

fn source_of(i: usize, old: Source) -> Source {
    let lfo = if let Source::Lfo(b) = old { b } else { 4.0 };
    let noise = if let Source::Noise(s) = old { s } else { 1.0 };
    match i {
        0 => Source::Kick,
        1 => Source::Snare,
        2 => Source::Bass,
        3 => Source::Energy,
        4 => Source::BeatPhase,
        5 => Source::BarPhase,
        6 => Source::SectionProgress,
        7 => Source::Lfo(lfo),
        8 => Source::Noise(noise),
        9 => Source::Catch,
        10 => Source::Miss,
        _ => Source::Word,
    }
}

const WHENS: [&str; 7] = ["AT TIME", "SECTION STARTS", "KICK", "SNARE", "WORD SUNG", "CATCH", "MISS"];
const ACTIONS: [&str; 5] = ["EFFECT", "CAMERA KICK", "PARTICLE BURST", "PULSE PROP", "FLIP LANE"];
const FXS: [&str; 7] = ["flash", "shockwave", "lasers", "strobe", "confetti", "title", "blackout"];
const SECTION_KEYS: [&str; 7] = ["intro", "calm", "build", "drop", "groove", "break", "outro"];

fn when_idx(w: &When) -> usize {
    match w {
        When::Time(_) => 0,
        When::Section(_) => 1,
        When::Kick => 2,
        When::Snare => 3,
        When::Word(_) => 4,
        When::Catch => 5,
        When::Miss => 6,
    }
}

fn action_idx(a: &Action) -> usize {
    match a {
        Action::Fx { .. } => 0,
        Action::CameraKick { .. } => 1,
        Action::Burst { .. } => 2,
        Action::Pulse { .. } => 3,
        Action::Flip { .. } => 4,
    }
}

fn trigger_summary(tr: &Trigger) -> String {
    let w = match &tr.when {
        When::Time(t) => format!("@{}", fmt_clock(*t)),
        When::Section(s) => s.to_uppercase(),
        When::Kick => "KICK".into(),
        When::Snare => "SNARE".into(),
        When::Word(w) => format!("\"{w}\""),
        When::Catch => "CATCH".into(),
        When::Miss => "MISS".into(),
    };
    let a = match &tr.then {
        Action::Fx { fx, .. } => fx.to_uppercase(),
        Action::CameraKick { .. } => "CAM KICK".into(),
        Action::Burst { .. } => "BURST".into(),
        Action::Pulse { prop, .. } => format!("PULSE {}", prop.to_uppercase()),
        Action::Flip { .. } => "FLIP".into(),
    };
    format!("{w}  >  {a}")
}

// ------------------------------------------------------------------ widgets

fn shift_down() -> bool {
    is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift)
}

fn fmt_num(v: f32, range: f32) -> String {
    if range >= 100.0 {
        format!("{v:.1}")
    } else if range >= 4.0 {
        format!("{v:.2}")
    } else {
        format!("{v:.3}")
    }
}

/// A scrubby number: drag sideways (Shift = fine), right-click resets to `def`.
#[allow(clippy::too_many_arguments)]
fn scrub(ui: &mut Ui, g: &Gfx, grab: &mut f32, key: &str, r: Rect, label: &str, v: &mut f32, (min, max, per_px, def): (f32, f32, f32, f32), acc: Color) -> bool {
    let id = crate::ui::id(key);
    let over = ui.hover(r);
    let old = *v;
    if over && ui.pressed && !ui.consumed {
        ui.consumed = true;
        ui.active = id;
        *grab = ui.mouse.x;
    }
    let on = ui.active == id && ui.down;
    if on {
        let dx = ui.mouse.x - *grab;
        *grab = ui.mouse.x;
        *v += dx * per_px * if shift_down() { 0.1 } else { 1.0 };
    }
    if over && ui.rpressed {
        *v = def;
    }
    *v = v.clamp(min, max);
    draw_rectangle(r.x, r.y, r.w, r.h, alpha(if on { BG2 } else { BG1 }, if over || on { 0.95 } else { 0.7 }));
    let k = clamp01((*v - min) / (max - min).max(1e-6));
    let (a, b) = if min < 0.0 && max > 0.0 {
        let z = clamp01(-min / (max - min));
        (z.min(k), z.max(k))
    } else {
        (0.0, k)
    };
    draw_rectangle(r.x + r.w * a, r.y + r.h - 3.0, (r.w * (b - a)).max(1.0), 3.0, alpha(acc, if on { 1.0 } else { 0.7 }));
    if !label.is_empty() {
        draw::text_t(g, F::UiSemi, label, r.x + 8.0, r.y + r.h / 2.0, 13.0, 0.08, TEXT_DIM, Align::Left);
    }
    let x = if label.is_empty() { r.x + r.w / 2.0 } else { r.x + r.w - 8.0 };
    draw::text_t(g, F::Mono, &fmt_num(*v, max - min), x, r.y + r.h / 2.0, 14.0, 0.0, if on { WHITE } else { TEXT }, if label.is_empty() { Align::Center } else { Align::Right });
    if on || over {
        ui.hot = id;
    }
    (*v - old).abs() > 1e-7
}

/// A section title in a panel.
fn heading(g: &Gfx, r: Rect, text: &str, col: Color) {
    draw::text_t(g, F::UiBold, text, r.x + 2.0, r.y + r.h / 2.0 + 2.0, 13.0, 0.28, col, Align::Left);
    draw_rectangle(r.x, r.y + r.h - 2.0, r.w, 1.0, alpha(LINE, 0.8));
}

/// A column of rows with scrolling: rows outside the panel aren't drawn or clickable.
pub(super) struct Col {
    x: f32,
    y: f32,
    w: f32,
    top: f32,
    bottom: f32,
}

impl Col {
    pub(super) fn next(&mut self, h: f32) -> Option<Rect> {
        let r = Rect::new(self.x, self.y, self.w, h);
        self.y += h + 6.0;
        (r.y >= self.top && r.y + r.h <= self.bottom).then_some(r)
    }
    pub(super) fn gap(&mut self, h: f32) {
        self.y += h;
    }
}

/// A selectable list row; returns true when clicked.
fn list_row(ui: &mut Ui, g: &Gfx, r: Rect, label: &str, sub: &str, selected: bool, col: Color) -> bool {
    let over = ui.hover(r);
    let clicked = over && ui.pressed && !ui.consumed;
    if clicked {
        ui.consumed = true;
        ui.sounds.push(Sfx::UiToggle);
    }
    draw_rectangle(r.x, r.y, r.w, r.h, alpha(if selected { col } else { BG1 }, if selected { 0.28 } else if over { 0.9 } else { 0.55 }));
    if selected {
        draw_rectangle(r.x, r.y, 3.0, r.h, col);
    }
    let lab = draw::fit(g, F::UiBold, label, 14.0, 0.06, r.w - 110.0);
    draw::text_t(g, F::UiBold, &lab, r.x + 14.0, r.y + r.h / 2.0, 14.0, 0.06, if selected { WHITE } else { TEXT }, Align::Left);
    if !sub.is_empty() {
        draw::text_t(g, F::UiSemi, sub, r.x + r.w - 10.0, r.y + r.h / 2.0, 11.0, 0.16, TEXT_FAINT, Align::Right);
    }
    clicked
}

/// Layer visibility: a dot that is filled while the layer shows.
fn eye(ui: &mut Ui, r: Rect, on: bool, col: Color) -> bool {
    let over = ui.hover(r);
    let clicked = over && ui.pressed && !ui.consumed;
    if clicked {
        ui.consumed = true;
        ui.sounds.push(Sfx::UiToggle);
    }
    let c = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
    draw_circle_lines(c.x, c.y, 7.0, 1.5, alpha(if on { col } else { TEXT_FAINT }, if over { 1.0 } else { 0.8 }));
    if on {
        draw_circle(c.x, c.y, 4.0, col);
    }
    clicked
}

/// A small square button (icons, +, arrows).
fn mini(ui: &mut Ui, g: &Gfx, r: Rect, label: &str, col: Color) -> bool {
    let over = ui.hover(r);
    let clicked = over && ui.pressed && !ui.consumed;
    if clicked {
        ui.consumed = true;
        ui.sounds.push(Sfx::UiToggle);
    }
    draw_rectangle(r.x, r.y, r.w, r.h, alpha(if over { BG2 } else { BG1 }, 0.95));
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, alpha(col, if over { 0.9 } else { 0.4 }));
    draw::text_t(g, F::UiBold, label, r.x + r.w / 2.0, r.y + r.h / 2.0, (r.h * 0.5).min(14.0), 0.06, col, Align::Center);
    clicked
}

// ------------------------------------------------------------------ outliner

impl Studio {
    /// Undo step per click / drag in a panel (dropped when nothing changed).
    fn panel_checkpoint(&mut self, ctx: &Ctx, r: Rect) {
        if (ctx.ui.pressed || ctx.ui.rpressed) && r.contains(ctx.ui.mouse) && !ctx.ui.consumed {
            self.p.checkpoint();
        }
    }

    pub(super) fn draw_outliner(&mut self, ctx: &mut Ctx, area: Rect) {
        let acc = ctx.stage.accent;
        draw_rectangle(area.x, area.y, area.w, area.h, alpha(hex(0x0a0818), 0.96));
        draw_rectangle(area.x + area.w - 2.0, area.y, 2.0, area.h, LINE);
        self.panel_checkpoint(ctx, area);
        if area.contains(ctx.ui.mouse) && ctx.ui.wheel != 0.0 {
            self.out_scroll = (self.out_scroll - ctx.ui.wheel * 40.0).max(0.0);
        }
        let mut c = Col { x: area.x + 12.0, y: area.y + 12.0 - self.out_scroll, w: area.w - 26.0, top: area.y + 4.0, bottom: area.y + area.h - 4.0 };
        let g = &ctx.gfx;
        let ui = &mut ctx.ui;

        if let Some(r) = c.next(26.0) {
            heading(g, r, "LEVEL", TEXT_DIM);
        }
        if let Some(r) = c.next(34.0) {
            if list_row(ui, g, r, "TIMING & CHARTS", "BPM", self.sel == Sel::None, acc) {
                self.sel = Sel::None;
            }
        }
        if let Some(r) = c.next(34.0) {
            let n = self.p.level.words.len();
            if list_row(ui, g, r, "LYRICS", &format!("{n} WORDS"), self.sel == Sel::Lyrics, acc) {
                self.sel = Sel::Lyrics;
            }
        }
        c.gap(8.0);
        if let Some(r) = c.next(26.0) {
            heading(g, r, "SCENE", TEXT_DIM);
        }
        for (t, sub) in [(Target::Camera, "VIEW"), (Target::Lane, "TRACK"), (Target::Stage, "BACKDROP"), (Target::Post, "SHADERS")] {
            if let Some(r) = c.next(34.0) {
                let on = matches!(&self.sel, Sel::Target(x) | Sel::Key { target: x, .. } if *x == t);
                let animated = props(&self.p, &t).is_some_and(|p| p.values().any(|tr| !tr.keys.is_empty()));
                let sub = if animated { "ANIMATED" } else { sub };
                if list_row(ui, g, r, &t.label(&self.p), sub, on, acc) {
                    self.sel = Sel::Target(t);
                }
            }
        }
        c.gap(8.0);

        // Layers, front first (the document draws them last to first).
        if let Some(r) = c.next(26.0) {
            heading(g, r, "LAYERS", TEXT_DIM);
            if mini(ui, g, Rect::new(r.x + r.w - 60.0, r.y, 60.0, 22.0), if self.add_open { "CLOSE" } else { "+ ADD" }, acc) {
                self.add_open = !self.add_open;
            }
        }
        if self.add_open {
            for row in LAYER_KINDS.chunks(3) {
                if let Some(r) = c.next(28.0) {
                    let w = (r.w - 12.0) / 3.0;
                    for (i, (name, kind)) in row.iter().enumerate() {
                        if mini(ui, g, Rect::new(r.x + i as f32 * (w + 6.0), r.y, w, r.h), name, TEXT) {
                            self.add_layer(*kind);
                        }
                    }
                }
            }
        }
        let n = self.p.level.doc.layers.len();
        if n == 0 {
            if let Some(r) = c.next(22.0) {
                draw::text_t(g, F::Ui, "No layers yet: + ADD", r.x + 4.0, r.y + 11.0, 13.0, 0.0, TEXT_FAINT, Align::Left);
            }
        }
        let mut swap: Option<(usize, usize)> = None;
        for i in (0..n).rev() {
            let Some(r) = c.next(34.0) else { continue };
            let l = &self.p.level.doc.layers[i];
            let t = Target::Layer(l.id.clone());
            let on = matches!(&self.sel, Sel::Target(x) | Sel::Key { target: x, .. } if *x == t);
            let name = if l.name.is_empty() { l.id.to_uppercase() } else { l.name.to_uppercase() };
            let hidden = l.hidden;
            let kind = kind_name(l.kind);
            let row = Rect::new(r.x + 30.0, r.y, r.w - 30.0, r.h);
            if list_row(ui, g, row, &name, kind, on, acc) {
                self.sel = Sel::Target(t);
            }
            if eye(ui, Rect::new(r.x, r.y + 5.0, 24.0, 24.0), !hidden, acc) {
                if let Some(l) = self.p.level.doc.layers.get_mut(i) {
                    l.hidden = !l.hidden;
                }
            }
            if on {
                // Reorder: up = towards the front.
                if i + 1 < n && mini(ui, g, Rect::new(row.x + row.w - 150.0, r.y + 6.0, 32.0, 22.0), "UP", TEXT) {
                    swap = Some((i, i + 1));
                }
                if i > 0 && mini(ui, g, Rect::new(row.x + row.w - 114.0, r.y + 6.0, 32.0, 22.0), "DN", TEXT) {
                    swap = Some((i, i - 1));
                }
            }
        }
        if let Some((a, b)) = swap {
            self.p.level.doc.layers.swap(a, b);
        }
        c.gap(8.0);

        if let Some(r) = c.next(26.0) {
            heading(g, r, "MODULATORS", TEXT_DIM);
            if mini(ui, g, Rect::new(r.x + r.w - 60.0, r.y, 60.0, 22.0), "+ ADD", acc) {
                let id = (1..).map(|i| format!("m{i}")).find(|id| !self.p.level.doc.modulators.iter().any(|m| m.id == *id)).unwrap_or_default();
                self.p.level.doc.modulators.push(Modulator { id, source: Source::Kick, attack: 0.0, decay: 0.25 });
                self.sel = Sel::Modulator(self.p.level.doc.modulators.len() - 1);
            }
        }
        for i in 0..self.p.level.doc.modulators.len() {
            let Some(r) = c.next(34.0) else { continue };
            let m = &self.p.level.doc.modulators[i];
            let label = m.id.to_uppercase();
            let sub = SOURCES[source_idx(m.source)];
            if list_row(ui, g, r, &label, sub, self.sel == Sel::Modulator(i), IRIS) {
                self.sel = Sel::Modulator(i);
            }
        }
        c.gap(8.0);

        if let Some(r) = c.next(26.0) {
            heading(g, r, "TRIGGERS", TEXT_DIM);
            if mini(ui, g, Rect::new(r.x + r.w - 60.0, r.y, 60.0, 22.0), "+ ADD", acc) {
                self.p.level.doc.triggers.push(Trigger { when: When::Kick, then: Action::CameraKick { shake: 6.0, zoom: 0.03 }, from: None, until: None, difficulties: Vec::new() });
                self.sel = Sel::Trigger(self.p.level.doc.triggers.len() - 1);
            }
        }
        for i in 0..self.p.level.doc.triggers.len() {
            let Some(r) = c.next(34.0) else { continue };
            let label = trigger_summary(&self.p.level.doc.triggers[i]);
            if list_row(ui, g, r, &label, "", self.sel == Sel::Trigger(i), AMBER) {
                self.sel = Sel::Trigger(i);
            }
        }
        // Clamp the scroll to the content.
        let content = c.y + self.out_scroll - area.y;
        self.out_scroll = self.out_scroll.min((content - area.h + 20.0).max(0.0));
    }

    fn add_layer(&mut self, kind: LayerKind) {
        let id = self.p.level.doc.new_id();
        let count = self.p.level.doc.layers.iter().filter(|l| l.kind == kind).count() + 1;
        let mut l = Layer { id: id.clone(), name: format!("{} {count}", kind_name(kind)), kind, ..Layer::default() };
        match kind {
            LayerKind::Text => l.text = "TEXT".into(),
            LayerKind::Shape(ShapeKind::Line) => {
                l.props.insert("h".into(), Track::constant(Value::F(6.0)));
            }
            LayerKind::Particles | LayerKind::Lasers => l.blend = Blend::Add,
            _ => {}
        }
        self.p.level.doc.layers.push(l);
        self.sel = Sel::Target(Target::Layer(id));
        self.add_open = false;
    }

    // -------------------------------------------------------------- inspector

    pub(super) fn draw_inspector(&mut self, ctx: &mut Ctx, area: Rect) {
        draw_rectangle(area.x, area.y, area.w, area.h, alpha(hex(0x0a0818), 0.96));
        draw_rectangle(area.x, area.y, 2.0, area.h, LINE);
        self.panel_checkpoint(ctx, area);
        if area.contains(ctx.ui.mouse) && ctx.ui.wheel != 0.0 {
            self.ins_scroll = (self.ins_scroll - ctx.ui.wheel * 40.0).max(0.0);
        }
        let mut c = Col { x: area.x + 16.0, y: area.y + 12.0 - self.ins_scroll, w: area.w - 30.0, top: area.y + 4.0, bottom: area.y + area.h - 4.0 };
        match self.sel.clone() {
            Sel::None => self.ins_level(ctx, &mut c),
            Sel::Lyrics => self.ins_lyrics(ctx, &mut c),
            Sel::Notes(v) => self.ins_notes(ctx, &mut c, &v),
            Sel::Target(t) => self.ins_target(ctx, &mut c, &t),
            Sel::Key { target, prop, idx } => {
                self.ins_key(ctx, &mut c, &target, &prop, idx);
                self.ins_target(ctx, &mut c, &target);
            }
            Sel::Section(i) => self.ins_section(ctx, &mut c, i),
            Sel::Word(i) => self.ins_word(ctx, &mut c, i),
            Sel::Modulator(i) => self.ins_modulator(ctx, &mut c, i),
            Sel::Trigger(i) => self.ins_trigger(ctx, &mut c, i),
        }
        let content = c.y + self.ins_scroll - area.y;
        self.ins_scroll = self.ins_scroll.min((content - area.h + 20.0).max(0.0));
    }

    /// A scrub row; returns the new value when it changed.
    pub(super) fn num(&mut self, ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, v: f32, range: (f32, f32, f32, f32)) -> Option<f32> {
        let r = c.next(30.0)?;
        let mut x = v;
        let acc = ctx.stage.accent;
        scrub(&mut ctx.ui, &ctx.gfx, &mut self.grab, key, r, label, &mut x, range, acc).then_some(x)
    }

    pub(super) fn btn(ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, primary: bool) -> bool {
        match c.next(40.0) {
            Some(r) => ctx.ui.button(&ctx.gfx, key, r, label, primary),
            None => false,
        }
    }

    /// Two buttons side by side.
    pub(super) fn btn2(ctx: &mut Ctx, c: &mut Col, keys: [(&str, &str); 2]) -> (bool, bool) {
        let Some(r) = c.next(40.0) else { return (false, false) };
        let w = (r.w - 8.0) / 2.0;
        let a = ctx.ui.button(&ctx.gfx, keys[0].0, Rect::new(r.x, r.y, w, r.h), keys[0].1, false);
        let b = ctx.ui.button(&ctx.gfx, keys[1].0, Rect::new(r.x + w + 8.0, r.y, w, r.h), keys[1].1, false);
        (a, b)
    }

    pub(super) fn cyc(ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, opts: &[&str], idx: usize) -> Option<usize> {
        let r = c.next(36.0)?;
        let mut i = idx.min(opts.len() - 1);
        ctx.ui.cycle(&ctx.gfx, key, r, label, opts, &mut i).then_some(i)
    }

    pub(super) fn note_line(ctx: &Ctx, c: &mut Col, text: &str, col: Color) {
        let lines = crate::ui::wrap_text(&ctx.gfx, F::Ui, text, 14.0, 0.0, c.w);
        for l in lines {
            if let Some(r) = c.next(16.0) {
                draw::text_t(&ctx.gfx, F::Ui, &l, r.x, r.y + 8.0, 14.0, 0.0, col, Align::Left);
            }
        }
    }

    pub(super) fn title(ctx: &Ctx, c: &mut Col, text: &str) {
        if let Some(r) = c.next(30.0) {
            heading(&ctx.gfx, r, text, ctx.stage.accent);
        }
    }

    // ---- level: timing, charts, play-test

    fn ins_level(&mut self, ctx: &mut Ctx, c: &mut Col) {
        Self::title(ctx, c, "TIMING");
        if let Some(v) = self.num(ctx, c, "lv_bpm", "BPM", self.p.level.bpm as f32, (30.0, 300.0, 0.02, self.p.entry.meta.bpm as f32)) {
            self.p.level.bpm = (v as f64 * 100.0).round() / 100.0;
        }
        if let Some(v) = self.num(ctx, c, "lv_off", "FIRST BEAT (S)", self.p.level.offset as f32, (-2.0, 4.0, 0.0005, self.p.entry.meta.offset as f32)) {
            self.p.level.offset = (v as f64 * 1000.0).round() / 1000.0;
        }
        let (tap, here) = Self::btn2(ctx, c, [("lv_tap", "TAP TEMPO  B"), ("lv_here", "SET BEAT 1 HERE")]);
        if tap {
            self.tap();
        }
        if here {
            self.p.level.offset = (self.t * 1000.0).round() / 1000.0;
        }
        c.gap(10.0);
        Self::title(ctx, c, "CHARTS");
        for d in Difficulty::WITH_ULTRA {
            let i = d.index();
            if !self.p.level.has[i] {
                continue;
            }
            if let Some(r) = c.next(26.0) {
                let notes = &self.p.level.notes[i];
                let lvl = crate::chart::rate_notes(notes, d);
                let on = d == self.diff;
                draw::text_t(&ctx.gfx, F::UiBold, d.name(), r.x, r.y + 13.0, 14.0, 0.14, if on { d.color() } else { TEXT_DIM }, Align::Left);
                draw::text_t(&ctx.gfx, F::Mono, &format!("{} BALLS  ·  LV {lvl}", notes.len()), r.x + r.w, r.y + 13.0, 14.0, 0.0, if on { WHITE } else { TEXT_DIM }, Align::Right);
            }
        }
        let gen_label = if self.confirm > 0.0 { "CLICK AGAIN TO REPLACE".to_string() } else { format!("GENERATE {}", self.diff.name()) };
        if Self::btn(ctx, c, "lv_gen", &gen_label, false) {
            self.pending.push(Do::Generate);
        }
        if Self::btn(ctx, c, "lv_test", "PLAY-TEST FROM HERE  ENTER", true) {
            self.pending.push(Do::Test);
        }
        if crate::dev::dev_machine() && Self::btn(ctx, c, "lv_export", "EXPORT .TOKI", false) {
            self.pending.push(Do::Export);
        }
        c.gap(10.0);
        Self::title(ctx, c, "SHORTCUTS");
        Self::note_line(
            ctx,
            c,
            "Space play · drag the ruler to scrub · wheel scrolls, Ctrl+wheel zooms · V select, D draw, 1-9 ball kind, G snap · arrows nudge · M mirror · K keys the selection's props · Ctrl+Z / Ctrl+Shift+Z · Ctrl+S save",
            TEXT_DIM,
        );
    }

    pub(super) fn tap(&mut self) {
        let now = get_time();
        self.taps.retain(|t| now - t < 3.0);
        self.taps.push(now);
        if self.taps.len() >= 4 {
            let span = self.taps[self.taps.len() - 1] - self.taps[0];
            let bpm = 60.0 * (self.taps.len() - 1) as f64 / span;
            self.p.checkpoint();
            self.p.level.bpm = (bpm * 10.0).round() / 10.0;
            self.say(format!("TAP TEMPO {:.1} BPM", bpm), TEXT_DIM);
        }
    }

    // ---- lyrics: style (the Whisper tools are in lyrics_panel.rs)

    fn ins_lyrics(&mut self, ctx: &mut Ctx, c: &mut Col) {
        self.lyrics_tools(ctx, c);
        c.gap(10.0);
        Self::title(ctx, c, "LYRICS ON SCREEN");
        let st = self.p.level.doc.lyrics.clone();
        let modes = ["OFF", "LINE", "WORD BY WORD"];
        let mi = match st.mode {
            LyricMode::Off => 0,
            LyricMode::Line => 1,
            LyricMode::Words => 2,
        };
        if let Some(i) = Self::cyc(ctx, c, "ly_mode", "SHOW", &modes, mi) {
            self.p.level.doc.lyrics.mode = [LyricMode::Off, LyricMode::Line, LyricMode::Words][i];
        }
        if let Some(v) = self.num(ctx, c, "ly_y", "HEIGHT", st.y, (-540.0, 540.0, 1.0, -300.0)) {
            self.p.level.doc.lyrics.y = v.round();
        }
        if let Some(v) = self.num(ctx, c, "ly_size", "SIZE", st.size, (12.0, 240.0, 0.3, 64.0)) {
            self.p.level.doc.lyrics.size = v;
        }
        if let Some(v) = self.num(ctx, c, "ly_pop", "POP", st.pop, (0.0, 2.0, 0.004, 0.5)) {
            self.p.level.doc.lyrics.pop = v;
        }
        if let Some(col) = self.color_row(ctx, c, "ly_col", "COLOUR", st.color) {
            self.p.level.doc.lyrics.color = col;
        }
        if let Some(col) = self.color_row(ctx, c, "ly_hi", "SUNG WORD", st.highlight) {
            self.p.level.doc.lyrics.highlight = col;
        }
    }

    /// Swatch + R G B A scrubs; returns the new colour when it changed.
    pub(super) fn color_row(&mut self, ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, v: [f32; 4]) -> Option<[f32; 4]> {
        let r = c.next(30.0)?;
        let g = &ctx.gfx;
        draw::text_t(g, F::UiSemi, label, r.x + 8.0, r.y + r.h / 2.0, 13.0, 0.08, TEXT_DIM, Align::Left);
        let sw = Rect::new(r.x + r.w * 0.36, r.y + 4.0, 22.0, r.h - 8.0);
        draw_rectangle(sw.x, sw.y, sw.w, sw.h, Color::new(v[0], v[1], v[2], 1.0));
        draw_rectangle_lines(sw.x, sw.y, sw.w, sw.h, 1.0, alpha(WHITE, 0.4));
        let x0 = sw.x + sw.w + 6.0;
        let w = (r.x + r.w - x0 - 9.0) / 4.0;
        let mut out = v;
        let mut changed = false;
        for (i, ch) in ["R", "G", "B", "A"].iter().enumerate() {
            let cr = Rect::new(x0 + i as f32 * (w + 3.0), r.y, w, r.h);
            let tint = [CORAL, MINT, CYAN, TEXT][i];
            changed |= scrub(&mut ctx.ui, &ctx.gfx, &mut self.grab, &format!("{key}{ch}"), cr, "", &mut out[i], (0.0, 1.0, 0.003, v[i]), tint);
        }
        changed.then_some(out)
    }

    // ---- balls

    fn ins_notes(&mut self, ctx: &mut Ctx, c: &mut Col, v: &[usize]) {
        let v: Vec<usize> = v.iter().copied().filter(|&i| i < self.notes().len()).collect();
        Self::title(ctx, c, &format!("{} BALL{}", v.len(), if v.len() == 1 { "" } else { "S" }));
        if v.is_empty() {
            Self::note_line(ctx, c, "Nothing selected. Click balls in the sequencer, Shift-click to add, drag on empty space to box-select.", TEXT_DIM);
            return;
        }
        let first = self.notes()[v[0]].clone();
        let names: Vec<&str> = KINDS.iter().map(|k| kind_label(*k)).collect();
        let ki = KINDS.iter().position(|k| *k == first.kind).unwrap_or(0);
        if let Some(i) = Self::cyc(ctx, c, "nt_kind", "KIND", &names, ki) {
            let beat = self.p.beat_len();
            for &j in &v {
                let n = &mut self.p.level.notes[self.diff.index()][j];
                n.kind = KINDS[i];
                if KINDS[i] == NoteKind::Slide && n.end_t.is_none() {
                    n.end_t = Some(n.t + beat);
                    n.end_x = Some(n.x);
                }
            }
        }
        if v.len() == 1 {
            let j = v[0];
            if let Some(t) = self.num(ctx, c, "nt_t", "TIME", first.t as f32, (0.0, self.p.duration() as f32, 0.002, first.t as f32)) {
                let d = t as f64 - first.t;
                let n = &mut self.p.level.notes[self.diff.index()][j];
                n.t = t as f64;
                if let Some(e) = n.end_t.as_mut() {
                    *e += d;
                }
            }
            if let Some(x) = self.num(ctx, c, "nt_x", "LANE POSITION", first.x, (-1.0, 1.0, 0.004, 0.0)) {
                self.p.level.notes[self.diff.index()][j].x = x;
            }
            if let (Some(et), Some(ex)) = (first.end_t, first.end_x) {
                if let Some(t) = self.num(ctx, c, "nt_et", "END TIME", et as f32, (first.t as f32, self.p.duration() as f32, 0.002, et as f32)) {
                    self.p.level.notes[self.diff.index()][j].end_t = Some(t as f64);
                }
                if let Some(x) = self.num(ctx, c, "nt_ex", "END POSITION", ex, (-1.0, 1.0, 0.004, ex)) {
                    self.p.level.notes[self.diff.index()][j].end_x = Some(x);
                }
            }
        }
        let (mirror, del) = Self::btn2(ctx, c, [("nt_mirror", "MIRROR  M"), ("nt_del", "DELETE")]);
        if mirror {
            for &j in &v {
                let n = &mut self.p.level.notes[self.diff.index()][j];
                n.x = -n.x;
                if let Some(e) = n.end_x.as_mut() {
                    *e = -*e;
                }
            }
        }
        if del {
            self.delete_selection();
        } else {
            self.sort_notes();
        }
    }

    // ---- a target's props (camera, lane, stage, post, a layer)

    fn ins_target(&mut self, ctx: &mut Ctx, c: &mut Col, t: &Target) {
        if let Target::Layer(id) = t {
            if self.p.level.doc.layer(id).is_none() {
                self.sel = Sel::None;
                return;
            }
            self.ins_layer(ctx, c, id);
        }
        Self::title(ctx, c, &format!("{}  PROPS", t.label(&self.p)));
        let specs = specs_for(&self.p, t);
        for (name, def, min, max) in specs {
            self.prop_row(ctx, c, t, name, def, min, max);
        }
    }

    fn ins_layer(&mut self, ctx: &mut Ctx, c: &mut Col, id: &str) {
        let Some(l) = self.p.level.doc.layer(id).cloned() else { return };
        Self::title(ctx, c, &format!("LAYER  {}", l.id.to_uppercase()));
        if let Some(r) = c.next(40.0) {
            let mut name = l.name.clone();
            ctx.ui.text_field_ex(&ctx.gfx, &format!("ly_name{id}"), r, "NAME", &mut name, &FieldOpts { max_chars: 40, ..FieldOpts::default() });
            if name != l.name {
                if let Some(m) = self.p.level.doc.layer_mut(id) {
                    m.name = name;
                }
            }
        }
        let names: Vec<&str> = LAYER_KINDS.iter().map(|(n, _)| *n).collect();
        let ki = LAYER_KINDS.iter().position(|(_, k)| *k == l.kind).unwrap_or(0);
        if let Some(i) = Self::cyc(ctx, c, "ly_kind", "KIND", &names, ki) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.kind = LAYER_KINDS[i].1;
            }
        }
        let si = match l.space {
            Space::Screen => 0,
            Space::Backdrop => 1,
            Space::World => 2,
        };
        if let Some(i) = Self::cyc(ctx, c, "ly_space", "SPACE", &["SCREEN", "BACKDROP", "WORLD"], si) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.space = [Space::Screen, Space::Backdrop, Space::World][i];
            }
        }
        let bi = if l.blend == Blend::Add { 1 } else { 0 };
        if let Some(i) = Self::cyc(ctx, c, "ly_blend", "BLEND", &["NORMAL", "ADD (GLOW)"], bi) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.blend = if i == 1 { Blend::Add } else { Blend::Normal };
            }
        }
        match l.kind {
            LayerKind::Text => {
                if let Some(r) = c.next(40.0) {
                    let mut text = l.text.clone();
                    ctx.ui.text_field_ex(&ctx.gfx, &format!("ly_text{id}"), r, "TEXT", &mut text, &FieldOpts { max_chars: 200, placeholder: "{lyric} {word} {title} {artist}", ..FieldOpts::default() });
                    if text != l.text {
                        if let Some(m) = self.p.level.doc.layer_mut(id) {
                            m.text = text;
                        }
                    }
                }
            }
            LayerKind::Image => {
                let pics = self.pictures();
                if pics.is_empty() {
                    Self::note_line(ctx, c, "Put a .png or .jpg in the song folder to use it here.", TEXT_DIM);
                } else {
                    let opts: Vec<&str> = pics.iter().map(|s| s.as_str()).collect();
                    let cur = pics.iter().position(|p| *p == l.asset).unwrap_or(0);
                    let picked = Self::cyc(ctx, c, "ly_asset", "PICTURE", &opts, cur);
                    let want = picked.map(|i| pics[i].clone()).or_else(|| l.asset.is_empty().then(|| pics[0].clone()));
                    if let Some(a) = want {
                        if let Some(m) = self.p.level.doc.layer_mut(id) {
                            m.asset = a;
                        }
                    }
                }
            }
            _ => {}
        }
        let dur = self.p.duration() as f32;
        if let Some(v) = self.num(ctx, c, "ly_in", "IN", l.t_in as f32, (0.0, dur, 0.005, 0.0)) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.t_in = v as f64;
            }
        }
        let out = if l.t_out < 0.0 { dur } else { l.t_out as f32 };
        if let Some(v) = self.num(ctx, c, "ly_out", "OUT", out, (0.0, dur, 0.005, dur)) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.t_out = if v >= dur - 0.01 { -1.0 } else { v as f64 };
            }
        }
        let (a, b) = Self::btn2(ctx, c, [("ly_inh", "IN = PLAYHEAD"), ("ly_outh", "OUT = PLAYHEAD")]);
        let t = self.t;
        if let Some(m) = self.p.level.doc.layer_mut(id) {
            if a {
                m.t_in = t;
            }
            if b {
                m.t_out = t;
            }
        }
        let (dup, del) = Self::btn2(ctx, c, [("ly_dup", "DUPLICATE"), ("ly_del", "DELETE LAYER")]);
        if dup {
            let mut copy = l.clone();
            copy.id = self.p.level.doc.new_id();
            copy.name = format!("{} COPY", l.name);
            let at = self.p.level.doc.layers.iter().position(|x| x.id == l.id).map(|i| i + 1).unwrap_or(self.p.level.doc.layers.len());
            let new_id = copy.id.clone();
            self.p.level.doc.layers.insert(at, copy);
            self.sel = Sel::Target(Target::Layer(new_id));
        }
        if del {
            self.p.level.doc.layers.retain(|x| x.id != l.id);
            self.sel = Sel::None;
        }
        c.gap(6.0);
    }

    /// Pictures in the song folder an image layer can show.
    fn pictures(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.p.entry.dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| {
                        let l = n.to_lowercase();
                        (l.ends_with(".png") || l.ends_with(".jpg") || l.ends_with(".jpeg")) && !l.starts_with("cover")
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    /// One prop: key diamond, value, modulator chip (+ a row per assigned modulator).
    #[allow(clippy::too_many_arguments)]
    fn prop_row(&mut self, ctx: &mut Ctx, c: &mut Col, t: &Target, name: &str, def: Value, min: f32, max: f32) {
        let Some(r) = c.next(30.0) else {
            // Keep the rows below in place even when this one is scrolled away.
            let mods = props(&self.p, t).and_then(|p| p.get(name)).map(|tr| tr.mods.len()).unwrap_or(0);
            c.gap(mods as f32 * 36.0);
            return;
        };
        let acc = ctx.stage.accent;
        let track = props(&self.p, t).and_then(|p| p.get(name)).cloned();
        let now = self.t;
        let cur = track.as_ref().map(|tr| tr.sample(now)).unwrap_or(def);
        let key_here = track.as_ref().and_then(|tr| tr.key_at(now, 1e-3));
        let animated = track.as_ref().is_some_and(|tr| !tr.keys.is_empty());
        let selected_key = matches!(&self.sel, Sel::Key { target, prop, .. } if target == t && prop == name);

        // Key toggle.
        let kr = Rect::new(r.x, r.y + 3.0, 24.0, 24.0);
        let over = ctx.ui.hover(kr);
        let p = vec2(kr.x + 12.0, kr.y + 12.0);
        if key_here.is_some() {
            draw::diamond(p, 8.0, if selected_key { WHITE } else { acc });
        } else {
            draw::diamond(p, 8.0, alpha(if animated { acc } else { TEXT_FAINT }, if over { 0.9 } else { 0.35 }));
            draw::diamond(p, 4.5, BG0);
        }
        if over && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            ctx.ui.sounds.push(Sfx::UiToggle);
            if let Some(props) = props_mut(&mut self.p, t) {
                let tr = props.entry(name.to_string()).or_insert_with(|| Track::constant(def));
                match tr.key_at(now, 1e-3) {
                    Some(k) => {
                        tr.keys.remove(k);
                    }
                    None => {
                        tr.set_key(now, cur, Ease::OutCubic, 1e-3);
                    }
                }
            }
        }

        // Value.
        let mods_names: Vec<String> = self.p.level.doc.modulators.iter().map(|m| m.id.clone()).collect();
        let vr = Rect::new(r.x + 30.0, r.y, r.w - 30.0 - 52.0, r.h);
        let label = name.to_uppercase();
        let new = match cur {
            Value::F(v) => {
                let mut x = v;
                let per_px = (max - min) / 500.0;
                let d = def.f();
                scrub(&mut ctx.ui, &ctx.gfx, &mut self.grab, &format!("pr_{}_{name}", target_key(t)), vr, &label, &mut x, (min, max, per_px, d), acc).then_some(Value::F(x))
            }
            Value::C(col) => {
                let mut sub = Col { x: vr.x, y: vr.y, w: vr.w, top: vr.y - 1.0, bottom: vr.y + vr.h + 1.0 };
                self.color_row(ctx, &mut sub, &format!("pr_{}_{name}", target_key(t)), &label, col).map(Value::C)
            }
        };
        if let Some(v) = new {
            if let Some(props) = props_mut(&mut self.p, t) {
                let tr = props.entry(name.to_string()).or_insert_with(|| Track::constant(def));
                if tr.keys.is_empty() {
                    tr.base = v;
                } else {
                    let ease = tr.key_at(now, 1e-3).map(|k| tr.keys[k].ease).unwrap_or(Ease::OutCubic);
                    tr.set_key(now, v, ease, 1e-3);
                }
            }
        }

        // Modulator chip: cycles none → m1 → m2 … → none.
        let mr = Rect::new(r.x + r.w - 46.0, r.y + 3.0, 46.0, 24.0);
        let first = track.as_ref().and_then(|tr| tr.mods.first()).map(|m| m.id.clone());
        let label = first.as_ref().map(|m| m.to_uppercase()).unwrap_or_else(|| "MOD".into());
        if mini(&mut ctx.ui, &ctx.gfx, mr, &label, if first.is_some() { IRIS } else { TEXT_FAINT }) {
            if mods_names.is_empty() {
                self.say("ADD A MODULATOR FIRST (OUTLINER)", AMBER);
            } else if let Some(props) = props_mut(&mut self.p, t) {
                let tr = props.entry(name.to_string()).or_insert_with(|| Track::constant(def));
                let next = match &first {
                    None => Some(mods_names[0].clone()),
                    Some(id) => mods_names.iter().position(|m| m == id).and_then(|i| mods_names.get(i + 1)).cloned(),
                };
                tr.mods.clear();
                if let Some(id) = next {
                    let amount = if matches!(def, Value::C(_)) { 0.5 } else { (max - min) * 0.1 };
                    tr.mods.push(ModRef { id, amount });
                }
            }
        }
        // Amount per assigned modulator.
        let mods = track.map(|tr| tr.mods).unwrap_or_default();
        for (i, m) in mods.iter().enumerate() {
            let range = if matches!(def, Value::C(_)) { 1.0 } else { max - min };
            let key = format!("pm_{}_{name}_{i}", target_key(t));
            if let Some(a) = self.num(ctx, c, &key, &format!("   {} AMOUNT", m.id.to_uppercase()), m.amount, (-range, range, range / 500.0, 0.0)) {
                if let Some(mr) = props_mut(&mut self.p, t).and_then(|p| p.get_mut(name)).and_then(|tr| tr.mods.get_mut(i)) {
                    mr.amount = a;
                }
            }
        }
    }

    // ---- a selected key

    fn ins_key(&mut self, ctx: &mut Ctx, c: &mut Col, t: &Target, prop: &str, idx: usize) {
        let Some(key) = props(&self.p, t).and_then(|p| p.get(prop)).and_then(|tr| tr.keys.get(idx)).copied() else {
            self.sel = Sel::Target(t.clone());
            return;
        };
        Self::title(ctx, c, &format!("KEY  {} · {}", t.label(&self.p), prop.to_uppercase()));
        let names: Vec<&str> = Ease::NAMED.iter().map(|e| e.name()).collect();
        let ei = Ease::NAMED.iter().position(|e| *e == key.ease).unwrap_or(0);
        if let Some(i) = Self::cyc(ctx, c, "key_ease", "EASE TO NEXT", &names, ei) {
            if let Some(k) = props_mut(&mut self.p, t).and_then(|p| p.get_mut(prop)).and_then(|tr| tr.keys.get_mut(idx)) {
                k.ease = Ease::NAMED[i];
            }
        }
        // The easing curve.
        if let Some(r) = c.next(70.0) {
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(BG1, 0.7));
            let ease = key.ease;
            let n = 48;
            let pt = |i: usize| {
                let k = i as f32 / n as f32;
                vec2(r.x + 8.0 + k * (r.w - 16.0), r.y + r.h - 8.0 - ease.apply(k) * (r.h - 16.0))
            };
            for i in 0..n {
                let (a, b) = (pt(i), pt(i + 1));
                draw_line(a.x, a.y, b.x, b.y, 2.0, ctx.stage.accent);
            }
        }
        if let Some(v) = self.num(ctx, c, "key_t", "TIME", key.t as f32, (0.0, self.p.duration() as f32, 0.002, key.t as f32)) {
            if let Some(tr) = props_mut(&mut self.p, t).and_then(|p| p.get_mut(prop)) {
                tr.keys[idx].t = v as f64;
                let moved = tr.keys[idx];
                tr.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
                let ni = tr.keys.iter().position(|k| *k == moved).unwrap_or(idx);
                self.sel = Sel::Key { target: t.clone(), prop: prop.to_string(), idx: ni };
            }
        }
        let (go, del) = Self::btn2(ctx, c, [("key_go", "GO TO KEY"), ("key_del", "DELETE KEY")]);
        if go {
            self.pending.push(Do::Seek(key.t));
        }
        if del {
            self.delete_selection();
        }
        c.gap(8.0);
    }

    // ---- sections

    fn ins_section(&mut self, ctx: &mut Ctx, c: &mut Col, i: usize) {
        let Some(part) = self.p.level.show.parts.get(i).cloned() else {
            self.sel = Sel::None;
            return;
        };
        Self::title(ctx, c, "SECTION");
        let names: Vec<&str> = timeline::SECTIONS.iter().map(|s| timeline::section_name(*s)).collect();
        let si = timeline::SECTIONS.iter().position(|s| *s == part.section).unwrap_or(0);
        if let Some(k) = Self::cyc(ctx, c, "sec_kind", "TYPE", &names, si) {
            self.p.level.show.parts[i].section = timeline::SECTIONS[k];
        }
        Self::note_line(ctx, c, &format!("{}  →  {}   ({:.1} s)", fmt_clock(part.t), fmt_clock(part.end), part.end - part.t), TEXT);
        Self::note_line(ctx, c, "The section type drives the built-in look (calm, build-up, drop …) and SECTION triggers. Drag edges in the sequencer, double-click to split, right-click to change the type.", TEXT_DIM);
        let (split, merge) = Self::btn2(ctx, c, [("sec_split", "SPLIT AT PLAYHEAD"), ("sec_merge", "MERGE WITH LEFT")]);
        if split && self.t > part.t + 0.2 && self.t < part.end - 0.2 {
            let at = self.t;
            self.p.level.show.parts[i].end = at;
            self.p.level.show.parts.insert(i + 1, crate::show::Part { t: at, end: part.end, section: part.section });
        }
        if merge && i > 0 {
            let end = self.p.level.show.parts[i].end;
            self.p.level.show.parts[i - 1].end = end;
            self.p.level.show.parts.remove(i);
            self.sel = Sel::Section(i - 1);
        }
    }

    // ---- a sung word

    fn ins_word(&mut self, ctx: &mut Ctx, c: &mut Col, i: usize) {
        let Some(w) = self.p.level.words.get(i).cloned() else {
            self.sel = Sel::Lyrics;
            return;
        };
        Self::title(ctx, c, "WORD");
        if let Some(r) = c.next(40.0) {
            let mut text = w.w.clone();
            ctx.ui.text_field_ex(&ctx.gfx, &format!("wd_{i}"), r, "WORD", &mut text, &FieldOpts { max_chars: 40, ..FieldOpts::default() });
            if text != w.w {
                self.p.level.words[i].w = text;
            }
        }
        let dur = self.p.duration() as f32;
        if let Some(v) = self.num(ctx, c, "wd_t", "START", w.t as f32, (0.0, dur, 0.002, w.t as f32)) {
            let len = w.e - w.t;
            self.p.level.words[i].t = v as f64;
            self.p.level.words[i].e = v as f64 + len;
        }
        if let Some(v) = self.num(ctx, c, "wd_e", "END", w.e as f32, (w.t as f32 + 0.02, dur, 0.002, w.e as f32)) {
            self.p.level.words[i].e = v as f64;
        }
        if let Some(v) = self.num(ctx, c, "wd_l", "LINE", w.l as f32, (0.0, 999.0, 0.05, w.l as f32)) {
            self.p.level.words[i].l = v.round() as u32;
        }
        if let Some(r) = c.next(36.0) {
            let mut b = w.b;
            if ctx.ui.toggle(&ctx.gfx, "wd_b", r, "BACKING VOCAL", &mut b) {
                self.p.level.words[i].b = b;
            }
        }
        let (start, del) = Self::btn2(ctx, c, [("wd_here", "START = PLAYHEAD"), ("wd_del", "DELETE WORD")]);
        if start {
            let len = w.e - w.t;
            self.p.level.words[i].t = self.t;
            self.p.level.words[i].e = self.t + len;
        }
        if del {
            self.delete_selection();
        }
    }

    // ---- modulators

    fn ins_modulator(&mut self, ctx: &mut Ctx, c: &mut Col, i: usize) {
        let Some(m) = self.p.level.doc.modulators.get(i).cloned() else {
            self.sel = Sel::None;
            return;
        };
        Self::title(ctx, c, &format!("MODULATOR  {}", m.id.to_uppercase()));
        if let Some(k) = Self::cyc(ctx, c, "md_src", "SOURCE", &SOURCES, source_idx(m.source)) {
            self.p.level.doc.modulators[i].source = source_of(k, m.source);
        }
        match m.source {
            Source::Lfo(b) => {
                if let Some(v) = self.num(ctx, c, "md_lfo", "PERIOD (BEATS)", b, (0.25, 64.0, 0.02, 4.0)) {
                    self.p.level.doc.modulators[i].source = Source::Lfo(v);
                }
            }
            Source::Noise(s) => {
                if let Some(v) = self.num(ctx, c, "md_noise", "SPEED", s, (0.05, 20.0, 0.01, 1.0)) {
                    self.p.level.doc.modulators[i].source = Source::Noise(v);
                }
            }
            _ => {}
        }
        if let Some(v) = self.num(ctx, c, "md_a", "ATTACK (S)", m.attack, (0.0, 2.0, 0.001, 0.0)) {
            self.p.level.doc.modulators[i].attack = v;
        }
        if let Some(v) = self.num(ctx, c, "md_d", "DECAY (S)", m.decay, (0.0, 4.0, 0.002, 0.25)) {
            self.p.level.doc.modulators[i].decay = v;
        }
        let users: Vec<String> = self.mod_users(&m.id);
        Self::note_line(ctx, c, &if users.is_empty() { "Not used yet: press MOD next to a prop to assign it.".to_string() } else { format!("Drives: {}", users.join(", ")) }, TEXT_DIM);
        if Self::btn(ctx, c, "md_del", "DELETE MODULATOR", false) {
            self.delete_selection();
        }
    }

    fn mod_users(&self, id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut targets = vec![Target::Camera, Target::Lane, Target::Stage, Target::Post];
        targets.extend(self.p.level.doc.layers.iter().map(|l| Target::Layer(l.id.clone())));
        for t in targets {
            if let Some(p) = props(&self.p, &t) {
                for (name, tr) in p {
                    if tr.mods.iter().any(|m| m.id == id) {
                        out.push(format!("{} {}", t.label(&self.p), name.to_uppercase()));
                    }
                }
            }
        }
        out
    }

    // ---- triggers

    fn ins_trigger(&mut self, ctx: &mut Ctx, c: &mut Col, i: usize) {
        let Some(tr) = self.p.level.doc.triggers.get(i).cloned() else {
            self.sel = Sel::None;
            return;
        };
        Self::title(ctx, c, "TRIGGER");
        if let Some(k) = Self::cyc(ctx, c, "tg_when", "WHEN", &WHENS, when_idx(&tr.when)) {
            self.p.level.doc.triggers[i].when = match k {
                0 => When::Time(self.t),
                1 => When::Section("drop".into()),
                2 => When::Kick,
                3 => When::Snare,
                4 => When::Word("*".into()),
                5 => When::Catch,
                _ => When::Miss,
            };
        }
        match &tr.when {
            When::Time(at) => {
                if let Some(v) = self.num(ctx, c, "tg_t", "AT", *at as f32, (0.0, self.p.duration() as f32, 0.002, *at as f32)) {
                    self.p.level.doc.triggers[i].when = When::Time(v as f64);
                }
                if Self::btn(ctx, c, "tg_th", "AT = PLAYHEAD", false) {
                    self.p.level.doc.triggers[i].when = When::Time(self.t);
                }
            }
            When::Section(s) => {
                let si = SECTION_KEYS.iter().position(|k| k == s).unwrap_or(3);
                let names: Vec<&str> = timeline::SECTIONS.iter().map(|s| timeline::section_name(*s)).collect();
                if let Some(k) = Self::cyc(ctx, c, "tg_sec", "SECTION", &names, si) {
                    self.p.level.doc.triggers[i].when = When::Section(SECTION_KEYS[k].into());
                }
            }
            When::Word(w) => {
                if let Some(r) = c.next(40.0) {
                    let mut text = w.clone();
                    ctx.ui.text_field_ex(&ctx.gfx, &format!("tg_word{i}"), r, "WORD (* = ANY)", &mut text, &FieldOpts { max_chars: 40, ..FieldOpts::default() });
                    if text != *w {
                        self.p.level.doc.triggers[i].when = When::Word(text);
                    }
                }
            }
            _ => {}
        }
        c.gap(6.0);
        if let Some(k) = Self::cyc(ctx, c, "tg_then", "DO", &ACTIONS, action_idx(&tr.then)) {
            let first_particles = self.p.level.doc.layers.iter().find(|l| l.kind == LayerKind::Particles).map(|l| l.id.clone()).unwrap_or_default();
            self.p.level.doc.triggers[i].then = match k {
                0 => Action::Fx { fx: "flash".into(), dur: 0.3 },
                1 => Action::CameraKick { shake: 6.0, zoom: 0.03 },
                2 => Action::Burst { layer: first_particles, count: 30 },
                3 => Action::Pulse { target: "camera".into(), prop: "zoom".into(), delta: 0.08, dur: 0.25 },
                _ => Action::Flip { dur: 2.0 },
            };
        }
        match tr.then.clone() {
            Action::Fx { fx, dur } => {
                let fi = FXS.iter().position(|f| *f == fx).unwrap_or(0);
                let up: Vec<String> = FXS.iter().map(|f| f.to_uppercase()).collect();
                let names: Vec<&str> = up.iter().map(|s| s.as_str()).collect();
                if let Some(k) = Self::cyc(ctx, c, "tg_fx", "EFFECT", &names, fi) {
                    self.p.level.doc.triggers[i].then = Action::Fx { fx: FXS[k].into(), dur };
                }
                if let Some(v) = self.num(ctx, c, "tg_fxd", "LENGTH (S)", dur as f32, (0.05, 10.0, 0.005, 0.3)) {
                    self.p.level.doc.triggers[i].then = Action::Fx { fx, dur: v as f64 };
                }
            }
            Action::CameraKick { shake, zoom } => {
                if let Some(v) = self.num(ctx, c, "tg_sh", "SHAKE", shake, (0.0, 60.0, 0.05, 6.0)) {
                    self.p.level.doc.triggers[i].then = Action::CameraKick { shake: v, zoom };
                }
                if let Some(v) = self.num(ctx, c, "tg_zm", "ZOOM PUNCH", zoom, (-0.5, 0.5, 0.0005, 0.03)) {
                    self.p.level.doc.triggers[i].then = Action::CameraKick { shake, zoom: v };
                }
            }
            Action::Burst { layer, count } => {
                let ids: Vec<String> = self.p.level.doc.layers.iter().filter(|l| l.kind == LayerKind::Particles).map(|l| l.id.clone()).collect();
                if ids.is_empty() {
                    Self::note_line(ctx, c, "Add a PARTICLES layer to burst.", AMBER);
                } else {
                    let labels: Vec<String> = ids.iter().map(|id| Target::Layer(id.clone()).label(&self.p)).collect();
                    let names: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                    let li = ids.iter().position(|x| *x == layer).unwrap_or(0);
                    if let Some(k) = Self::cyc(ctx, c, "tg_bl", "LAYER", &names, li) {
                        self.p.level.doc.triggers[i].then = Action::Burst { layer: ids[k].clone(), count };
                    } else if layer.is_empty() {
                        self.p.level.doc.triggers[i].then = Action::Burst { layer: ids[0].clone(), count };
                    }
                }
                if let Some(v) = self.num(ctx, c, "tg_bc", "COUNT", count as f32, (1.0, 500.0, 0.5, 30.0)) {
                    if let Action::Burst { count, .. } = &mut self.p.level.doc.triggers[i].then {
                        *count = v.round() as u32;
                    }
                }
            }
            Action::Pulse { target, prop, delta, dur } => {
                let mut targets = vec![Target::Camera, Target::Lane, Target::Stage, Target::Post];
                targets.extend(self.p.level.doc.layers.iter().map(|l| Target::Layer(l.id.clone())));
                let labels: Vec<String> = targets.iter().map(|t| t.label(&self.p)).collect();
                let names: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                let cur_t = target_from_key(&target);
                let ti = targets.iter().position(|t| *t == cur_t).unwrap_or(0);
                if let Some(k) = Self::cyc(ctx, c, "tg_pt", "TARGET", &names, ti) {
                    let specs = specs_for(&self.p, &targets[k]);
                    let first = specs.iter().find(|s| matches!(s.1, Value::F(_))).map(|s| s.0).unwrap_or("opacity");
                    self.p.level.doc.triggers[i].then = Action::Pulse { target: target_key(&targets[k]), prop: first.into(), delta, dur };
                }
                let specs: Vec<PropSpec> = specs_for(&self.p, &cur_t).into_iter().filter(|s| matches!(s.1, Value::F(_))).collect();
                if !specs.is_empty() {
                    let up: Vec<String> = specs.iter().map(|s| s.0.to_uppercase()).collect();
                    let names: Vec<&str> = up.iter().map(|s| s.as_str()).collect();
                    let pi = specs.iter().position(|s| s.0 == prop).unwrap_or(0);
                    if let Some(k) = Self::cyc(ctx, c, "tg_pp", "PROP", &names, pi) {
                        if let Action::Pulse { prop, .. } = &mut self.p.level.doc.triggers[i].then {
                            *prop = specs[k].0.into();
                        }
                    }
                    let range = specs.get(pi).map(|s| s.3 - s.2).unwrap_or(1.0);
                    if let Some(v) = self.num(ctx, c, "tg_pd", "BY", delta, (-range, range, range / 500.0, 0.0)) {
                        if let Action::Pulse { delta, .. } = &mut self.p.level.doc.triggers[i].then {
                            *delta = v;
                        }
                    }
                }
                if let Some(v) = self.num(ctx, c, "tg_pdur", "LENGTH (S)", dur as f32, (0.02, 8.0, 0.004, 0.25)) {
                    if let Action::Pulse { dur, .. } = &mut self.p.level.doc.triggers[i].then {
                        *dur = v as f64;
                    }
                }
            }
            Action::Flip { dur } => {
                if let Some(v) = self.num(ctx, c, "tg_fl", "LENGTH (S)", dur as f32, (0.2, 30.0, 0.01, 2.0)) {
                    self.p.level.doc.triggers[i].then = Action::Flip { dur: v as f64 };
                }
                Self::note_line(ctx, c, "Keep the lane clear of balls while it's flipped.", TEXT_DIM);
            }
        }
        c.gap(6.0);
        // Window and difficulties.
        let windowed = tr.from.is_some() || tr.until.is_some();
        if let Some(r) = c.next(36.0) {
            let mut on = windowed;
            if ctx.ui.toggle(&ctx.gfx, "tg_win", r, "ONLY IN A TIME WINDOW", &mut on) {
                let t = &mut self.p.level.doc.triggers[i];
                if on {
                    t.from = Some(self.t);
                    t.until = Some(self.t + 8.0);
                } else {
                    t.from = None;
                    t.until = None;
                }
            }
        }
        if windowed {
            let dur = self.p.duration() as f32;
            let (f, u) = (tr.from.unwrap_or(0.0) as f32, tr.until.unwrap_or(dur as f64) as f32);
            if let Some(v) = self.num(ctx, c, "tg_from", "FROM", f, (0.0, dur, 0.005, f)) {
                self.p.level.doc.triggers[i].from = Some(v as f64);
            }
            if let Some(v) = self.num(ctx, c, "tg_until", "UNTIL", u, (0.0, dur, 0.005, u)) {
                self.p.level.doc.triggers[i].until = Some(v as f64);
            }
        }
        if let Some(r) = c.next(32.0) {
            let w = (r.w - 16.0) / 5.0;
            for (k, d) in Difficulty::WITH_ULTRA.iter().enumerate() {
                let key = d.name().to_lowercase();
                let on = tr.difficulties.is_empty() || tr.difficulties.contains(&key);
                if ctx.ui.chip(&ctx.gfx, &format!("tg_d{k}"), Rect::new(r.x + k as f32 * (w + 4.0), r.y, w, r.h), &d.name()[..1], on, d.color()) {
                    let ds = &mut self.p.level.doc.triggers[i].difficulties;
                    if ds.is_empty() {
                        *ds = Difficulty::WITH_ULTRA.iter().map(|d| d.name().to_lowercase()).collect();
                    }
                    if let Some(p) = ds.iter().position(|x| *x == key) {
                        ds.remove(p);
                    } else {
                        ds.push(key);
                    }
                    if ds.len() == Difficulty::WITH_ULTRA.len() {
                        ds.clear();
                    }
                }
            }
        }
        if Self::btn(ctx, c, "tg_del", "DELETE TRIGGER", false) {
            self.delete_selection();
        }
    }
}
