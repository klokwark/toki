//! The Studio's docks. Left: Scene (level, lyrics, camera / lane / stage / post, layers,
//! modulators, triggers), Balls (searchable list), History (the undo stack). Right: Inspector
//! (whatever is selected), Validate, Stats.
//!
//! Numbers are scrubby fields (drag sideways, Shift fine, double-click to type, right-click
//! resets). The diamond left of a prop keys it at the playhead (filled = a key here, outlined =
//! animated elsewhere); once a prop has keys, editing it at the playhead adds or moves a key
//! there. The MOD chip right of a prop assigns a modulator.

use super::icons::{self, Icon};
use super::kit::{self, hair, Num, FIELD, HAIR, HAIR_HI, PANEL, PANEL_HI, ROW};
use super::*;
use crate::ui::id as uid;
use toki_level::doc::{self, Action, Blend, Ease, LayerKind, LyricMode, ModRef, PropSpec, Props, ShapeKind, Source, Space, Track, Trigger, Value, When};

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

/// Sets a prop the way the inspector and the gizmos do: with keys, it keys at `at` (keeping
/// that key's ease); without, it changes the base value.
pub fn set_prop(p: &mut Project, t: &Target, name: &str, v: Value, at: f64) {
    let def = default_value(p, t, name);
    if let Some(props) = props_mut(p, t) {
        let tr = props.entry(name.to_string()).or_insert_with(|| Track::constant(def));
        if tr.keys.is_empty() {
            tr.base = v;
        } else {
            let ease = tr.key_at(at, 1e-3).map(|k| tr.keys[k].ease).unwrap_or(Ease::OutCubic);
            tr.set_key(at, v, ease, 1e-3);
        }
    }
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

/// Layer kinds, with English names and icons (the UI shows `kind_name`).
pub const LAYER_KINDS: [(&str, LayerKind, Icon); 11] = [
    ("Rectangle", LayerKind::Shape(ShapeKind::Rect), Icon::Shape),
    ("Ellipse", LayerKind::Shape(ShapeKind::Ellipse), Icon::Ball),
    ("Ring", LayerKind::Shape(ShapeKind::Ring), Icon::Ring),
    ("Polygon", LayerKind::Shape(ShapeKind::Polygon), Icon::Shape),
    ("Star", LayerKind::Shape(ShapeKind::Star), Icon::Star),
    ("Line", LayerKind::Shape(ShapeKind::Line), Icon::Minus),
    ("Text", LayerKind::Text, Icon::Text),
    ("Picture", LayerKind::Image, Icon::Image),
    ("Particles", LayerKind::Particles, Icon::Particles),
    ("Spectrum", LayerKind::Spectrum, Icon::Spectrum),
    ("Lasers", LayerKind::Lasers, Icon::Laser),
];

/// A layer kind's name in the player's language.
pub fn kind_name(k: LayerKind) -> &'static str {
    match k {
        LayerKind::Shape(ShapeKind::Rect) => t!("editor.layer_kind.rect"),
        LayerKind::Shape(ShapeKind::Ellipse) => t!("editor.layer_kind.ellipse"),
        LayerKind::Shape(ShapeKind::Ring) => t!("editor.layer_kind.ring"),
        LayerKind::Shape(ShapeKind::Polygon) => t!("editor.layer_kind.polygon"),
        LayerKind::Shape(ShapeKind::Star) => t!("editor.layer_kind.star"),
        LayerKind::Shape(ShapeKind::Line) => t!("editor.layer_kind.line"),
        LayerKind::Text => t!("editor.layer_kind.text"),
        LayerKind::Image => t!("editor.layer_kind.image"),
        LayerKind::Particles => t!("editor.layer_kind.particles"),
        LayerKind::Spectrum => t!("editor.layer_kind.spectrum"),
        LayerKind::Lasers => t!("editor.layer_kind.lasers"),
    }
}

fn kind_icon(k: LayerKind) -> Icon {
    LAYER_KINDS.iter().find(|(_, x, _)| *x == k).map(|(_, _, i)| *i).unwrap_or(Icon::Layers)
}

/// Modulator sources, in `source_idx` order.
fn sources() -> [&'static str; 12] {
    [
        t!("editor.source.kick"),
        t!("editor.source.snare"),
        t!("editor.source.bass"),
        t!("editor.source.energy"),
        t!("editor.source.beat_phase"),
        t!("editor.source.bar_phase"),
        t!("editor.source.section_progress"),
        t!("editor.source.lfo"),
        t!("editor.source.noise"),
        t!("editor.source.catch"),
        t!("editor.source.miss"),
        t!("editor.source.word"),
    ]
}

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

/// Trigger conditions, in `when_idx` order.
fn whens() -> [&'static str; 7] {
    [
        t!("editor.when.time"),
        t!("editor.when.section"),
        t!("editor.when.kick"),
        t!("editor.when.snare"),
        t!("editor.when.word"),
        t!("editor.when.catch"),
        t!("editor.when.miss"),
    ]
}

/// Trigger actions, in `action_idx` order.
fn actions() -> [&'static str; 5] {
    [t!("editor.action.fx"), t!("editor.action.camera_kick"), t!("editor.action.burst"), t!("editor.action.pulse"), t!("editor.action.flip")]
}

/// The show's effects (names as level.json writes them) and their names in the UI.
const FXS: [&str; 7] = ["flash", "shockwave", "lasers", "strobe", "confetti", "title", "blackout"];
fn fx_names() -> [&'static str; 7] {
    [t!("editor.fx.flash"), t!("editor.fx.shockwave"), t!("editor.fx.lasers"), t!("editor.fx.strobe"), t!("editor.fx.confetti"), t!("editor.fx.title"), t!("editor.fx.blackout")]
}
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

fn trigger_summary(tr: &Trigger) -> (String, String) {
    let w = match &tr.when {
        When::Time(t) => t!("editor.trig.at", time = fmt_clock(*t)),
        When::Section(s) => {
            let name = SECTION_KEYS.iter().position(|k| k.eq_ignore_ascii_case(s)).map(|i| timeline::section_name(timeline::SECTIONS[i]).to_string()).unwrap_or_else(|| crate::i18n::upper(s));
            t!("editor.trig.section", section = name)
        }
        When::Kick => t!("editor.source.kick").into(),
        When::Snare => t!("editor.source.snare").into(),
        When::Word(w) => t!("editor.trig.word", word = w),
        When::Catch => t!("editor.source.catch").into(),
        When::Miss => t!("editor.source.miss").into(),
    };
    let a = match &tr.then {
        Action::Fx { fx, .. } => FXS.iter().position(|f| f == fx).map(|i| fx_names()[i].to_string()).unwrap_or_else(|| fx.clone()),
        Action::CameraKick { .. } => t!("editor.action.camera_kick").into(),
        Action::Burst { .. } => t!("editor.trig.burst").into(),
        Action::Pulse { prop, .. } => t!("editor.trig.pulse", prop = prop_label(prop)),
        Action::Flip { .. } => t!("editor.trig.flip").into(),
    };
    (w, a)
}

// ------------------------------------------------------------------ layout helper

/// A column of rows with scrolling: rows outside the panel aren't drawn or clickable.
pub(super) struct Col {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Col {
    pub(super) fn next(&mut self, h: f32) -> Option<Rect> {
        let r = Rect::new(self.x, self.y, self.w, h);
        self.y += h + 4.0;
        (r.y >= self.top && r.y + r.h <= self.bottom).then_some(r)
    }
    pub(super) fn gap(&mut self, h: f32) {
        self.y += h;
    }
    /// The rect `next` would give, without taking it.
    pub(super) fn peek(&self, h: f32) -> Option<Rect> {
        let r = Rect::new(self.x, self.y, self.w, h);
        (r.y >= self.top && r.y + r.h <= self.bottom).then_some(r)
    }
}

thread_local! {
    /// Rows drawn this frame by label (the demo director's anchors).
    static ROWS: std::cell::RefCell<Vec<(String, Rect)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Takes the rows drawn since the last call.
pub fn take_rows() -> Vec<(String, Rect)> {
    ROWS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

/// A selectable list row; returns (clicked, right-clicked).
#[allow(clippy::too_many_arguments)]
fn list_row(ui: &mut crate::ui::Ui, g: &crate::gfx::Gfx, r: Rect, icon: Option<Icon>, label: &str, sub: &str, selected: bool, acc: Color) -> (bool, bool) {
    ROWS.with(|rows| rows.borrow_mut().push((format!("row:{label}"), r)));
    let over = ui.hover(r);
    let clicked = over && ui.pressed && !ui.consumed;
    let rclicked = over && ui.rpressed;
    if clicked {
        ui.consumed = true;
    }
    if selected {
        draw_rectangle(r.x, r.y, r.w, r.h, alpha(acc, 0.22));
        draw_rectangle(r.x, r.y, 2.0, r.h, acc);
    } else if over {
        draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HI);
    }
    let mut x = r.x + 10.0;
    if let Some(i) = icon {
        icons::draw(i, vec2(x + 7.0, r.y + r.h / 2.0), 15.0, if selected { brighten(acc, 0.3) } else { TEXT_DIM });
        x += 22.0;
    }
    let sub_w = if sub.is_empty() { 0.0 } else { draw::measure(g, F::Ui, sub, 12.0, 0.0) + 14.0 };
    let lab = draw::fit(g, F::UiSemi, label, 14.0, 0.02, r.x + r.w - x - sub_w - 6.0);
    draw::text_t(g, F::UiSemi, &lab, x, r.y + r.h / 2.0 + 1.0, 14.0, 0.02, if selected { WHITE } else { TEXT }, Align::Left);
    if !sub.is_empty() {
        draw::text_t(g, F::Ui, sub, r.x + r.w - 8.0, r.y + r.h / 2.0 + 1.0, 12.0, 0.0, TEXT_FAINT, Align::Right);
    }
    (clicked, rclicked)
}

const LAYER_MENU: &str = "outliner_add_layer";
const ROW_MENU: &str = "outliner_row_menu";

impl Studio {
    /// One undo step per click / drag in a dock (dropped when nothing changed).
    fn dock_checkpoint(&mut self, ctx: &Ctx, r: Rect) {
        if (ctx.ui.pressed || ctx.ui.rpressed) && r.contains(ctx.ui.mouse) && !ctx.ui.consumed {
            self.p.checkpoint();
        }
    }

    // ============================================================== left dock

    pub(super) fn draw_left(&mut self, ctx: &mut Ctx, r: Rect) {
        kit::panel(r);
        let tabs = Rect::new(r.x, r.y, r.w, 36.0);
        draw_rectangle(tabs.x, tabs.y, tabs.w, tabs.h, kit::PANEL_HEAD);
        let mut t = self.left_tab;
        if self.kit.tabs(&mut ctx.ui, &ctx.gfx, "left_tabs", tabs, &[(Icon::Layers, t!("editor.dock.scene")), (Icon::Ball, t!("editor.dock.balls")), (Icon::History, t!("editor.dock.history"))], &mut t) {
            self.left_tab = t;
            self.out_scroll = 0.0;
        }
        let body = Rect::new(r.x, tabs.y + tabs.h, r.w, r.h - tabs.h);
        if self.left_tab == 0 {
            self.dock_checkpoint(ctx, body);
        }
        match self.left_tab {
            0 => self.draw_outliner(ctx, body),
            1 => self.draw_ball_list(ctx, body),
            _ => self.draw_history(ctx, body),
        }
    }

    fn draw_outliner(&mut self, ctx: &mut Ctx, area: Rect) {
        let acc = ctx.stage.accent;
        // Menus picked last frame.
        if let Some(i) = self.kit.menu_pick(uid(LAYER_MENU)) {
            if let Some((_, k, _)) = LAYER_KINDS.get(i as usize) {
                self.add_layer(*k);
            }
        }
        if let Some(i) = self.kit.menu_pick(uid(ROW_MENU)) {
            self.row_menu_action(i);
        }
        let mut c = Col { x: area.x + 8.0, y: area.y + 8.0 - self.out_scroll, w: area.w - 18.0, top: area.y + 2.0, bottom: area.y + area.h - 2.0 };
        // LEVEL
        let mut open = self.is_open("o_level", true);
        if let Some(r) = c.next(26.0) {
            if self.kit.section(&mut ctx.ui, &ctx.gfx, "o_level", r, t!("editor.out.level"), &mut open) {
                self.open.insert("o_level", open);
            }
        }
        if open {
            if let Some(r) = c.next(ROW) {
                let (cl, _) = list_row(&mut ctx.ui, &ctx.gfx, r, Some(Icon::Gear), t!("editor.out.timing"), &format!("{:.0} BPM", self.p.level.bpm), self.sel == Sel::None, acc);
                if cl {
                    self.sel = Sel::None;
                    self.right_tab = 0;
                }
            }
            if let Some(r) = c.next(ROW) {
                let (cl, _) = list_row(&mut ctx.ui, &ctx.gfx, r, Some(Icon::Mic), t!("editor.out.lyrics"), &tn!("editor.out.words", self.p.level.words.len()), self.sel == Sel::Lyrics, acc);
                if cl {
                    self.sel = Sel::Lyrics;
                    self.right_tab = 0;
                }
            }
        }
        c.gap(6.0);
        // SCENE
        let mut open = self.is_open("o_scene", true);
        if let Some(r) = c.next(26.0) {
            if self.kit.section(&mut ctx.ui, &ctx.gfx, "o_scene", r, t!("editor.out.scene"), &mut open) {
                self.open.insert("o_scene", open);
            }
        }
        if open {
            for (t, icon, sub) in [(Target::Camera, Icon::Camera, t!("editor.out.sub_view")), (Target::Lane, Icon::Lane, t!("editor.out.sub_track")), (Target::Stage, Icon::Stage, t!("editor.out.sub_backdrop")), (Target::Post, Icon::Post, t!("editor.out.sub_shaders"))] {
                if let Some(r) = c.next(ROW) {
                    let on = matches!(&self.sel, Sel::Target(x) | Sel::Key { target: x, .. } if *x == t);
                    let animated = props(&self.p, &t).is_some_and(|p| p.values().any(|tr| !tr.keys.is_empty()));
                    let label = t.name(&self.p);
                    let (cl, _) = list_row(&mut ctx.ui, &ctx.gfx, r, Some(icon), &label, if animated { t!("editor.out.sub_animated") } else { sub }, on, acc);
                    if animated {
                        draw::aa_diamond(vec2(r.x + r.w - 72.0, r.y + r.h / 2.0), 3.5, acc);
                    }
                    if cl {
                        self.sel = Sel::Target(t);
                        self.right_tab = 0;
                    }
                }
            }
        }
        c.gap(6.0);
        // LAYERS
        let mut open = self.is_open("o_layers", true);
        if let Some(r) = c.next(26.0) {
            let n = self.p.level.doc.layers.len();
            if self.kit.section(&mut ctx.ui, &ctx.gfx, "o_layers", Rect::new(r.x, r.y, r.w - 30.0, r.h), &t!("editor.out.layers", n = n), &mut open) {
                self.open.insert("o_layers", open);
            }
            if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, "o_add_layer", Rect::new(r.x + r.w - 26.0, r.y, 26.0, 26.0), Icon::Plus, t!("editor.out.add_layer"), "", false, true) {
                let items = LAYER_KINDS.iter().enumerate().map(|(i, (_, lk, ic))| kit::MenuItem::new(i as u32, kind_name(*lk)).icon(*ic)).collect();
                self.kit.open_menu(uid(LAYER_MENU), vec2(r.x + r.w - 26.0, r.y + r.h), items);
            }
        }
        if open {
            let n = self.p.level.doc.layers.len();
            if n == 0 {
                if let Some(r) = c.next(22.0) {
                    draw::text_t(&ctx.gfx, F::Ui, t!("editor.out.no_layers"), r.x + 10.0, r.y + 11.0, 13.0, 0.0, TEXT_FAINT, Align::Left);
                }
            }
            // Front first (the document draws them last to first). Drag a row to reorder.
            let mut drop_at: Option<(usize, usize)> = None;
            for i in (0..n).rev() {
                let Some(r) = c.next(ROW) else { continue };
                let l = self.p.level.doc.layers[i].clone();
                let t = Target::Layer(l.id.clone());
                let on = matches!(&self.sel, Sel::Target(x) | Sel::Key { target: x, .. } if *x == t);
                let name = if l.name.is_empty() { l.id.clone() } else { l.name.clone() };
                let row = Rect::new(r.x + 24.0, r.y, r.w - 24.0, r.h);
                let sub = match l.space {
                    Space::Screen => t!("editor.out.sub_screen"),
                    Space::Backdrop => t!("editor.out.sub_backdrop"),
                    Space::World => t!("editor.out.sub_world"),
                };
                let (cl, rcl) = list_row(&mut ctx.ui, &ctx.gfx, row, Some(kind_icon(l.kind)), &name, sub, on, acc);
                if l.hidden {
                    draw_rectangle(row.x, row.y, row.w, row.h, alpha(PANEL, 0.5));
                }
                if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, &format!("o_eye_{}", l.id), Rect::new(r.x, r.y + 2.0, 22.0, r.h - 4.0), if l.hidden { Icon::EyeOff } else { Icon::Eye }, if l.hidden { t!("editor.out.show_layer") } else { t!("editor.out.hide_layer") }, "", false, true) {
                    if let Some(m) = self.p.level.doc.layers.get_mut(i) {
                        m.hidden = !m.hidden;
                    }
                }
                if cl {
                    self.sel = Sel::Target(t.clone());
                    self.right_tab = 0;
                    self.view.reorder = Some((i, ctx.ui.mouse.y));
                }
                if rcl {
                    self.sel = Sel::Target(t.clone());
                    let items = vec![
                        kit::MenuItem::new(0, t!("editor.menu_item.duplicate")).icon(Icon::Duplicate),
                        kit::MenuItem::new(1, t!("editor.menu_item.forward")).icon(Icon::Up).enabled(i + 1 < n),
                        kit::MenuItem::new(2, t!("editor.menu_item.backward")).icon(Icon::Down).enabled(i > 0),
                        kit::MenuItem::new(3, if l.hidden { t!("editor.menu_item.show") } else { t!("editor.menu_item.hide") }).icon(Icon::Eye),
                        kit::MenuItem::new(4, t!("editor.menu_item.key_here")).icon(Icon::Key).keys("K"),
                        kit::MenuItem::new(5, t!("editor.cmd.delete")).icon(Icon::Trash).keys("Delete").sep(),
                    ];
                    self.kit.open_menu(uid(ROW_MENU), ctx.ui.mouse, items);
                }
                if let Some((from, y0)) = self.view.reorder {
                    let m = ctx.ui.mouse;
                    if (m.y - y0).abs() > 6.0 && from != i && m.y >= r.y && m.y < r.y + r.h {
                        if ctx.ui.down {
                            draw_rectangle(r.x, r.y - 2.0, r.w, 2.0, acc);
                        } else {
                            drop_at = Some((from, i));
                        }
                    }
                }
            }
            if !ctx.ui.down {
                if let Some((from, to)) = drop_at {
                    self.p.checkpoint_named(t!("editor.hist.reorder_layers"));
                    let l = self.p.level.doc.layers.remove(from);
                    self.p.level.doc.layers.insert(to.min(self.p.level.doc.layers.len()), l);
                }
                self.view.reorder = None;
            }
        }
        c.gap(6.0);
        // MODULATORS
        let mut open = self.is_open("o_mods", true);
        if let Some(r) = c.next(26.0) {
            if self.kit.section(&mut ctx.ui, &ctx.gfx, "o_mods", Rect::new(r.x, r.y, r.w - 30.0, r.h), &t!("editor.out.mods", n = self.p.level.doc.modulators.len()), &mut open) {
                self.open.insert("o_mods", open);
            }
            if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, "o_add_mod", Rect::new(r.x + r.w - 26.0, r.y, 26.0, 26.0), Icon::Plus, t!("editor.out.add_mod"), "", false, true) {
                self.pending.push(Do::Cmd("add_mod"));
            }
        }
        if open {
            for i in 0..self.p.level.doc.modulators.len() {
                let Some(r) = c.next(ROW) else { continue };
                let m = &self.p.level.doc.modulators[i];
                let label = m.id.clone();
                let sub = sources()[source_idx(m.source)];
                let (cl, _) = list_row(&mut ctx.ui, &ctx.gfx, r, Some(Icon::Sine), &label, sub, self.sel == Sel::Modulator(i), IRIS);
                if cl {
                    self.sel = Sel::Modulator(i);
                    self.right_tab = 0;
                }
            }
        }
        c.gap(6.0);
        // TRIGGERS
        let mut open = self.is_open("o_trig", true);
        if let Some(r) = c.next(26.0) {
            if self.kit.section(&mut ctx.ui, &ctx.gfx, "o_trig", Rect::new(r.x, r.y, r.w - 30.0, r.h), &t!("editor.out.triggers", n = self.p.level.doc.triggers.len()), &mut open) {
                self.open.insert("o_trig", open);
            }
            if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, "o_add_trig", Rect::new(r.x + r.w - 26.0, r.y, 26.0, 26.0), Icon::Plus, t!("editor.out.add_trigger"), "", false, true) {
                self.pending.push(Do::Cmd("add_trigger"));
            }
        }
        if open {
            for i in 0..self.p.level.doc.triggers.len() {
                let Some(r) = c.next(ROW) else { continue };
                let (w, a) = trigger_summary(&self.p.level.doc.triggers[i]);
                let (cl, _) = list_row(&mut ctx.ui, &ctx.gfx, r, Some(Icon::Bolt), &w, &a, self.sel == Sel::Trigger(i), AMBER);
                if cl {
                    self.sel = Sel::Trigger(i);
                    self.right_tab = 0;
                }
            }
        }
        let content = c.y + self.out_scroll - area.y + 10.0;
        self.kit.scroll(&mut ctx.ui, area, &mut self.out_scroll, content);
    }

    fn row_menu_action(&mut self, i: u32) {
        let Sel::Target(Target::Layer(id)) = self.sel.clone() else { return };
        let Some(idx) = self.p.level.doc.layers.iter().position(|l| l.id == id) else { return };
        match i {
            0 => {
                self.p.checkpoint_named(t!("editor.hist.duplicate_layer"));
                let mut copy = self.p.level.doc.layers[idx].clone();
                copy.id = self.p.level.doc.new_id();
                copy.name = t!("editor.layer.copy_name", name = copy.name);
                let nid = copy.id.clone();
                self.p.level.doc.layers.insert(idx + 1, copy);
                self.sel = Sel::Target(Target::Layer(nid));
            }
            1 if idx + 1 < self.p.level.doc.layers.len() => {
                self.p.checkpoint_named(t!("editor.hist.reorder_layers"));
                self.p.level.doc.layers.swap(idx, idx + 1);
            }
            2 if idx > 0 => {
                self.p.checkpoint_named(t!("editor.hist.reorder_layers"));
                self.p.level.doc.layers.swap(idx, idx - 1);
            }
            3 => {
                self.p.checkpoint_named(t!("editor.hist.layer_visibility"));
                let l = &mut self.p.level.doc.layers[idx];
                l.hidden = !l.hidden;
            }
            4 => self.key_selected_target_here(),
            5 => self.delete_selection(),
            _ => {}
        }
    }

    fn draw_ball_list(&mut self, ctx: &mut Ctx, area: Rect) {
        let acc = ctx.stage.accent;
        let sr = Rect::new(area.x + 8.0, area.y + 8.0, area.w - 16.0, 28.0);
        let mut q = std::mem::take(&mut self.view.ball_query);
        self.kit.text(&mut ctx.ui, &ctx.gfx, "balls_search", sr, "", &mut q, t!("editor.balls.filter"));
        icons::draw(Icon::Search, vec2(sr.x + sr.w - 14.0, sr.y + sr.h / 2.0), 13.0, TEXT_FAINT);
        let ql = q.to_lowercase();
        self.view.ball_query = q;
        let notes = self.notes().clone();
        let matches: Vec<usize> = notes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                if ql.is_empty() {
                    return true;
                }
                let (bar, _, _) = self.p.bar_beat(n.t + 1e-6);
                // English words always match; the player's language's too.
                let mut tags = format!("{} bar {bar} {} {bar} ", kind_label(n.kind).to_lowercase(), t!("editor.balls.tag_bar").to_lowercase());
                if n.from.is_some() || n.curve.is_some() || n.swing.is_some() || n.bank.is_some() || n.arc.is_some() {
                    tags.push_str(" path ");
                    tags.push_str(&t!("editor.balls.tag_path").to_lowercase());
                }
                if n.speed.is_some() {
                    tags.push_str(" speed ");
                    tags.push_str(&t!("editor.balls.tag_speed").to_lowercase());
                }
                ql.split_whitespace().all(|w| tags.contains(w))
            })
            .map(|(i, _)| i)
            .collect();
        let head = Rect::new(area.x + 8.0, sr.y + sr.h + 8.0, area.w - 16.0, 18.0);
        draw::text_t(&ctx.gfx, F::UiBold, &tn!("editor.balls.count", notes.len(), shown = matches.len(), diff = self.diff.name()), head.x + 2.0, head.y + 9.0, 11.0, 0.18, TEXT_DIM, Align::Left);
        let list = Rect::new(area.x, head.y + head.h + 4.0, area.w, area.y + area.h - head.y - head.h - 4.0);
        let row = 26.0;
        let content = matches.len() as f32 * row;
        self.kit.scroll(&mut ctx.ui, list, &mut self.view.ball_scroll, content);
        let first = (self.view.ball_scroll / row) as usize;
        let sel = self.sel_notes();
        let mut clicked: Option<usize> = None;
        for (k, &i) in matches.iter().enumerate().skip(first) {
            let y = list.y + k as f32 * row - self.view.ball_scroll;
            if y + row > list.y + list.h {
                break;
            }
            let r = Rect::new(list.x + 6.0, y, list.w - 16.0, row - 2.0);
            let n = &notes[i];
            let on = sel.binary_search(&i).is_ok();
            let over = ctx.ui.hover(r);
            if on {
                draw_rectangle(r.x, r.y, r.w, r.h, alpha(acc, 0.22));
            } else if over {
                draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HI);
            }
            draw_ball(&ctx.gfx, n.kind, vec2(r.x + 12.0, r.y + r.h / 2.0), 14.0, 1.0);
            let (bar, beat, _) = self.p.bar_beat(n.t + 1e-6);
            draw::text_t(&ctx.gfx, F::Mono, &fmt_clock(n.t), r.x + 26.0, r.y + r.h / 2.0 + 1.0, 13.0, 0.0, TEXT, Align::Left);
            draw::text_t(&ctx.gfx, F::Mono, &format!("{bar}.{beat}"), r.x + 104.0, r.y + r.h / 2.0 + 1.0, 12.0, 0.0, TEXT_DIM, Align::Left);
            draw::text_t(&ctx.gfx, F::Mono, &format!("{:+.2}", n.x), r.x + 156.0, r.y + r.h / 2.0 + 1.0, 12.0, 0.0, TEXT_DIM, Align::Left);
            let mut bx = r.x + r.w - 6.0;
            if let Some(s) = n.speed {
                let t = format!("{s:.1}x");
                draw::text_t(&ctx.gfx, F::Mono, &t, bx, r.y + r.h / 2.0 + 1.0, 11.0, 0.0, AMBER, Align::Right);
                bx -= draw::measure(&ctx.gfx, F::Mono, &t, 11.0, 0.0) + 8.0;
            }
            if n.from.is_some() || n.curve.is_some() || n.swing.is_some() || n.bank.is_some() || n.arc.is_some() {
                icons::draw(Icon::Path, vec2(bx - 7.0, r.y + r.h / 2.0), 13.0, CYAN);
            }
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                clicked = Some(i);
            }
        }
        if let Some(i) = clicked {
            let mut v = self.sel_notes();
            if kit::shift() && !v.is_empty() {
                let last = *v.last().unwrap_or(&i);
                let (a, b) = (last.min(i), last.max(i));
                v.extend(matches.iter().copied().filter(|&j| j >= a && j <= b));
                v.sort_unstable();
                v.dedup();
            } else if kit::ctrl() {
                match v.binary_search(&i) {
                    Ok(k) => {
                        v.remove(k);
                    }
                    Err(k) => v.insert(k, i),
                }
            } else {
                v = vec![i];
                let t = (self.notes()[i].t - 1.0).max(0.0);
                self.pending.push(Do::Seek(t));
            }
            self.sel = Sel::Notes(v);
            self.right_tab = 0;
        }
    }

    fn draw_history(&mut self, ctx: &mut Ctx, area: Rect) {
        let acc = ctx.stage.accent;
        let (undo, redo) = self.p.history();
        let (undo, redo): (Vec<String>, Vec<String>) = (undo.iter().map(|s| s.to_string()).collect(), redo.iter().map(|s| s.to_string()).collect());
        let row = 26.0;
        let total = undo.len() + 1 + redo.len();
        let list = Rect::new(area.x, area.y + 6.0, area.w, area.h - 6.0);
        self.kit.scroll(&mut ctx.ui, list, &mut self.out_scroll, total as f32 * row + 10.0);
        let mut jump: Option<usize> = None;
        let rows = std::iter::once((t!("editor.hist.opened").to_string(), 0usize, false)).chain(undo.iter().enumerate().map(|(i, l)| (l.clone(), i + 1, false))).chain(redo.iter().enumerate().map(|(i, l)| (l.clone(), undo.len() + 1 + i, true)));
        for (k, (label, n, future)) in rows.enumerate() {
            let y = list.y + k as f32 * row - self.out_scroll;
            if y < list.y - 1.0 || y + row > list.y + list.h {
                continue;
            }
            let r = Rect::new(list.x + 6.0, y, list.w - 16.0, row - 2.0);
            self.kit.anchor(&format!("row:{label}"), r);
            let current = n == undo.len();
            let over = ctx.ui.hover(r);
            if current {
                draw_rectangle(r.x, r.y, r.w, r.h, alpha(acc, 0.22));
                draw_rectangle(r.x, r.y, 2.0, r.h, acc);
            } else if over {
                draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HI);
            }
            icons::draw(if future { Icon::Redo } else { Icon::History }, vec2(r.x + 14.0, r.y + r.h / 2.0), 13.0, if future { TEXT_FAINT } else { TEXT_DIM });
            draw::text_t(&ctx.gfx, F::UiSemi, &label, r.x + 30.0, r.y + r.h / 2.0 + 1.0, 13.0, 0.02, if future { TEXT_FAINT } else { TEXT }, Align::Left);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                jump = Some(n);
            }
        }
        if let Some(n) = jump {
            self.p.go_to_history(n);
            self.fix_selection();
        }
    }

    // ============================================================== right dock

    pub(super) fn draw_right(&mut self, ctx: &mut Ctx, r: Rect) {
        kit::panel(r);
        let tabs = Rect::new(r.x, r.y, r.w, 36.0);
        draw_rectangle(tabs.x, tabs.y, tabs.w, tabs.h, kit::PANEL_HEAD);
        let mut t = self.right_tab;
        if self.kit.tabs(&mut ctx.ui, &ctx.gfx, "right_tabs", tabs, &[(Icon::Info, t!("editor.dock.inspector")), (Icon::Shield, t!("editor.dock.validate")), (Icon::Chart, t!("editor.dock.stats"))], &mut t) {
            self.right_tab = t;
            self.ins_scroll = 0.0;
        }
        let body = Rect::new(r.x, tabs.y + tabs.h, r.w, r.h - tabs.h);
        if self.right_tab == 0 {
            self.dock_checkpoint(ctx, body);
        }
        match self.right_tab {
            0 => self.draw_inspector(ctx, body),
            1 => self.draw_validate(ctx, body),
            _ => self.draw_stats(ctx, body),
        }
    }

    fn draw_inspector(&mut self, ctx: &mut Ctx, area: Rect) {
        let mut c = Col { x: area.x + 12.0, y: area.y + 10.0 - self.ins_scroll, w: area.w - 26.0, top: area.y + 2.0, bottom: area.y + area.h - 2.0 };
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
            Sel::Marker(i) => self.ins_marker(ctx, &mut c, i),
        }
        let content = c.y + self.ins_scroll - area.y + 16.0;
        self.kit.scroll(&mut ctx.ui, area, &mut self.ins_scroll, content);
    }

    // ---- small helpers (shared with lyrics_panel.rs)

    pub(super) fn title(ctx: &Ctx, c: &mut Col, icon: Icon, text: &str) {
        c.gap(4.0);
        if let Some(r) = c.next(26.0) {
            icons::draw(icon, vec2(r.x + 8.0, r.y + 12.0), 15.0, ctx.stage.accent);
            draw::text_t(&ctx.gfx, F::UiBold, text, r.x + 24.0, r.y + 13.0, 12.0, 0.22, TEXT, Align::Left);
            draw_rectangle(r.x, r.y + r.h - 1.0, r.w, 1.0, HAIR);
        }
    }

    pub(super) fn note_line(ctx: &Ctx, c: &mut Col, text: &str, col: Color) {
        for l in crate::ui::wrap_text(&ctx.gfx, F::Ui, text, 13.0, 0.0, c.w - 4.0) {
            if let Some(r) = c.next(15.0) {
                draw::text_t(&ctx.gfx, F::Ui, &l, r.x + 2.0, r.y + 8.0, 13.0, 0.0, col, Align::Left);
            }
        }
    }

    pub(super) fn num(&mut self, ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, v: f32, n: Num) -> Option<f32> {
        let r = c.next(ROW)?;
        let mut x = v;
        self.kit.number(&mut ctx.ui, &ctx.gfx, key, r, label, &mut x, n).then_some(x)
    }

    pub(super) fn drop(&mut self, ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, opts: &[&str], idx: usize) -> Option<usize> {
        let r = c.next(ROW)?;
        let mut i = idx.min(opts.len().saturating_sub(1));
        self.kit.dropdown(&mut ctx.ui, &ctx.gfx, key, r, label, opts, &mut i).then_some(i)
    }

    pub(super) fn btn(&mut self, ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, icon: Option<Icon>, primary: bool) -> bool {
        match c.next(32.0) {
            Some(r) => self.kit.button(&mut ctx.ui, &ctx.gfx, key, r, label, icon, primary, true),
            None => false,
        }
    }

    pub(super) fn btn2(&mut self, ctx: &mut Ctx, c: &mut Col, a: (&str, &str, Icon), b: (&str, &str, Icon)) -> (bool, bool) {
        let Some(r) = c.next(32.0) else { return (false, false) };
        let w = (r.w - 6.0) / 2.0;
        let x = self.kit.button(&mut ctx.ui, &ctx.gfx, a.0, Rect::new(r.x, r.y, w, r.h), a.1, Some(a.2), false, true);
        let y = self.kit.button(&mut ctx.ui, &ctx.gfx, b.0, Rect::new(r.x + w + 6.0, r.y, w, r.h), b.1, Some(b.2), false, true);
        (x, y)
    }

    fn text_row(&mut self, ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, v: &str, placeholder: &str) -> Option<String> {
        let r = c.next(ROW)?;
        let mut s = v.to_string();
        self.kit.text(&mut ctx.ui, &ctx.gfx, key, r, label, &mut s, placeholder).then_some(s)
    }

    pub(super) fn color_row(&mut self, ctx: &mut Ctx, c: &mut Col, key: &str, label: &str, v: [f32; 4]) -> Option<[f32; 4]> {
        let r = c.next(ROW)?;
        let mut x = v;
        self.kit.color(&mut ctx.ui, &ctx.gfx, key, r, label, &mut x).then_some(x)
    }

    // ---- level: timing, charts

    fn ins_level(&mut self, ctx: &mut Ctx, c: &mut Col) {
        Self::title(ctx, c, Icon::Metronome, t!("editor.ins.timing"));
        if let Some(v) = self.num(ctx, c, "lv_bpm", "BPM", self.p.level.bpm as f32, Num::new(30.0, 300.0, self.p.entry.meta.bpm as f32).per_px(0.02).decimals(2)) {
            self.p.level.bpm = (v as f64 * 100.0).round() / 100.0;
        }
        if let Some(v) = self.num(ctx, c, "lv_off", t!("editor.ins.first_beat"), self.p.level.offset as f32, Num::new(-2.0, 4.0, self.p.entry.meta.offset as f32).per_px(0.0005).decimals(3).unit(" s")) {
            self.p.level.offset = (v as f64 * 1000.0).round() / 1000.0;
        }
        let (tap, here) = self.btn2(ctx, c, ("lv_tap", t!("editor.ins.tap_tempo"), Icon::Metronome), ("lv_here", t!("editor.ins.beat_here"), Icon::Marker));
        if tap {
            self.tap();
        }
        if here {
            self.p.level.offset = (self.t * 1000.0).round() / 1000.0;
        }
        Self::title(ctx, c, Icon::Ball, t!("editor.ins.charts"));
        for d in Difficulty::WITH_ULTRA {
            let i = d.index();
            if !self.p.level.has[i] {
                continue;
            }
            if let Some(r) = c.next(ROW) {
                let notes = &self.p.level.notes[i];
                let lvl = crate::chart::rate_notes(notes, d);
                let on = d == self.diff;
                let over = ctx.ui.hover(r);
                if on {
                    draw_rectangle(r.x, r.y, r.w, r.h, alpha(d.color(), 0.14));
                } else if over {
                    draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HI);
                }
                draw_rectangle(r.x, r.y + 4.0, 3.0, r.h - 8.0, d.color());
                draw::text_t(&ctx.gfx, F::UiBold, d.name(), r.x + 12.0, r.y + r.h / 2.0 + 1.0, 13.0, 0.14, if on { WHITE } else { TEXT_DIM }, Align::Left);
                let shaped = notes.iter().filter(|n| n.has_flight()).count();
                draw::text_t(&ctx.gfx, F::Mono, &tn!("editor.ins.chart_line", notes.len(), shaped = shaped, lv = lvl), r.x + r.w - 8.0, r.y + r.h / 2.0 + 1.0, 12.0, 0.0, if on { TEXT } else { TEXT_DIM }, Align::Right);
                if over && ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    self.diff = d;
                }
            }
        }
        let gen = if self.confirm > 0.0 { t!("editor.ins.again") } else { t!("editor.ins.generate") };
        let (g, cl) = self.btn2(ctx, c, ("lv_gen", gen, Icon::Wand), ("lv_clear", t!("editor.ins.clear"), Icon::Trash));
        if g {
            self.pending.push(Do::Cmd("generate"));
        }
        if cl {
            self.pending.push(Do::Cmd("clear_chart"));
        }
        if self.btn(ctx, c, "lv_test", t!("editor.ins.play_test"), Some(Icon::Test), true) {
            self.pending.push(Do::Cmd("test"));
        }
        if crate::dev::dev_machine() && self.btn(ctx, c, "lv_export", t!("editor.ins.export"), Some(Icon::Export), false) {
            self.pending.push(Do::Cmd("export"));
        }
        Self::title(ctx, c, Icon::Info, t!("editor.ins.song"));
        let m = self.p.entry.meta.clone();
        for (k, v) in [(t!("editor.ins.title"), m.title.clone()), (t!("editor.ins.artist"), m.artist.clone()), (t!("editor.ins.length"), fmt_clock(self.p.duration())), (t!("editor.ins.folder"), self.p.entry.id.clone())] {
            if let Some(r) = c.next(20.0) {
                draw::text_t(&ctx.gfx, F::UiSemi, k, r.x + 2.0, r.y + 10.0, 13.0, 0.0, TEXT_DIM, Align::Left);
                let v = draw::fit(&ctx.gfx, F::Ui, &v, 13.0, 0.0, r.w * 0.6);
                draw::text_t(&ctx.gfx, F::Ui, &v, r.x + r.w, r.y + 10.0, 13.0, 0.0, TEXT, Align::Right);
            }
        }
    }

    // ---- lyrics

    fn ins_lyrics(&mut self, ctx: &mut Ctx, c: &mut Col) {
        self.lyrics_tools(ctx, c);
        Self::title(ctx, c, Icon::Text, t!("editor.ins.lyrics_screen"));
        let st = self.p.level.doc.lyrics.clone();
        let mi = match st.mode {
            LyricMode::Off => 0,
            LyricMode::Line => 1,
            LyricMode::Words => 2,
        };
        if let Some(i) = self.drop(ctx, c, "ly_mode", t!("editor.ins.ly_show"), &[t!("editor.ins.ly_off"), t!("editor.ins.ly_line"), t!("editor.ins.ly_words")], mi) {
            self.p.level.doc.lyrics.mode = [LyricMode::Off, LyricMode::Line, LyricMode::Words][i];
        }
        if let Some(v) = self.num(ctx, c, "ly_y", t!("editor.ins.height"), st.y, Num::new(-540.0, 540.0, -300.0).per_px(1.0).decimals(0)) {
            self.p.level.doc.lyrics.y = v.round();
        }
        if let Some(v) = self.num(ctx, c, "ly_size", t!("editor.ins.size"), st.size, Num::new(12.0, 240.0, 64.0).per_px(0.3).decimals(0)) {
            self.p.level.doc.lyrics.size = v;
        }
        if let Some(v) = self.num(ctx, c, "ly_pop", t!("editor.ins.pop"), st.pop, Num::new(0.0, 2.0, 0.5)) {
            self.p.level.doc.lyrics.pop = v;
        }
        if let Some(col) = self.color_row(ctx, c, "ly_col", t!("editor.ins.colour"), st.color) {
            self.p.level.doc.lyrics.color = col;
        }
        if let Some(col) = self.color_row(ctx, c, "ly_hi", t!("editor.source.word"), st.highlight) {
            self.p.level.doc.lyrics.highlight = col;
        }
    }

    // ---- balls

    fn ins_notes(&mut self, ctx: &mut Ctx, c: &mut Col, v: &[usize]) {
        let n_all = self.notes().len();
        let v: Vec<usize> = v.iter().copied().filter(|&i| i < n_all).collect();
        if v.is_empty() {
            Self::title(ctx, c, Icon::Ball, t!("editor.dock.balls"));
            Self::note_line(ctx, c, t!("editor.ins.nothing_selected"), TEXT_DIM);
            return;
        }
        let first = self.notes()[v[0]];
        let multi = v.len() > 1;
        c.gap(4.0);
        if let Some(r) = c.next(44.0) {
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(FIELD, 0.6));
            hair(r, HAIR);
            draw_ball(&ctx.gfx, first.kind, vec2(r.x + 24.0, r.y + r.h / 2.0), 28.0, 1.0);
            let title = if multi { tn!("editor.ins.n_balls", v.len()) } else { kind_label(first.kind).to_string() };
            draw::text_t(&ctx.gfx, F::UiBold, &title, r.x + 48.0, r.y + 16.0, 15.0, 0.12, WHITE, Align::Left);
            let sub = if multi {
                let b = self.notes()[*v.last().unwrap_or(&v[0])].end();
                format!("{} – {}", fmt_clock(first.t), fmt_clock(b))
            } else {
                let (bar, beat, _) = self.p.bar_beat(first.t + 1e-6);
                t!("editor.ins.at_bar", time = fmt_clock(first.t), bar = format!("{bar}.{beat}"))
            };
            draw::text_t(&ctx.gfx, F::Mono, &sub, r.x + 48.0, r.y + 32.0, 12.0, 0.0, TEXT_DIM, Align::Left);
        }
        // Kind picker.
        if let Some(r) = c.next(36.0) {
            let w = r.w / KINDS.len() as f32;
            for (i, k) in KINDS.iter().enumerate() {
                let br = Rect::new(r.x + i as f32 * w, r.y, w - 2.0, r.h);
                let on = v.iter().all(|&j| self.notes()[j].kind == *k);
                let over = ctx.ui.hover(br);
                if on {
                    draw_rectangle(br.x, br.y, br.w, br.h, alpha(kind_color(*k), 0.2));
                    hair(br, kind_color(*k));
                } else if over {
                    draw_rectangle(br.x, br.y, br.w, br.h, PANEL_HI);
                }
                draw_ball(&ctx.gfx, *k, vec2(br.x + br.w / 2.0, br.y + br.h / 2.0), 20.0, if on || over { 1.0 } else { 0.6 });
                if over {
                    self.kit.tip(uid(&format!("ins_kind{i}")), br, kind_hint(*k), &format!("{}", i + 1));
                    if ctx.ui.pressed && !ctx.ui.consumed {
                        ctx.ui.consumed = true;
                        self.pick_kind_for(&v, i);
                    }
                }
            }
        }
        Self::title(ctx, c, Icon::Clock, t!("editor.ins.landing"));
        if !multi {
            let j = v[0];
            let dur = self.p.duration() as f32;
            if let Some(t) = self.num(ctx, c, "nt_t", t!("editor.ins.lands_at"), first.t as f32, Num::new(0.0, dur, first.t as f32).per_px(0.002).decimals(3).unit(" s")) {
                let d = t as f64 - first.t;
                let n = &mut self.notes_mut()[j];
                n.t = t as f64;
                if let Some(e) = n.end_t.as_mut() {
                    *e += d;
                }
                self.sort_notes();
            }
            if let Some(x) = self.num(ctx, c, "nt_x", t!("editor.ins.lane_pos"), first.x, Num::new(-1.0, 1.0, 0.0).per_px(0.004).decimals(2)) {
                self.notes_mut()[j].x = x;
            }
            if let (Some(et), Some(ex)) = (first.end_t, first.end_x) {
                if let Some(t) = self.num(ctx, c, "nt_et", t!("editor.ins.slide_end_t"), et as f32, Num::new(first.t as f32, dur, et as f32).per_px(0.002).decimals(3).unit(" s")) {
                    self.notes_mut()[j].end_t = Some(t as f64);
                }
                if let Some(x) = self.num(ctx, c, "nt_ex", t!("editor.ins.slide_end_x"), ex, Num::new(-1.0, 1.0, ex).per_px(0.004).decimals(2)) {
                    self.notes_mut()[j].end_x = Some(x);
                }
            }
        } else {
            let span = self.notes()[*v.last().unwrap_or(&v[0])].t - first.t;
            Self::note_line(ctx, c, &tn!("editor.ins.multi", v.len(), secs = format!("{span:.2}")), TEXT_DIM);
        }
        // Flight.
        Self::title(ctx, c, Icon::Path, t!("editor.ins.flight_path"));
        if let Some(r) = c.next(150.0) {
            self.path_diagram(ctx, r, &v);
        }
        type Get = fn(&Note) -> Option<f32>;
        type Set = fn(&mut Note, Option<f32>);
        let fields: [(&str, &str, f32, f32, f32, Get, Set); 4] = [
            ("nt_from", t!("editor.ins.launch"), -1.0, 1.0, 0.0, |n| n.from, |n, v| n.from = v),
            ("nt_curve", t!("editor.ins.curve"), crate::chart::CURVE_RANGE.0, crate::chart::CURVE_RANGE.1, 0.0, |n| n.curve, |n, v| n.curve = v),
            ("nt_swing", t!("editor.ins.swing"), crate::chart::CURVE_RANGE.0, crate::chart::CURVE_RANGE.1, 0.0, |n| n.swing, |n, v| n.swing = v),
            ("nt_arc", t!("editor.vp.h_lob_tip"), crate::chart::ARC_RANGE.0, crate::chart::ARC_RANGE.1, 0.26, |n| n.arc, |n, v| n.arc = v),
        ];
        for (key, label, lo, hi, def, get, set) in fields {
            let cur = get(&first);
            let is_mixed = v.iter().any(|&j| get(&self.notes()[j]) != cur);
            let Some(r) = c.next(ROW) else { continue };
            let auto_r = Rect::new(r.x + r.w - 54.0, r.y, 54.0, r.h);
            let field = Rect::new(r.x, r.y, r.w - 60.0, r.h);
            let mut x = cur.unwrap_or(def);
            if self.kit.number(&mut ctx.ui, &ctx.gfx, key, field, label, &mut x, Num::new(lo, hi, def).per_px((hi - lo) / 400.0).decimals(2)) {
                self.set_notes(&v, |n| set(n, Some(x)));
            }
            if is_mixed {
                draw::text_t(&ctx.gfx, F::UiBold, t!("editor.ins.mixed"), field.x + field.w * 0.42 + 8.0, r.y + r.h / 2.0 + 1.0, 10.0, 0.14, AMBER, Align::Left);
            }
            let auto = cur.is_none() && !is_mixed;
            if self.kit.pill(&mut ctx.ui, &ctx.gfx, &format!("{key}_auto"), auto_r, t!("editor.ins.auto"), auto) && !auto {
                self.set_notes(&v, |n| set(n, None));
            }
            if ctx.ui.hover(auto_r) {
                self.kit.tip(uid(&format!("{key}_autotip")), auto_r, t!("editor.ins.auto_tip"), "");
            }
        }
        let bank = first.bank;
        let bank_mixed = v.iter().any(|&j| self.notes()[j].bank != bank);
        let bi = match bank {
            None => 0,
            Some(b) if b < -0.5 => 2,
            Some(b) if b > 0.5 => 3,
            _ => 1,
        };
        let opts = [if bank_mixed { t!("editor.ins.bank_mixed") } else { t!("editor.ins.bank_auto") }, t!("editor.path.straight"), t!("editor.ins.bank_left"), t!("editor.ins.bank_right")];
        if let Some(i) = self.drop(ctx, c, "nt_bank", t!("editor.ins.wall_bounce"), &opts, bi) {
            let b = [None, Some(0.0), Some(-1.0), Some(1.0)][i];
            self.set_notes(&v, |n| n.bank = b);
        }
        Self::title(ctx, c, Icon::Speed, t!("editor.ins.speed"));
        let sp = first.speed;
        let sp_mixed = v.iter().any(|&j| self.notes()[j].speed != sp);
        if let Some(r) = c.next(ROW) {
            let auto_r = Rect::new(r.x + r.w - 54.0, r.y, 54.0, r.h);
            let field = Rect::new(r.x, r.y, r.w - 60.0, r.h);
            let mut x = sp.unwrap_or(1.0);
            if self.kit.number(&mut ctx.ui, &ctx.gfx, "nt_speed", field, t!("editor.ins.flight_speed"), &mut x, Num::new(crate::chart::SPEED_RANGE.0, crate::chart::SPEED_RANGE.1, 1.0).per_px(0.004).decimals(2).unit("x")) {
                let x = (x * 100.0).round() / 100.0;
                self.set_notes(&v, |n| n.speed = if (x - 1.0).abs() < 1e-3 { None } else { Some(x) });
            }
            if sp_mixed {
                draw::text_t(&ctx.gfx, F::UiBold, t!("editor.ins.mixed"), field.x + field.w * 0.42 + 8.0, r.y + r.h / 2.0 + 1.0, 10.0, 0.14, AMBER, Align::Left);
            }
            let auto = sp.is_none() && !sp_mixed;
            if self.kit.pill(&mut ctx.ui, &ctx.gfx, "nt_speed_auto", auto_r, "1X", auto) && !auto {
                self.set_notes(&v, |n| n.speed = None);
            }
        }
        let ft = first.flight_time(self.diff.approach());
        Self::note_line(ctx, c, &t!("editor.ins.in_air", secs = format!("{ft:.2}"), beats = format!("{:.1}", ft / self.p.beat_len()), diff = self.diff.name()), TEXT_DIM);
        Self::title(ctx, c, Icon::Wand, t!("editor.ins.actions"));
        let (mir, del) = self.btn2(ctx, c, ("nt_mirror", t!("editor.ins.mirror"), Icon::Mirror), ("nt_del", t!("editor.ins.delete"), Icon::Trash));
        if mir {
            self.pending.push(Do::Cmd("mirror"));
        }
        if del {
            self.pending.push(Do::Cmd("delete"));
        }
        let (clear, same) = self.btn2(ctx, c, ("nt_clear", t!("editor.ins.clear_path"), Icon::Close), ("nt_same", t!("editor.ins.same_kind"), Icon::Select));
        if clear {
            self.set_notes(&v, |n| {
                n.from = None;
                n.curve = None;
                n.swing = None;
                n.bank = None;
                n.arc = None;
                n.speed = None;
            });
        }
        if same {
            self.pending.push(Do::Cmd("sel_kind"));
        }
    }

    /// Applies `f` to the given balls (the dock's checkpoint makes it one undo step).
    fn set_notes(&mut self, v: &[usize], f: impl Fn(&mut Note)) {
        for &j in v {
            if let Some(n) = self.notes_mut().get_mut(j) {
                f(n);
            }
        }
    }

    fn pick_kind_for(&mut self, v: &[usize], i: usize) {
        let beat = self.p.beat_len();
        self.kind = i;
        self.set_notes(v, |n| {
            n.kind = KINDS[i];
            if n.kind == NoteKind::Slide && n.end_t.is_none() {
                n.end_t = Some(n.t + beat);
                n.end_x = Some(n.x);
            } else if n.kind != NoteKind::Slide {
                n.end_t = None;
                n.end_x = None;
            }
        });
    }

    /// A small top view of the selected balls' flights.
    fn path_diagram(&mut self, ctx: &mut Ctx, r: Rect, v: &[usize]) {
        draw_rectangle(r.x, r.y, r.w, r.h, FIELD);
        hair(r, HAIR);
        let rail = crate::chart::RAIL;
        let pad = 14.0;
        let lane = Rect::new(r.x + r.w / 2.0 - (r.h - pad * 2.0) * 0.36, r.y + pad, (r.h - pad * 2.0) * 0.72, r.h - pad * 2.0);
        let xs = |x: f32| lane.x + lane.w / 2.0 + x / rail * lane.w / 2.0;
        let ys = |p: f32| lane.y + p * lane.h;
        draw_rectangle(lane.x, lane.y, lane.w, lane.h, alpha(BG1, 0.9));
        draw_rectangle(lane.x - 1.0, lane.y, 2.0, lane.h, alpha(CYAN, 0.5));
        draw_rectangle(lane.x + lane.w - 1.0, lane.y, 2.0, lane.h, alpha(CYAN, 0.5));
        draw_rectangle(lane.x, lane.y + lane.h - 1.0, lane.w, 2.0, alpha(WHITE, 0.7));
        let fl = self.flights();
        for &j in v.iter().take(24) {
            let n = self.notes()[j];
            let Some(fj) = fl.get(j) else { continue };
            let pts: Vec<Vec2> = (0..=28)
                .map(|k| {
                    let p = k as f32 / 28.0;
                    vec2(xs(viewport::fx(&n, fj, p)), ys(p))
                })
                .collect();
            draw::aa_outline(&pts, 2.0, alpha(kind_color(n.kind), 0.85), false);
            draw_ball(&ctx.gfx, n.kind, *pts.last().unwrap_or(&vec2(0.0, 0.0)), 12.0, 1.0);
        }
        draw::text_t(&ctx.gfx, F::UiBold, t!("editor.vp.far_wall"), r.x + 8.0, r.y + 12.0, 9.0, 0.2, TEXT_FAINT, Align::Left);
        draw::text_t(&ctx.gfx, F::UiBold, t!("editor.vp.paddle"), r.x + 8.0, r.y + r.h - 10.0, 9.0, 0.2, TEXT_FAINT, Align::Left);
        draw::text_t(&ctx.gfx, F::Ui, t!("editor.ins.path_hint"), r.x + r.w - 8.0, r.y + r.h - 10.0, 10.0, 0.0, TEXT_FAINT, Align::Right);
    }

    // ---- a target's props

    fn ins_target(&mut self, ctx: &mut Ctx, c: &mut Col, t: &Target) {
        if let Target::Layer(id) = t {
            if self.p.level.doc.layer(id).is_none() {
                self.sel = Sel::None;
                return;
            }
            self.ins_layer(ctx, c, id);
        }
        let icon = match t {
            Target::Camera => Icon::Camera,
            Target::Lane => Icon::Lane,
            Target::Stage => Icon::Stage,
            Target::Post => Icon::Post,
            Target::Layer(_) => Icon::Key,
        };
        Self::title(ctx, c, icon, &t!("editor.ins.props", target = t.label(&self.p)));
        Self::note_line(ctx, c, t!("editor.ins.props_note"), TEXT_FAINT);
        let specs = specs_for(&self.p, t);
        for (name, def, min, max) in specs {
            self.prop_row(ctx, c, t, name, def, min, max);
        }
    }

    fn ins_layer(&mut self, ctx: &mut Ctx, c: &mut Col, id: &str) {
        let Some(l) = self.p.level.doc.layer(id).cloned() else { return };
        Self::title(ctx, c, kind_icon(l.kind), &t!("editor.ins.layer", kind = crate::i18n::upper(kind_name(l.kind))));
        if let Some(name) = self.text_row(ctx, c, &format!("ly_name{id}"), t!("editor.ins.name"), &l.name, t!("editor.ins.layer_name")) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.name = name;
            }
        }
        let names: Vec<&str> = LAYER_KINDS.iter().map(|(_, lk, _)| kind_name(*lk)).collect();
        let ki = LAYER_KINDS.iter().position(|(_, k, _)| *k == l.kind).unwrap_or(0);
        if let Some(i) = self.drop(ctx, c, "ly_kind", t!("editor.ins.kind"), &names, ki) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.kind = LAYER_KINDS[i].1;
            }
        }
        let si = match l.space {
            Space::Screen => 0,
            Space::Backdrop => 1,
            Space::World => 2,
        };
        if let Some(i) = self.drop(ctx, c, "ly_space", t!("editor.ins.space"), &[t!("editor.ins.space_screen"), t!("editor.ins.space_backdrop"), t!("editor.ins.space_world")], si) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.space = [Space::Screen, Space::Backdrop, Space::World][i];
            }
        }
        let bi = if l.blend == Blend::Add { 1 } else { 0 };
        if let Some(i) = self.drop(ctx, c, "ly_blend", t!("editor.ins.blend"), &[t!("editor.ins.blend_normal"), t!("editor.ins.blend_add")], bi) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.blend = if i == 1 { Blend::Add } else { Blend::Normal };
            }
        }
        match l.kind {
            LayerKind::Text => {
                if let Some(r) = c.peek(ROW) {
                    self.kit.anchor("layer_text", r);
                }
                if let Some(text) = self.text_row(ctx, c, &format!("ly_text{id}"), t!("editor.layer_kind.text"), &l.text, "{lyric} {word} {title} {artist}") {
                    if let Some(m) = self.p.level.doc.layer_mut(id) {
                        m.text = text;
                    }
                }
                let fonts: Vec<&str> = crate::scenes::datalevel::FONTS.iter().map(|(n, _)| *n).collect();
                let cur = if l.asset.is_empty() { "hero" } else { l.asset.as_str() };
                let fi = fonts.iter().position(|f| *f == cur).unwrap_or(0);
                if let Some(i) = self.drop(ctx, c, "ly_font", t!("editor.ins.font"), &fonts, fi) {
                    if let Some(m) = self.p.level.doc.layer_mut(id) {
                        m.asset = fonts[i].to_string();
                    }
                }
            }
            LayerKind::Image => {
                let pics = self.pictures();
                if pics.is_empty() {
                    Self::note_line(ctx, c, t!("editor.ins.no_pictures"), AMBER);
                } else {
                    let opts: Vec<&str> = pics.iter().map(|s| s.as_str()).collect();
                    let cur = pics.iter().position(|p| *p == l.asset).unwrap_or(0);
                    if let Some(i) = self.drop(ctx, c, "ly_asset", t!("editor.layer_kind.image"), &opts, cur) {
                        if let Some(m) = self.p.level.doc.layer_mut(id) {
                            m.asset = pics[i].clone();
                        }
                    }
                }
            }
            _ => {}
        }
        if let Some(r) = c.next(ROW) {
            let mut vis = !l.hidden;
            if self.kit.checkbox(&mut ctx.ui, &ctx.gfx, "ly_vis", r, t!("editor.ins.visible"), &mut vis) {
                if let Some(m) = self.p.level.doc.layer_mut(id) {
                    m.hidden = !vis;
                }
            }
        }
        let dur = self.p.duration() as f32;
        if let Some(v) = self.num(ctx, c, "ly_in", t!("editor.ins.shows_from"), l.t_in as f32, Num::new(0.0, dur, 0.0).per_px(0.005).decimals(2).unit(" s")) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.t_in = v as f64;
            }
        }
        let out = if l.t_out < 0.0 { dur } else { l.t_out as f32 };
        if let Some(v) = self.num(ctx, c, "ly_out", t!("editor.ins.until"), out, Num::new(0.0, dur, dur).per_px(0.005).decimals(2).unit(" s")) {
            if let Some(m) = self.p.level.doc.layer_mut(id) {
                m.t_out = if v >= dur - 0.01 { -1.0 } else { v as f64 };
            }
        }
        let (a, b) = self.btn2(ctx, c, ("ly_inh", t!("editor.ins.in_here"), Icon::Left), ("ly_outh", t!("editor.ins.out_here"), Icon::Right));
        let t = self.t;
        if let Some(m) = self.p.level.doc.layer_mut(id) {
            if a {
                m.t_in = t;
            }
            if b {
                m.t_out = t;
            }
        }
        let (dup, del) = self.btn2(ctx, c, ("ly_dup", t!("editor.ins.duplicate"), Icon::Duplicate), ("ly_del", t!("editor.ins.delete"), Icon::Trash));
        if dup {
            self.row_menu_action(0);
        }
        if del {
            self.delete_selection();
        }
    }

    /// One prop: key diamond, value, modulator chip (+ a row per assigned modulator).
    #[allow(clippy::too_many_arguments)]
    fn prop_row(&mut self, ctx: &mut Ctx, c: &mut Col, t: &Target, name: &str, def: Value, min: f32, max: f32) {
        let track = props(&self.p, t).and_then(|p| p.get(name)).cloned();
        let Some(r) = c.next(ROW) else {
            c.gap(track.map(|tr| tr.mods.len()).unwrap_or(0) as f32 * (ROW + 4.0));
            return;
        };
        let acc = ctx.stage.accent;
        let now = self.t;
        let cur = track.as_ref().map(|tr| tr.sample(now)).unwrap_or(def);
        let key_here = track.as_ref().and_then(|tr| tr.key_at(now, 1e-3));
        let animated = track.as_ref().is_some_and(|tr| !tr.keys.is_empty());
        let selected_key = matches!(&self.sel, Sel::Key { target, prop, .. } if target == t && prop == name);
        // Key toggle.
        let kr = Rect::new(r.x, r.y + 2.0, 22.0, r.h - 4.0);
        self.kit.anchor(&format!("keytog:{name}"), kr);
        let over = ctx.ui.hover(kr);
        let p = vec2(kr.x + 11.0, kr.y + kr.h / 2.0);
        if key_here.is_some() {
            draw::aa_diamond(p, 7.0, if selected_key { WHITE } else { acc });
        } else {
            draw::diamond_line(p, 6.5, 1.5, alpha(if animated { acc } else { TEXT_FAINT }, if over { 1.0 } else { 0.6 }));
        }
        if over {
            self.kit.tip(uid(&format!("keytog_{}_{name}", target_key(t))), kr, if key_here.is_some() { t!("editor.ins.unkey_tip") } else { t!("editor.ins.key_tip") }, "");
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
                    None => tr.set_key(now, cur, Ease::OutCubic, 1e-3),
                }
            }
        }
        // Value.
        let vr = Rect::new(r.x + 26.0, r.y, r.w - 26.0 - 52.0, r.h);
        let label = prop_label(name);
        let key = format!("pr_{}_{name}", target_key(t));
        let new = match cur {
            Value::F(v) => {
                let mut x = v;
                let num = Num::new(min, max, def.f()).per_px((max - min) / 500.0);
                self.kit.number(&mut ctx.ui, &ctx.gfx, &key, vr, &label, &mut x, num).then_some(Value::F(x))
            }
            Value::C(col) => {
                let mut x = col;
                self.kit.color(&mut ctx.ui, &ctx.gfx, &key, vr, &label, &mut x).then_some(Value::C(x))
            }
        };
        if let Some(v) = new {
            set_prop(&mut self.p, t, name, v, now);
        }
        // Modulator chip: cycles none, m1, m2, …
        let mods_names: Vec<String> = self.p.level.doc.modulators.iter().map(|m| m.id.clone()).collect();
        let mr = Rect::new(r.x + r.w - 48.0, r.y + 2.0, 48.0, r.h - 4.0);
        let firstm = track.as_ref().and_then(|tr| tr.mods.first()).map(|m| m.id.clone());
        let chip = firstm.clone().unwrap_or_else(|| t!("editor.ins.mod").into());
        let mover = ctx.ui.hover(mr);
        draw_rectangle(mr.x, mr.y, mr.w, mr.h, if firstm.is_some() { alpha(IRIS, 0.25) } else if mover { PANEL_HI } else { FIELD });
        hair(mr, if firstm.is_some() { IRIS } else { HAIR_HI });
        let chip = draw::fit(&ctx.gfx, F::UiBold, &chip, 10.0, 0.1, mr.w - 6.0);
        draw::text_t(&ctx.gfx, F::UiBold, &chip, mr.x + mr.w / 2.0, mr.y + mr.h / 2.0 + 1.0, 10.0, 0.1, if firstm.is_some() { WHITE } else { TEXT_DIM }, Align::Center);
        if mover {
            self.kit.tip(uid(&format!("modchip_{}_{name}", target_key(t))), mr, t!("editor.ins.mod_tip"), "");
        }
        if mover && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            if mods_names.is_empty() {
                self.say(t!("editor.toast.add_mod_first"), AMBER);
            } else if let Some(props) = props_mut(&mut self.p, t) {
                let tr = props.entry(name.to_string()).or_insert_with(|| Track::constant(def));
                let next = match &firstm {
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
        for (i, m) in track.map(|tr| tr.mods).unwrap_or_default().iter().enumerate() {
            let range = if matches!(def, Value::C(_)) { 1.0 } else { max - min };
            let key = format!("pm_{}_{name}_{i}", target_key(t));
            if let Some(r) = c.next(ROW) {
                let rr = Rect::new(r.x + 26.0, r.y, r.w - 26.0 - 52.0, r.h);
                icons::draw(Icon::Sine, vec2(r.x + 14.0, r.y + r.h / 2.0), 13.0, IRIS);
                let mut a = m.amount;
                if self.kit.number(&mut ctx.ui, &ctx.gfx, &key, rr, &t!("editor.ins.mod_amount", id = m.id), &mut a, Num::new(-range, range, 0.0).per_px(range / 500.0)) {
                    if let Some(mr) = props_mut(&mut self.p, t).and_then(|p| p.get_mut(name)).and_then(|tr| tr.mods.get_mut(i)) {
                        mr.amount = a;
                    }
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
        Self::title(ctx, c, Icon::Key, &t!("editor.ins.key", target = t.label(&self.p), prop = crate::i18n::upper(&prop_label(prop))));
        if let Some(r) = c.next(ROW) {
            let mut e = key.ease;
            if self.kit.ease(&mut ctx.ui, &ctx.gfx, "key_ease", r, t!("editor.ins.ease_next"), &mut e) {
                // A drag in the curve editor is one undo step.
                let continuing = ctx.ui.down && !ctx.ui.pressed && self.p.top_label() == Some(t!("editor.hist.key_ease"));
                if !continuing {
                    self.p.checkpoint_named(t!("editor.hist.key_ease"));
                }
                if let Some(k) = props_mut(&mut self.p, t).and_then(|p| p.get_mut(prop)).and_then(|tr| tr.keys.get_mut(idx)) {
                    k.ease = e;
                }
            }
        }
        if let Some(r) = c.next(64.0) {
            draw_rectangle(r.x, r.y, r.w, r.h, FIELD);
            hair(r, HAIR);
            kit::curve(Rect::new(r.x + 10.0, r.y + 8.0, r.w - 20.0, r.h - 16.0), key.ease, ctx.stage.accent, 2.0);
        }
        if let Some(v) = self.num(ctx, c, "key_t", t!("editor.ins.time"), key.t as f32, Num::new(0.0, self.p.duration() as f32, key.t as f32).per_px(0.002).decimals(3).unit(" s")) {
            if let Some(tr) = props_mut(&mut self.p, t).and_then(|p| p.get_mut(prop)) {
                tr.keys[idx].t = v as f64;
                let moved = tr.keys[idx];
                tr.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
                let ni = tr.keys.iter().position(|k| *k == moved).unwrap_or(idx);
                self.sel = Sel::Key { target: t.clone(), prop: prop.to_string(), idx: ni };
            }
        }
        let (go, del) = self.btn2(ctx, c, ("key_go", t!("editor.ins.go_key"), Icon::Right), ("key_del", t!("editor.ins.delete_key"), Icon::Trash));
        if go {
            self.pending.push(Do::Seek(key.t));
        }
        if del {
            self.delete_selection();
        }
    }

    // ---- sections

    fn ins_section(&mut self, ctx: &mut Ctx, c: &mut Col, i: usize) {
        let Some(part) = self.p.level.show.parts.get(i).cloned() else {
            self.sel = Sel::None;
            return;
        };
        Self::title(ctx, c, Icon::Section, t!("editor.ins.section"));
        let names: Vec<&str> = timeline::SECTIONS.iter().map(|s| timeline::section_name(*s)).collect();
        let si = timeline::SECTIONS.iter().position(|s| *s == part.section).unwrap_or(0);
        if let Some(k) = self.drop(ctx, c, "sec_kind", t!("editor.ins.type"), &names, si) {
            self.p.level.show.parts[i].section = timeline::SECTIONS[k];
        }
        Self::note_line(ctx, c, &t!("editor.ins.span", from = fmt_clock(part.t), to = fmt_clock(part.end), secs = format!("{:.1}", part.end - part.t)), TEXT);
        Self::note_line(ctx, c, t!("editor.ins.section_note"), TEXT_DIM);
        let (split, merge) = self.btn2(ctx, c, ("sec_split", t!("editor.ins.split"), Icon::Knife), ("sec_merge", t!("editor.ins.merge"), Icon::Left));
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
        if self.btn(ctx, c, "sec_loop", t!("editor.ins.loop_section"), Some(Icon::Loop), false) {
            self.loop_in = part.t;
            self.loop_out = part.end;
            self.looping = true;
        }
    }

    // ---- a sung word

    fn ins_word(&mut self, ctx: &mut Ctx, c: &mut Col, i: usize) {
        let Some(w) = self.p.level.words.get(i).cloned() else {
            self.sel = Sel::Lyrics;
            return;
        };
        Self::title(ctx, c, Icon::Mic, t!("editor.ins.word_title"));
        if let Some(text) = self.text_row(ctx, c, &format!("wd_{i}"), t!("editor.ins.word"), &w.w, "") {
            self.p.level.words[i].w = text;
        }
        let dur = self.p.duration() as f32;
        if let Some(v) = self.num(ctx, c, "wd_t", t!("editor.ins.starts"), w.t as f32, Num::new(0.0, dur, w.t as f32).per_px(0.002).decimals(3).unit(" s")) {
            let len = w.e - w.t;
            self.p.level.words[i].t = v as f64;
            self.p.level.words[i].e = v as f64 + len;
        }
        if let Some(v) = self.num(ctx, c, "wd_e", t!("editor.ins.ends"), w.e as f32, Num::new(w.t as f32 + 0.02, dur, w.e as f32).per_px(0.002).decimals(3).unit(" s")) {
            self.p.level.words[i].e = v as f64;
        }
        if let Some(v) = self.num(ctx, c, "wd_l", t!("editor.ins.line"), w.l as f32, Num::new(0.0, 999.0, w.l as f32).per_px(0.05).decimals(0)) {
            self.p.level.words[i].l = v.round() as u32;
        }
        if let Some(r) = c.next(ROW) {
            let mut b = w.b;
            if self.kit.checkbox(&mut ctx.ui, &ctx.gfx, "wd_b", r, t!("editor.ins.backing"), &mut b) {
                self.p.level.words[i].b = b;
            }
        }
        let (start, del) = self.btn2(ctx, c, ("wd_here", t!("editor.ins.start_here"), Icon::Marker), ("wd_del", t!("editor.ins.delete"), Icon::Trash));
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
        Self::title(ctx, c, Icon::Sine, &t!("editor.ins.modulator", id = crate::i18n::upper(&m.id)));
        if let Some(k) = self.drop(ctx, c, "md_src", t!("editor.ins.source"), &sources(), source_idx(m.source)) {
            self.p.level.doc.modulators[i].source = source_of(k, m.source);
        }
        match m.source {
            Source::Lfo(b) => {
                if let Some(v) = self.num(ctx, c, "md_lfo", t!("editor.ins.period"), b, Num::new(0.25, 64.0, 4.0).per_px(0.02).decimals(2).unit(t!("editor.ins.unit_beats"))) {
                    self.p.level.doc.modulators[i].source = Source::Lfo(v);
                }
            }
            Source::Noise(s) => {
                if let Some(v) = self.num(ctx, c, "md_noise", t!("editor.tool.speed"), s, Num::new(0.05, 20.0, 1.0).per_px(0.01)) {
                    self.p.level.doc.modulators[i].source = Source::Noise(v);
                }
            }
            _ => {}
        }
        if let Some(v) = self.num(ctx, c, "md_a", t!("editor.ins.attack"), m.attack, Num::new(0.0, 2.0, 0.0).per_px(0.001).decimals(3).unit(" s")) {
            self.p.level.doc.modulators[i].attack = v;
        }
        if let Some(v) = self.num(ctx, c, "md_d", t!("editor.ins.decay"), m.decay, Num::new(0.0, 4.0, 0.25).per_px(0.002).decimals(3).unit(" s")) {
            self.p.level.doc.modulators[i].decay = v;
        }
        let users = self.mod_users(&m.id);
        Self::note_line(ctx, c, &if users.is_empty() { t!("editor.ins.mod_unused").to_string() } else { t!("editor.ins.drives", list = users.join(", ")) }, TEXT_DIM);
        if self.btn(ctx, c, "md_del", t!("editor.ins.delete_mod"), Some(Icon::Trash), false) {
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
                        out.push(format!("{} {}", t.label(&self.p), prop_label(name)));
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
        Self::title(ctx, c, Icon::Bolt, t!("editor.ins.trigger"));
        if let Some(k) = self.drop(ctx, c, "tg_when", t!("editor.ins.when"), &whens(), when_idx(&tr.when)) {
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
                if let Some(v) = self.num(ctx, c, "tg_t", t!("editor.ins.at"), *at as f32, Num::new(0.0, self.p.duration() as f32, *at as f32).per_px(0.002).decimals(3).unit(" s")) {
                    self.p.level.doc.triggers[i].when = When::Time(v as f64);
                }
                if self.btn(ctx, c, "tg_th", t!("editor.ins.at_playhead"), Some(Icon::Marker), false) {
                    self.p.level.doc.triggers[i].when = When::Time(self.t);
                }
            }
            When::Section(s) => {
                let si = SECTION_KEYS.iter().position(|k| k == s).unwrap_or(3);
                let names: Vec<&str> = timeline::SECTIONS.iter().map(|s| timeline::section_name(*s)).collect();
                if let Some(k) = self.drop(ctx, c, "tg_sec", t!("editor.ins.section_label"), &names, si) {
                    self.p.level.doc.triggers[i].when = When::Section(SECTION_KEYS[k].into());
                }
            }
            When::Word(w) => {
                if let Some(text) = self.text_row(ctx, c, &format!("tg_word{i}"), t!("editor.ins.word"), w, t!("editor.ins.any_word")) {
                    self.p.level.doc.triggers[i].when = When::Word(text);
                }
            }
            _ => {}
        }
        if let Some(k) = self.drop(ctx, c, "tg_then", t!("editor.ins.do"), &actions(), action_idx(&tr.then)) {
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
                if let Some(k) = self.drop(ctx, c, "tg_fx", t!("editor.action.fx"), &fx_names(), fi) {
                    self.p.level.doc.triggers[i].then = Action::Fx { fx: FXS[k].into(), dur };
                }
                if let Some(v) = self.num(ctx, c, "tg_fxd", t!("editor.ins.length"), dur as f32, Num::new(0.05, 10.0, 0.3).per_px(0.005).unit(" s")) {
                    self.p.level.doc.triggers[i].then = Action::Fx { fx, dur: v as f64 };
                }
            }
            Action::CameraKick { shake, zoom } => {
                if let Some(v) = self.num(ctx, c, "tg_sh", t!("editor.ins.shake"), shake, Num::new(0.0, 60.0, 6.0).per_px(0.05)) {
                    self.p.level.doc.triggers[i].then = Action::CameraKick { shake: v, zoom };
                }
                if let Some(v) = self.num(ctx, c, "tg_zm", t!("editor.ins.zoom_punch"), zoom, Num::new(-0.5, 0.5, 0.03).per_px(0.0005).decimals(3)) {
                    self.p.level.doc.triggers[i].then = Action::CameraKick { shake, zoom: v };
                }
            }
            Action::Burst { layer, count } => {
                let ids: Vec<String> = self.p.level.doc.layers.iter().filter(|l| l.kind == LayerKind::Particles).map(|l| l.id.clone()).collect();
                if ids.is_empty() {
                    Self::note_line(ctx, c, t!("editor.ins.need_particles"), AMBER);
                } else {
                    let labels: Vec<String> = ids.iter().map(|id| Target::Layer(id.clone()).label(&self.p)).collect();
                    let names: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                    let li = ids.iter().position(|x| *x == layer).unwrap_or(0);
                    if let Some(k) = self.drop(ctx, c, "tg_bl", t!("editor.ins.layer_label"), &names, li) {
                        self.p.level.doc.triggers[i].then = Action::Burst { layer: ids[k].clone(), count };
                    } else if layer.is_empty() {
                        self.p.level.doc.triggers[i].then = Action::Burst { layer: ids[0].clone(), count };
                    }
                }
                if let Some(v) = self.num(ctx, c, "tg_bc", t!("editor.ins.count"), count as f32, Num::new(1.0, 500.0, 30.0).per_px(0.5).decimals(0)) {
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
                if let Some(k) = self.drop(ctx, c, "tg_pt", t!("editor.ins.target"), &names, ti) {
                    let specs = specs_for(&self.p, &targets[k]);
                    let first = specs.iter().find(|s| matches!(s.1, Value::F(_))).map(|s| s.0).unwrap_or("opacity");
                    self.p.level.doc.triggers[i].then = Action::Pulse { target: target_key(&targets[k]), prop: first.into(), delta, dur };
                }
                let specs: Vec<PropSpec> = specs_for(&self.p, &cur_t).into_iter().filter(|s| matches!(s.1, Value::F(_))).collect();
                if !specs.is_empty() {
                    let labels: Vec<String> = specs.iter().map(|s| prop_label(s.0)).collect();
                    let names: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                    let pi = specs.iter().position(|s| s.0 == prop).unwrap_or(0);
                    if let Some(k) = self.drop(ctx, c, "tg_pp", t!("editor.ins.prop"), &names, pi) {
                        if let Action::Pulse { prop, .. } = &mut self.p.level.doc.triggers[i].then {
                            *prop = specs[k].0.into();
                        }
                    }
                    let range = specs.get(pi).map(|s| s.3 - s.2).unwrap_or(1.0);
                    if let Some(v) = self.num(ctx, c, "tg_pd", t!("editor.ins.by"), delta, Num::new(-range, range, 0.0).per_px(range / 500.0)) {
                        if let Action::Pulse { delta, .. } = &mut self.p.level.doc.triggers[i].then {
                            *delta = v;
                        }
                    }
                }
                if let Some(v) = self.num(ctx, c, "tg_pdur", t!("editor.ins.length"), dur as f32, Num::new(0.02, 8.0, 0.25).per_px(0.004).unit(" s")) {
                    if let Action::Pulse { dur, .. } = &mut self.p.level.doc.triggers[i].then {
                        *dur = v as f64;
                    }
                }
            }
            Action::Flip { dur } => {
                if let Some(v) = self.num(ctx, c, "tg_fl", t!("editor.ins.length"), dur as f32, Num::new(0.2, 30.0, 2.0).per_px(0.01).unit(" s")) {
                    self.p.level.doc.triggers[i].then = Action::Flip { dur: v as f64 };
                }
                Self::note_line(ctx, c, t!("editor.ins.flip_note"), TEXT_DIM);
            }
        }
        let windowed = tr.from.is_some() || tr.until.is_some();
        if let Some(r) = c.next(ROW) {
            let mut on = windowed;
            if self.kit.checkbox(&mut ctx.ui, &ctx.gfx, "tg_win", r, t!("editor.ins.window"), &mut on) {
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
            if let Some(v) = self.num(ctx, c, "tg_from", t!("editor.ins.from"), f, Num::new(0.0, dur, f).per_px(0.005).unit(" s")) {
                self.p.level.doc.triggers[i].from = Some(v as f64);
            }
            if let Some(v) = self.num(ctx, c, "tg_until", t!("editor.ins.until"), u, Num::new(0.0, dur, u).per_px(0.005).unit(" s")) {
                self.p.level.doc.triggers[i].until = Some(v as f64);
            }
        }
        if let Some(r) = c.next(ROW) {
            draw::text_t(&ctx.gfx, F::UiSemi, t!("editor.ins.difficulties"), r.x + 2.0, r.y + r.h / 2.0 + 1.0, 13.0, 0.04, TEXT_DIM, Align::Left);
            let x0 = r.x + r.w * 0.42;
            let w = (r.w * 0.58 - 8.0) / 5.0;
            for (k, d) in Difficulty::WITH_ULTRA.iter().enumerate() {
                let key = d.name().to_lowercase();
                let on = tr.difficulties.is_empty() || tr.difficulties.contains(&key);
                let br = Rect::new(x0 + k as f32 * (w + 2.0), r.y + 2.0, w, r.h - 4.0);
                let over = ctx.ui.hover(br);
                draw_rectangle(br.x, br.y, br.w, br.h, if on { alpha(d.color(), 0.3) } else if over { PANEL_HI } else { FIELD });
                hair(br, if on { d.color() } else { HAIR });
                draw::text_t(&ctx.gfx, F::UiBold, &d.name()[..1], br.x + br.w / 2.0, br.y + br.h / 2.0 + 1.0, 12.0, 0.0, if on { WHITE } else { TEXT_FAINT }, Align::Center);
                if over && ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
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
        if self.btn(ctx, c, "tg_del", t!("editor.ins.delete_trigger"), Some(Icon::Trash), false) {
            self.delete_selection();
        }
    }

    // ---- markers

    fn ins_marker(&mut self, ctx: &mut Ctx, c: &mut Col, i: usize) {
        let Some(m) = self.markers.get(i).cloned() else {
            self.sel = Sel::None;
            return;
        };
        Self::title(ctx, c, Icon::Marker, t!("editor.ins.marker"));
        if let Some(name) = self.text_row(ctx, c, &format!("mk_name{i}"), t!("editor.ins.name"), &m.name, "") {
            self.markers[i].name = name;
        }
        if let Some(v) = self.num(ctx, c, "mk_t", t!("editor.ins.time"), m.t as f32, Num::new(0.0, self.p.duration() as f32, m.t as f32).per_px(0.002).decimals(3).unit(" s")) {
            self.markers[i].t = v as f64;
        }
        let (go, del) = self.btn2(ctx, c, ("mk_go", t!("editor.ins.go_to"), Icon::Right), ("mk_del", t!("editor.ins.delete"), Icon::Trash));
        if go {
            self.pending.push(Do::Seek(m.t));
        }
        if del {
            self.delete_selection();
        }
    }

    // ---- validate / stats

    /// The current issues (recomputed at most every 0.6 s; cheap enough for the status bar).
    pub(super) fn issues(&mut self) -> &[super::validate::Issue] {
        let now = get_time();
        if now - self.issues_at > 0.6 || self.issues_diff != self.diff {
            self.issues_at = now;
            self.issues_diff = self.diff;
            let c = super::validate::Check { diff: self.diff, duration: self.p.duration(), bpm: self.p.level.bpm, offset: self.p.level.offset, show: &self.p.level.show, doc: &self.p.level.doc, song_dir: &self.p.entry.dir };
            let mut v = super::validate::check_chart(self.notes(), &c);
            v.extend(super::validate::check_doc(&c));
            v.sort_by(|a, b| a.severity.cmp(&b.severity).then(a.t.total_cmp(&b.t)));
            self.issues = v;
        }
        &self.issues
    }

    fn draw_validate(&mut self, ctx: &mut Ctx, area: Rect) {
        use super::validate::Severity;
        let issues = self.issues().to_vec();
        let count = |s: Severity| issues.iter().filter(|i| i.severity == s).count();
        let (ne, nw, nh) = (count(Severity::Error), count(Severity::Warning), count(Severity::Hint));
        let head = Rect::new(area.x + 12.0, area.y + 10.0, area.w - 24.0, 52.0);
        draw_rectangle(head.x, head.y, head.w, head.h, FIELD);
        hair(head, HAIR);
        let cw = head.w / 3.0;
        for (k, (n, label, col, icon)) in [(ne, t!("editor.val.errors"), CORAL, Icon::Error), (nw, t!("editor.val.warnings"), AMBER, Icon::Warning), (nh, t!("editor.val.hints"), TEXT_DIM, Icon::Info)].iter().enumerate() {
            let x = head.x + k as f32 * cw;
            icons::draw(*icon, vec2(x + 20.0, head.y + 26.0), 18.0, if *n > 0 { *col } else { TEXT_FAINT });
            draw::text_t(&ctx.gfx, F::Mono, &format!("{n}"), x + 38.0, head.y + 20.0, 20.0, 0.0, if *n > 0 { WHITE } else { TEXT_FAINT }, Align::Left);
            draw::text_t(&ctx.gfx, F::UiBold, label, x + 38.0, head.y + 38.0, 10.0, 0.2, TEXT_DIM, Align::Left);
        }
        let fixable = issues.iter().filter(|i| i.fix.is_some() && i.severity != Severity::Hint).count();
        let br = Rect::new(area.x + 12.0, head.y + head.h + 8.0, area.w - 24.0, 30.0);
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "val_fixall", br, &t!("editor.val.fix_all", n = fixable), Some(Icon::Wand), fixable > 0, fixable > 0) {
            self.p.checkpoint_named(t!("editor.hist.fix_all"));
            let c = super::validate::Check { diff: self.diff, duration: self.p.duration(), bpm: self.p.level.bpm, offset: self.p.level.offset, show: &self.p.level.show.clone(), doc: &self.p.level.doc.clone(), song_dir: &self.p.entry.dir.clone() };
            let mut notes = self.notes().clone();
            let n = super::validate::fix_all(&mut notes, &c, Severity::Warning);
            *self.notes_mut() = notes;
            self.sel = Sel::None;
            self.issues_at = 0.0;
            self.say(tn!("editor.val.applied", n), MINT);
        }
        let list = Rect::new(area.x, br.y + br.h + 8.0, area.w, area.y + area.h - br.y - br.h - 8.0);
        if issues.is_empty() {
            icons::draw(Icon::Shield, vec2(list.x + list.w / 2.0, list.y + 60.0), 40.0, MINT);
            draw::text_t(&ctx.gfx, F::UiBold, t!("editor.val.none"), list.x + list.w / 2.0, list.y + 104.0, 13.0, 0.2, TEXT, Align::Center);
            draw::text_t(&ctx.gfx, F::Ui, &t!("editor.val.ready", diff = self.diff.name()), list.x + list.w / 2.0, list.y + 126.0, 13.0, 0.0, TEXT_DIM, Align::Center);
            return;
        }
        // Rows: icon, time, message (two lines), fix button.
        let row = 54.0;
        self.kit.scroll(&mut ctx.ui, list, &mut self.ins_scroll, issues.len() as f32 * row);
        let mut go: Option<usize> = None;
        let mut fix: Option<usize> = None;
        for (k, is) in issues.iter().enumerate() {
            let y = list.y + k as f32 * row - self.ins_scroll;
            if y < list.y - 1.0 || y + row > list.y + list.h {
                continue;
            }
            let r = Rect::new(list.x + 8.0, y, list.w - 20.0, row - 4.0);
            let over = ctx.ui.hover(r);
            draw_rectangle(r.x, r.y, r.w, r.h, if over { PANEL_HI } else { alpha(FIELD, 0.5) });
            let (col, icon) = match is.severity {
                Severity::Error => (CORAL, Icon::Error),
                Severity::Warning => (AMBER, Icon::Warning),
                Severity::Hint => (TEXT_DIM, Icon::Info),
            };
            draw_rectangle(r.x, r.y, 2.0, r.h, col);
            icons::draw(icon, vec2(r.x + 16.0, r.y + 16.0), 15.0, col);
            draw::text_t(&ctx.gfx, F::Mono, &format!("{}  ·  {}  ·  {}", fmt_clock(is.t), crate::i18n::upper(is.severity.name()), is.code), r.x + 32.0, r.y + 15.0, 11.0, 0.0, TEXT_DIM, Align::Left);
            let fix_w = if is.fix.is_some() { 98.0 } else { 0.0 };
            let lines = crate::ui::wrap_text(&ctx.gfx, F::Ui, &is.message, 13.0, 0.0, r.w - 40.0 - fix_w);
            for (li, l) in lines.iter().take(2).enumerate() {
                draw::text_t(&ctx.gfx, F::Ui, l, r.x + 32.0, r.y + 31.0 + li as f32 * 15.0, 13.0, 0.0, TEXT, Align::Left);
            }
            if let Some(f) = &is.fix {
                let fr = Rect::new(r.x + r.w - fix_w - 4.0, r.y + 8.0, fix_w, 26.0);
                if self.kit.button(&mut ctx.ui, &ctx.gfx, &format!("val_fix{k}"), fr, &crate::i18n::upper(&f.label()), None, false, true) {
                    fix = Some(k);
                }
            }
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                go = Some(k);
            }
        }
        if let Some(k) = fix {
            // Check again first: the list can be up to 0.6 s old.
            let old = &issues[k];
            self.issues_at = -10.0;
            let fresh = self.issues().iter().find(|i| i.code == old.code && i.notes == old.notes && (i.t - old.t).abs() < 1e-6).and_then(|i| i.fix.clone());
            if fresh.is_none() {
                self.say(t!("editor.val.gone"), TEXT_DIM);
            }
            if let Some(f) = fresh {
                self.p.checkpoint_named(t!("editor.hist.fix"));
                let mut notes = self.notes().clone();
                super::validate::apply_fix(&mut notes, &f);
                *self.notes_mut() = notes;
                self.sel = Sel::None;
                self.issues_at = 0.0;
            }
        } else if let Some(k) = go {
            let is = &issues[k];
            if !is.notes.is_empty() {
                self.sel = Sel::Notes(is.notes.clone());
            }
            let t = (is.t - 1.0).max(0.0);
            self.pending.push(Do::Seek(t));
            self.tl.t0 = is.t - 2.0;
        }
    }

    fn draw_stats(&mut self, ctx: &mut Ctx, area: Rect) {
        let st = super::stats::compute(self.notes(), self.diff, self.p.duration(), &self.p.level.show);
        let mut c = Col { x: area.x + 12.0, y: area.y + 10.0 - self.ins_scroll, w: area.w - 26.0, top: area.y + 2.0, bottom: area.y + area.h - 2.0 };
        // Headline numbers.
        if let Some(r) = c.next(58.0) {
            draw_rectangle(r.x, r.y, r.w, r.h, FIELD);
            hair(r, HAIR);
            let cw = r.w / 4.0;
            for (k, (v, l)) in [(format!("{}", st.count), t!("editor.dock.balls")), (format!("{}", st.level), t!("editor.stats.level")), (format!("{:.1}", st.peak_nps), t!("editor.stats.peak")), (format!("{:.1}", st.avg_nps), t!("editor.stats.avg"))].iter().enumerate() {
                let x = r.x + k as f32 * cw + cw / 2.0;
                draw::text_t(&ctx.gfx, F::Mono, v, x, r.y + 22.0, 20.0, 0.0, if k == 1 { self.diff.color() } else { WHITE }, Align::Center);
                draw::text_t(&ctx.gfx, F::UiBold, l, x, r.y + 44.0, 10.0, 0.2, TEXT_DIM, Align::Center);
            }
        }
        Self::title(ctx, &mut c, Icon::Chart, t!("editor.stats.density"));
        if let Some(r) = c.next(110.0) {
            draw_rectangle(r.x, r.y, r.w, r.h, FIELD);
            hair(r, HAIR);
            let dur = self.p.duration().max(1.0);
            for part in &self.p.level.show.parts {
                let (a, b) = (r.x + (part.t / dur) as f32 * r.w, r.x + (part.end / dur) as f32 * r.w);
                draw_rectangle(a, r.y + 1.0, (b - a - 1.0).max(1.0), r.h - 2.0, alpha(timeline::section_color(part.section), 0.12));
            }
            let maxv = st.nps.iter().copied().fold(1.0f32, f32::max);
            let bw = r.w / st.nps.len().max(1) as f32;
            for (i, v) in st.nps.iter().enumerate() {
                let h = v / maxv * (r.h - 12.0);
                draw_rectangle(r.x + i as f32 * bw, r.y + r.h - 4.0 - h, bw.max(1.0) - 0.5, h, alpha(self.diff.color(), 0.85));
            }
            let px = r.x + (self.t / dur) as f32 * r.w;
            draw_rectangle(px, r.y, 1.5, r.h, WHITE);
            draw::text_t(&ctx.gfx, F::Mono, &t!("editor.stats.max", v = format!("{maxv:.0}")), r.x + r.w - 6.0, r.y + 10.0, 10.0, 0.0, TEXT_FAINT, Align::Right);
        }
        Self::title(ctx, &mut c, Icon::Ball, t!("editor.stats.kinds"));
        let maxk = st.per_kind.iter().map(|(_, n)| *n).max().unwrap_or(1).max(1);
        for (k, n) in st.per_kind.iter().filter(|(_, n)| *n > 0) {
            if let Some(r) = c.next(22.0) {
                draw_ball(&ctx.gfx, *k, vec2(r.x + 10.0, r.y + 11.0), 14.0, 1.0);
                draw::text_t(&ctx.gfx, F::UiSemi, kind_label(*k), r.x + 24.0, r.y + 12.0, 12.0, 0.1, TEXT, Align::Left);
                let bx = r.x + 110.0;
                let bw = (r.w - 160.0) * *n as f32 / maxk as f32;
                draw_rectangle(bx, r.y + 6.0, bw.max(2.0), 10.0, alpha(kind_color(*k), 0.8));
                draw::text_t(&ctx.gfx, F::Mono, &format!("{n}"), r.x + r.w, r.y + 12.0, 12.0, 0.0, TEXT_DIM, Align::Right);
            }
        }
        Self::title(ctx, &mut c, Icon::Section, t!("editor.tl.sections"));
        for s in &st.sections {
            if let Some(r) = c.next(20.0) {
                draw_rectangle(r.x, r.y + 3.0, 3.0, r.h - 6.0, timeline::section_color(s.section));
                draw::text_t(&ctx.gfx, F::UiBold, timeline::section_name(s.section), r.x + 10.0, r.y + 11.0, 11.0, 0.18, TEXT, Align::Left);
                draw::text_t(&ctx.gfx, F::Mono, &format!("{}–{}", fmt_clock(s.t0), fmt_clock(s.t1)), r.x + 92.0, r.y + 11.0, 11.0, 0.0, TEXT_DIM, Align::Left);
                draw::text_t(&ctx.gfx, F::Mono, &format!("{} · {:.1}/s", s.count, s.nps), r.x + r.w, r.y + 11.0, 11.0, 0.0, TEXT, Align::Right);
            }
        }
        Self::title(ctx, &mut c, Icon::Path, t!("editor.stats.shape"));
        for (k, v) in [(t!("editor.stats.with_path"), format!("{}", st.with_path)), (t!("editor.stats.with_speed"), format!("{}", st.with_speed)), (t!("editor.stats.max_jump"), t!("editor.stats.lane", v = format!("{:.2}", st.max_jump))), (t!("editor.stats.mean_gap"), format!("{:.3} s", st.mean_gap))] {
            if let Some(r) = c.next(20.0) {
                draw::text_t(&ctx.gfx, F::Ui, k, r.x + 2.0, r.y + 10.0, 13.0, 0.0, TEXT_DIM, Align::Left);
                draw::text_t(&ctx.gfx, F::Mono, &v, r.x + r.w, r.y + 10.0, 12.0, 0.0, TEXT, Align::Right);
            }
        }
        Self::title(ctx, &mut c, Icon::Layers, t!("editor.stats.all"));
        for d in Difficulty::WITH_ULTRA {
            if !self.p.level.has[d.index()] {
                continue;
            }
            let ns = &self.p.level.notes[d.index()];
            let s = super::stats::compute(ns, d, self.p.duration(), &self.p.level.show);
            if let Some(r) = c.next(22.0) {
                draw_rectangle(r.x, r.y + 3.0, 3.0, r.h - 6.0, d.color());
                draw::text_t(&ctx.gfx, F::UiBold, d.name(), r.x + 10.0, r.y + 11.0, 11.0, 0.16, if d == self.diff { WHITE } else { TEXT_DIM }, Align::Left);
                draw::text_t(&ctx.gfx, F::Mono, &tn!("editor.stats.diff_line", s.count, smash = s.of(NoteKind::Smash), lv = s.level, peak = format!("{:.1}", s.peak_nps)), r.x + r.w, r.y + 11.0, 11.0, 0.0, TEXT, Align::Right);
            }
        }
        let content = c.y + self.ins_scroll - area.y + 16.0;
        self.kit.scroll(&mut ctx.ui, area, &mut self.ins_scroll, content);
    }
}

/// "zoomblur" -> "Zoom blur", "sx" -> "Scale X" … in the player's language.
pub fn prop_label(name: &str) -> String {
    let s = match name {
        "x" => t!("editor.prop.x"),
        "y" => t!("editor.prop.y"),
        "z" => t!("editor.prop.z"),
        "rot" => t!("editor.prop.rot"),
        "sx" => t!("editor.prop.sx"),
        "sy" => t!("editor.prop.sy"),
        "w" => t!("editor.chrome.width"),
        "h" => t!("editor.ins.height"),
        "zoomblur" => t!("editor.prop.zoomblur"),
        "desat" => t!("editor.prop.desat"),
        "chroma" => t!("editor.prop.chroma"),
        "sides" => t!("editor.prop.sides"),
        "inner" => t!("editor.prop.inner"),
        "opacity" => t!("editor.prop.opacity"),
        "color" => t!("editor.ins.colour"),
        "glow" => t!("editor.prop.glow"),
        "thickness" => t!("editor.prop.thickness"),
        "size" => t!("editor.ins.size"),
        "tracking" => t!("editor.prop.tracking"),
        "rate" => t!("editor.prop.rate"),
        "life" => t!("editor.prop.life"),
        "speed" => t!("editor.tool.speed"),
        "spread" => t!("editor.prop.spread"),
        "angle" => t!("editor.prop.angle"),
        "gravity" => t!("editor.prop.gravity"),
        "bars" => t!("editor.prop.bars"),
        "gap" => t!("editor.prop.gap"),
        "height" => t!("editor.ins.height"),
        "beams" => t!("editor.prop.beams"),
        "length" => t!("editor.ins.length"),
        "zoom" => t!("editor.prop.zoom"),
        "roll" => t!("editor.prop.roll"),
        "flip" => t!("editor.trig.flip"),
        "shake" => t!("editor.ins.shake"),
        "yaw" => t!("editor.prop.yaw"),
        "horizon" => t!("editor.prop.horizon"),
        "grid" => t!("editor.prop.grid"),
        "top" => t!("editor.prop.top"),
        "bottom" => t!("editor.prop.bottom"),
        "accent" => t!("editor.prop.accent"),
        "dust" => t!("editor.prop.dust"),
        "dim" => t!("editor.prop.dim"),
        "bloom" => t!("editor.prop.bloom"),
        "grain" => t!("editor.prop.grain"),
        "vignette" => t!("editor.prop.vignette"),
        "glitch" => t!("editor.prop.glitch"),
        "tint" => t!("editor.prop.tint"),
        n => {
            let mut s = n.to_string();
            if let Some(f) = s.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            return s;
        }
    };
    s.to_string()
}
