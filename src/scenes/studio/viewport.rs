//! The viewport: the level at the playhead, in three views.
//!
//!   * Game: the player's camera (the real game when its Studio render is available, else a
//!     drawn lane), with screen / backdrop layer gizmos;
//!   * Top: the lane from above, time running up the screen: every ball's flight path drawn,
//!     the best view for editing paths;
//!   * Side: depth against height: lobs (arc) and speeds.
//!
//! Click a ball to select it (Shift adds). With one ball selected (Select or Path tool) its
//! handles show: the landing spot, the launch point on the far wall, the curve handle at
//! mid-flight, the swing handle at a quarter; in the Side view the lob. The Speed tool drags a
//! ball's speed. Right-click a handle resets it.

use super::commands::{Command, Menu};
use super::icons::Icon;
use super::kit::{hair, HAIR};
use super::*;
use crate::chart::{flight_pos, flights, Flight, RAIL};
use crate::scenes::game::{BallMark, Game, FRAME};
use toki_level::doc::{self as ld, Space, Value};

/// Court length (game.rs `LEN`): the far wall's depth.
pub const LEN: f32 = 3.3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Game,
    Top,
    Side,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Game => "game",
            Mode::Top => "top",
            Mode::Side => "side",
        }
    }
    pub fn from_name(s: &str) -> Mode {
        match s {
            "top" => Mode::Top,
            "side" => Mode::Side,
            _ => Mode::Game,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Land,
    From,
    Curve,
    Swing,
    Arc,
}

enum VDrag {
    Handle { idx: usize, h: Handle },
    Speed { idx: usize, y0: f32, v0: f32 },
    Ball { idx: usize, x0: f32, mx0: f32 },
    Box { start: Vec2 },
    LayerMove { id: String, grab: Vec2, x0: f32, y0: f32 },
    LayerScale { id: String, sx0: f32, sy0: f32, d0: Vec2 },
    LayerRotate { id: String, rot0: f32, a0: f32 },
}

pub struct View {
    pub mode: Mode,
    /// The game preview (the real renderer), once created.
    pub game: Option<crate::scenes::game::Game>,
    pub paths: bool,
    pub landing: bool,
    pub safe: bool,
    pub gizmos: bool,
    /// The game's HUD (score, streak, life) over the preview.
    pub hud: bool,
    /// The menu bar's open menu (chrome.rs).
    pub menu_open: Option<usize>,
    /// QA: open this menu on the first frame.
    pub shot_menu: Option<usize>,
    pub autosaved: Option<f64>,
    /// Outliner layer drag-to-reorder: (layer index, pointer y at press).
    pub reorder: Option<(usize, f32)>,
    /// Balls tab: filter text and scroll.
    pub ball_query: String,
    pub ball_scroll: f32,
    drag: Option<VDrag>,
    /// The game frame's rect inside the viewport (16:9).
    frame: Rect,
    /// The game preview's last frame, and what it was last given (synced when they change).
    tex: Option<Texture2D>,
    game_diff: Option<Difficulty>,
    game_failed: bool,
    last_notes: Option<Vec<Note>>,
    last_doc: Option<ld::LevelDoc>,
    last_show: Option<crate::show::Show>,
    last_words: Option<Vec<super::project::LyricWord>>,
    last_timing: Option<(f64, f64)>,
    /// Pictures in the song folder (refreshed every few seconds) and when they were listed.
    pub pics: (f64, Vec<String>),
}

impl View {
    /// The game preview's last frame (the MCP server's screenshots).
    pub fn preview(&self) -> Option<&Texture2D> {
        self.tex.as_ref()
    }
}

impl Default for View {
    fn default() -> View {
        View { mode: Mode::Game, game: None, paths: true, landing: true, safe: false, gizmos: true, hud: false, menu_open: None, shot_menu: None, autosaved: None, reorder: None, ball_query: String::new(), ball_scroll: 0.0, drag: None, frame: Rect::new(0.0, 0.0, 1.0, 1.0), tex: None, game_diff: None, game_failed: false, last_notes: None, last_doc: None, last_show: None, last_words: None, last_timing: None, pics: (-10.0, Vec::new()) }
    }
}

pub(super) fn commands() -> Vec<Command> {
    vec![
        Command::new("view_game", "Game view", Menu::View, "Alt+1", |s, _| s.view.mode = Mode::Game).icon(Icon::ViewGame).check(|s| s.view.mode == Mode::Game),
        Command::new("view_top", "Top view (paths)", Menu::View, "Alt+2", |s, _| s.view.mode = Mode::Top).icon(Icon::ViewTop).check(|s| s.view.mode == Mode::Top),
        Command::new("view_side", "Side view (lob, speed)", Menu::View, "Alt+3", |s, _| s.view.mode = Mode::Side).icon(Icon::ViewSide).check(|s| s.view.mode == Mode::Side),
        Command::new("ov_paths", "Show ball paths", Menu::View, "Alt+P", |s, _| s.view.paths = !s.view.paths).icon(Icon::Path).sep().check(|s| s.view.paths),
        Command::new("ov_landing", "Show landing spots", Menu::View, "", |s, _| s.view.landing = !s.view.landing).check(|s| s.view.landing),
        Command::new("ov_safe", "Show the safe area", Menu::View, "", |s, _| s.view.safe = !s.view.safe).check(|s| s.view.safe),
        Command::new("ov_gizmos", "Show layer gizmos", Menu::View, "", |s, _| s.view.gizmos = !s.view.gizmos).check(|s| s.view.gizmos),
        Command::new("ov_hud", "Show the game HUD", Menu::View, "", |s, _| s.view.hud = !s.view.hud).check(|s| s.view.hud),
    ]
}

/// A ball's lane x at flight progress p (0 = far wall, 1 = paddle line): the game's own math.
pub fn fx(n: &Note, f: &Flight, p: f32) -> f32 {
    flight_pos(n, f, p).0
}

/// Its height above the lane at progress p.
pub fn fy(n: &Note, f: &Flight, p: f32) -> f32 {
    flight_pos(n, f, p).1
}

impl Studio {
    fn approach(&self) -> f64 {
        self.diff.approach()
    }

    /// Flight progress of ball `n` at song time `t` (may be outside 0..1).
    fn progress(&self, n: &Note, t: f64) -> f32 {
        let ft = n.flight_time(self.approach());
        (1.0 - (n.t - t) / ft) as f32
    }

    /// Every ball's flight for the current difficulty, exactly as the game flies them.
    pub(super) fn flights(&self) -> Vec<Flight> {
        flights(&self.p.entry.id, self.diff, self.notes(), self.approach())
    }

    /// Every frame: keep the game preview alive and in sync with the level and the playhead.
    pub(super) fn view_update(&mut self, ctx: &mut Ctx) {
        if self.view.game_diff.is_some_and(|d| d != self.diff) {
            if self.playing {
                self.stop(ctx);
            }
            self.view.game = None;
        }
        if self.view.game.is_none() && !self.view.game_failed {
            if ctx.cached(&self.p.entry.id).is_none() {
                ctx.put_cache(self.p.song.clone());
            }
            let g = Game::for_studio(ctx, &self.p.entry, self.diff);
            self.view.game = Some(g);
            self.view.game_diff = Some(self.diff);
            self.view.last_notes = None;
            self.view.last_doc = None;
            self.view.last_show = None;
            self.view.last_words = None;
            self.view.last_timing = None;
        }
        let timing = (self.p.level.bpm, self.p.level.offset);
        let timing_changed = self.view.last_timing != Some(timing);
        let words_changed = self.view.last_words.as_ref() != Some(&self.p.level.words);
        let notes_changed = timing_changed || self.view.last_notes.as_ref() != Some(self.notes());
        let doc_changed = self.view.last_doc.as_ref() != Some(&self.p.level.doc);
        let show_changed = self.view.last_show.as_ref() != Some(&self.p.level.show);
        let chart = notes_changed.then(|| {
            let mut c = self.p.chart(self.diff);
            c.notes = self.notes().clone();
            c
        });
        let t = self.t;
        let playing_game = self.playing && self.view.game.as_ref().is_some_and(|g| g.studio_playing());
        let Some(g) = self.view.game.as_mut() else { return };
        if timing_changed {
            g.studio_set_timing(timing.0, timing.1);
            self.view.last_timing = Some(timing);
        }
        if words_changed {
            g.studio_set_words(&serde_json::to_string(&self.p.level.words).unwrap_or_default());
            self.view.last_words = Some(self.p.level.words.clone());
        }
        if let Some(c) = chart {
            g.studio_set_chart(c);
            self.view.last_notes = Some(self.p.level.notes[self.diff.index()].clone());
        }
        if doc_changed {
            g.studio_set_doc(self.p.level.doc.clone());
            self.view.last_doc = Some(self.p.level.doc.clone());
        }
        if show_changed {
            g.studio_set_show(self.p.level.show.clone());
            self.view.last_show = Some(self.p.level.show.clone());
        }
        g.studio_set_hud(self.view.hud);
        if !playing_game && (g.studio_time() - t).abs() > 1e-4 {
            g.studio_seek(ctx, t);
        }
        let _ = g.update(ctx);
    }

    /// Before the Studio's own frame: the game preview renders offscreen into its texture.
    pub(super) fn view_render(&mut self, ctx: &mut Ctx, r: Rect) {
        if self.view.mode != Mode::Game {
            return;
        }
        let f = Self::frame_in(Rect::new(r.x, r.y + 34.0, r.w, r.h - 34.0));
        let k = ctx.gfx.fb_h / ctx.gfx.vh;
        // Native resolution (Retina included), up to 2880 px wide. Below Retina density the
        // frame is rendered at twice the size and scaled down (smooth thin lines without MSAA).
        let native = k * f.w;
        let ss = if native * 2.0 <= 2880.0 && k < 1.5 { 2.0 } else { 1.0 };
        let scale = (native * ss).min(2880.0) / f.w;
        let px = ((f.w * scale).round() as u32, (f.h * scale).round() as u32);
        if let Some(g) = self.view.game.as_mut() {
            self.view.tex = g.studio_render(ctx, px);
        }
    }

    pub(super) fn draw_viewport(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        draw_rectangle(r.x, r.y, r.w, r.h, hex(0x141618));
        // Tabs + overlay toggles strip.
        let bar = Rect::new(r.x, r.y, r.w, 34.0);
        draw_rectangle(bar.x, bar.y, bar.w, bar.h, kit::PANEL);
        draw_rectangle(bar.x, bar.y + bar.h - 1.0, bar.w, 1.0, HAIR);
        let mut mi = match self.view.mode {
            Mode::Game => 0,
            Mode::Top => 1,
            Mode::Side => 2,
        };
        let tabs = Rect::new(bar.x + 6.0, bar.y, 330.0f32.min(bar.w * 0.5), bar.h);
        if self.kit.tabs(&mut ctx.ui, &ctx.gfx, "vp_tabs", tabs, &[(Icon::ViewGame, t!("editor.vp.game")), (Icon::ViewTop, t!("editor.vp.top")), (Icon::ViewSide, t!("editor.vp.side"))], &mut mi) {
            self.view.mode = [Mode::Game, Mode::Top, Mode::Side][mi];
        }
        let mut x = bar.x + bar.w - 6.0;
        for (key, icon, tip, on, id) in [
            ("vp_hud", Icon::Chart, t!("editor.cmd.ov_hud"), self.view.hud, "ov_hud"),
            ("vp_safe", Icon::Fit, t!("editor.cmd.ov_safe"), self.view.safe, "ov_safe"),
            ("vp_giz", Icon::Shape, t!("editor.cmd.ov_gizmos"), self.view.gizmos, "ov_gizmos"),
            ("vp_land", Icon::Marker, t!("editor.cmd.ov_landing"), self.view.landing, "ov_landing"),
            ("vp_paths", Icon::Path, t!("editor.cmd.ov_paths"), self.view.paths, "ov_paths"),
        ] {
            x -= 30.0;
            if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, key, Rect::new(x, bar.y + 3.0, 28.0, 28.0), icon, tip, "", on, true) {
                self.pending.push(Do::Cmd(id));
            }
        }
        let body = Rect::new(r.x, bar.y + bar.h, r.w, r.h - bar.h);
        match self.view.mode {
            Mode::Game => self.draw_game_view(ctx, body),
            Mode::Top => self.draw_top_view(ctx, body),
            Mode::Side => self.draw_side_view(ctx, body),
        }
        hair(r, HAIR);
        let _ = acc;
    }

    // ------------------------------------------------------------ game view

    /// The 16:9 frame inside `body`.
    fn frame_in(body: Rect) -> Rect {
        let pad = 12.0;
        let (w, h) = (body.w - pad * 2.0, body.h - pad * 2.0);
        let (fw, fh) = if w / h > 16.0 / 9.0 { (h * 16.0 / 9.0, h) } else { (w, w * 9.0 / 16.0) };
        Rect::new(body.x + (body.w - fw) / 2.0, body.y + (body.h - fh) / 2.0, fw, fh)
    }

    /// Lane point (x, height, depth z) to the drawn lane's screen point (the schematic camera).
    fn lane_proj(f: Rect, x: f32, y: f32, z: f32) -> (Vec2, f32) {
        let s = 1.0 / (1.0 + z.max(-0.5) * 0.62);
        let cx = f.x + f.w / 2.0;
        let horizon = f.y + f.h * 0.30;
        let base = f.y + f.h * 0.92;
        let half = f.h * 0.52;
        (vec2(cx + x * half * s, horizon + (base - horizon) * s - y * half * 0.9 * s), s)
    }

    fn draw_game_view(&mut self, ctx: &mut Ctx, body: Rect) {
        let f = Self::frame_in(body);
        self.view.frame = f;
        let Some(tex) = self.view.tex.clone() else {
            self.draw_schematic(ctx, body, f);
            return;
        };
        draw_texture_ex(&tex, f.x, f.y, WHITE, DrawTextureParams { dest_size: Some(vec2(f.w, f.h)), ..Default::default() });
        let k = f.w / FRAME.x;
        let to = move |v: Vec2| vec2(f.x + v.x * k, f.y + v.y * k);
        let sel = self.sel_notes();
        let balls: Vec<BallMark> = self.view.game.as_ref().map(|g| g.studio_balls()).unwrap_or_default();
        // Paths of the balls in the air, landing spots, the selection.
        for b in &balls {
            let on = sel.binary_search(&b.src).is_ok();
            let col = kind_color(b.kind);
            if self.view.paths || on {
                let pts: Vec<Vec2> = b.path.iter().map(|p| to(*p)).collect();
                draw::aa_outline(&pts, if on { 2.2 } else { 1.2 }, alpha(col, if on { 0.9 } else { 0.35 }), false);
            }
            if self.view.landing {
                let lp = to(b.land);
                draw_ellipse_lines(lp.x, lp.y, (b.r * k * 1.4).max(8.0), (b.r * k * 0.45).max(3.0), 0.0, 1.5, alpha(col, 0.6));
            }
            if on {
                let p = to(b.pos);
                draw::aa_ring(p, (b.r * k + 5.0).max(9.0), 2.0, WHITE);
            }
        }
        // Selected balls that aren't in the air: their whole path, faint.
        if let Some(g) = self.view.game.as_ref() {
            for &i in sel.iter().filter(|i| !balls.iter().any(|b| b.src == **i)).take(32) {
                if let Some(b) = g.studio_ball(i) {
                    let pts: Vec<Vec2> = b.path.iter().map(|p| to(*p)).collect();
                    draw::aa_outline(&pts, 1.6, alpha(kind_color(b.kind), 0.5), false);
                    let lp = to(b.land);
                    draw::aa_diamond(lp, 5.0, alpha(kind_color(b.kind), 0.8));
                }
            }
        }
        let marks: Vec<(usize, Vec2, f32)> = balls.iter().map(|b| (b.src, to(b.pos), (b.r * k).max(9.0))).collect();
        // Draw tool: where a ball placed at the playhead would land, under the pointer.
        let m = ctx.ui.mouse;
        if self.tool == Tool::Draw && f.contains(m) && !marks.iter().any(|(_, p, r)| (m - *p).length() < *r) {
            if let Some(g) = self.view.game.as_ref() {
                let x = g.studio_lane_at((m - vec2(f.x, f.y)) * (FRAME.x / f.w), 0.0).unwrap_or(0.0).clamp(-1.0, 1.0);
                let x = (x * 20.0).round() / 20.0;
                if let Some((p, sc)) = g.studio_project(vec3(x, 0.0, 0.0)) {
                    let kind = KINDS[self.kind];
                    draw_ball(&ctx.gfx, kind, to(p) - vec2(0.0, 0.07 * sc * k), (0.14 * sc * k).max(14.0), 0.55);
                    draw::text_t(&ctx.gfx, F::Mono, &format!("{} {:+.2}", kind_label(kind), x), to(p).x + 16.0, to(p).y - 22.0, 12.0, 0.0, WHITE, Align::Left);
                }
            }
        }
        if self.view.gizmos {
            self.draw_layer_gizmos(ctx, f);
        }
        if self.view.safe {
            let s = Rect::new(f.x + f.w * 0.05, f.y + f.h * 0.05, f.w * 0.9, f.h * 0.9);
            hair(s, alpha(AMBER, 0.5));
        }
        hair(f, HAIR);
        self.handle_ball_clicks(ctx, body, &marks, move |s, idx, q| {
            s.view
                .game
                .as_ref()
                .and_then(|g| g.studio_ball(idx))
                .filter(|b| !b.path.is_empty())
                .map(|b| {
                    let i = ((q * (b.path.len() - 1) as f32).round() as usize).min(b.path.len() - 1);
                    to(b.path[i])
                })
                .unwrap_or(vec2(-1.0e5, -1.0e5))
        }, f);
    }

    /// Without the game preview: a drawn lane with the same flights.
    fn draw_schematic(&mut self, ctx: &mut Ctx, body: Rect, f: Rect) {
        let fl = self.flights();
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        // Backdrop.
        let st = &self.p.level.doc.stage;
        let top = ld::sample(st, ld::STAGE_PROPS, "top", self.t).c();
        let bot = ld::sample(st, ld::STAGE_PROPS, "bottom", self.t).c();
        draw::grad_v(f, Color::new(top[0], top[1], top[2], 1.0), Color::new(bot[0], bot[1], bot[2], 1.0));
        // The lane.
        let lane = ld::sample(&self.p.level.doc.lane, ld::LANE_PROPS, "color", self.t).c();
        let lane_col = Color::new(lane[0], lane[1], lane[2], 1.0);
        let pts = [Self::lane_proj(f, -RAIL, 0.0, 0.0).0, Self::lane_proj(f, RAIL, 0.0, 0.0).0, Self::lane_proj(f, RAIL, 0.0, LEN).0, Self::lane_proj(f, -RAIL, 0.0, LEN).0];
        draw::aa_poly(&pts, alpha(BG1, 0.85));
        for k in 0..=8 {
            let z = LEN * k as f32 / 8.0;
            let (a, _) = Self::lane_proj(f, -RAIL, 0.0, z);
            let (b, _) = Self::lane_proj(f, RAIL, 0.0, z);
            draw::aa_line(a, b, 1.0, alpha(lane_col, 0.08));
        }
        draw::aa_line(vec2(pts[0].x, pts[0].y), vec2(pts[3].x, pts[3].y), 2.0, alpha(lane_col, 0.7));
        draw::aa_line(vec2(pts[1].x, pts[1].y), vec2(pts[2].x, pts[2].y), 2.0, alpha(lane_col, 0.7));
        draw::aa_line(vec2(pts[3].x, pts[3].y), vec2(pts[2].x, pts[2].y), 2.0, alpha(lane_col, 0.35));
        // Balls in the air + paths.
        let sel = self.sel_notes();
        let approach = self.approach();
        let t = self.t;
        let notes = self.notes().clone();
        let start = notes.partition_point(|n| n.end() < t - 0.2);
        let mut marks: Vec<(usize, Vec2, f32)> = Vec::new();
        for (i, n) in notes.iter().enumerate().skip(start) {
            if n.t > t + approach * 3.2 {
                break;
            }
            let p = self.progress(n, t);
            let selected = sel.binary_search(&i).is_ok();
            if (self.view.paths && (0.0..=1.0).contains(&p)) || selected {
                let path: Vec<Vec2> = (0..=24).map(|k| {
                    let q = k as f32 / 24.0;
                    Self::lane_proj(f, fx(n, &fl[i], q), fy(n, &fl[i], q), (1.0 - q) * LEN).0
                }).collect();
                draw::aa_outline(&path, if selected { 2.0 } else { 1.2 }, alpha(kind_color(n.kind), if selected { 0.85 } else { 0.28 }), false);
            }
            if self.view.landing && (0.0..=1.0).contains(&p) {
                let (lp, s) = Self::lane_proj(f, n.x, 0.0, 0.0);
                draw_ellipse_lines(lp.x, lp.y, 16.0 * s, 5.0 * s, 0.0, 1.5, alpha(kind_color(n.kind), 0.5));
            }
            if !(-0.05..=1.02).contains(&p) {
                continue;
            }
            let (bp, s) = Self::lane_proj(f, fx(n, &fl[i], p), fy(n, &fl[i], p) + 0.06, (1.0 - p) * LEN);
            let size = 34.0 * s * f.h / 700.0;
            draw_ball(g, n.kind, bp, size, 1.0);
            if selected {
                draw::aa_ring(bp, size * 0.7, 2.0, WHITE);
            }
            marks.push((i, bp, size * 0.6));
        }
        // Paddle.
        let next = notes.iter().find(|n| n.t >= t - 0.05).map(|n| n.x).unwrap_or(0.0);
        let (pp, _) = Self::lane_proj(f, next, 0.0, 0.0);
        draw_rectangle(pp.x - f.w * 0.06, pp.y - 4.0, f.w * 0.12, 8.0, self.diff.color());
        // Screen / backdrop layers: outlines + gizmo for the selected one.
        if self.view.gizmos {
            self.draw_layer_gizmos(ctx, f);
        }
        if self.view.safe {
            let s = Rect::new(f.x + f.w * 0.05, f.y + f.h * 0.05, f.w * 0.9, f.h * 0.9);
            hair(s, alpha(AMBER, 0.5));
        }
        hair(f, HAIR);
        draw::text_t(&ctx.gfx, F::UiBold, t!("editor.vp.drawn_preview"), f.x + 10.0, f.y + 16.0, 11.0, 0.24, alpha(TEXT_FAINT, 0.9), Align::Left);
        self.handle_ball_clicks(ctx, body, &marks, move |s, idx, q| {
            let n = s.notes()[idx];
            fl.get(idx).map(|fi| Self::lane_proj(f, fx(&n, fi, q), fy(&n, fi, q), (1.0 - q) * LEN).0).unwrap_or(vec2(-1.0e5, -1.0e5))
        }, f);
        let _ = acc;
    }

    /// Selection, box-select, landing drags and path handles in the Game / Top views.
    /// `at(s, idx, p)` places a ball's path point on screen.
    fn handle_ball_clicks(&mut self, ctx: &mut Ctx, body: Rect, marks: &[(usize, Vec2, f32)], at: impl Fn(&Studio, usize, f32) -> Vec2, f: Rect) {
        let m = ctx.ui.mouse;
        let over = body.contains(m);
        let shift = kit::shift();
        let sel = self.sel_notes();
        if let Some((_, p, r)) = marks.iter().find(|(i, _, _)| sel.first() == Some(i)) {
            self.kit.anchor("vball:sel", Rect::new(p.x - r, p.y - r, r * 2.0, r * 2.0));
        }
        // Handles for a single selected ball.
        let mut handles: Vec<(Handle, Vec2)> = Vec::new();
        if sel.len() == 1 && matches!(self.tool, Tool::Select | Tool::Path) {
            let i = sel[0];
            if i < self.notes().len() {
                handles.push((Handle::Land, at(self, i, 1.0)));
                if self.tool == Tool::Path {
                    handles.push((Handle::From, at(self, i, 0.0)));
                    handles.push((Handle::Curve, at(self, i, 0.5)));
                    handles.push((Handle::Swing, at(self, i, 0.25)));
                }
            }
        }
        for (h, p) in &handles {
            let name = match h {
                Handle::Land => "handle:LAND",
                Handle::From => "handle:FROM",
                Handle::Curve => "handle:CURVE",
                Handle::Swing => "handle:SWING",
                Handle::Arc => "handle:LOB",
            };
            self.kit.anchor(name, Rect::new(p.x - 8.0, p.y - 8.0, 16.0, 16.0));
            let (col, label, side) = match h {
                Handle::Land => (WHITE, t!("editor.vp.h_land"), vec2(14.0, 10.0)),
                Handle::From => (CYAN, t!("editor.vp.h_from"), vec2(12.0, -16.0)),
                Handle::Curve => (AMBER, t!("editor.vp.h_curve"), vec2(-14.0, 0.0)),
                Handle::Swing => (FUCHSIA, t!("editor.vp.h_swing"), vec2(14.0, 4.0)),
                Handle::Arc => (MINT, t!("editor.vp.h_lob"), vec2(12.0, -12.0)),
            };
            let hot = (m - *p).length() < 10.0;
            draw::aa_diamond(*p, if hot { 9.5 } else { 7.5 }, col);
            draw::aa_diamond(*p, 3.0, BG0);
            // A tag with a dark plate, on its own side so close handles don't collide.
            let w = draw::measure(&ctx.gfx, F::UiBold, label, 10.0, 0.2) + 10.0;
            let tag = Rect::new(if side.x < 0.0 { p.x + side.x - w } else { p.x + side.x }, p.y + side.y - 8.0, w, 16.0);
            draw_rectangle(tag.x, tag.y, tag.w, tag.h, alpha(BG0, 0.8));
            draw_rectangle(if side.x < 0.0 { tag.x + tag.w - 2.0 } else { tag.x }, tag.y, 2.0, tag.h, col);
            draw::text_t(&ctx.gfx, F::UiBold, label, tag.x + w / 2.0, tag.y + 8.5, 10.0, 0.2, col, Align::Center);
            if hot {
                let tip = match h {
                    Handle::Land => t!("editor.vp.h_land_tip"),
                    Handle::From => t!("editor.vp.h_from_tip"),
                    Handle::Curve => t!("editor.vp.h_curve_tip"),
                    Handle::Swing => t!("editor.vp.h_swing_tip"),
                    Handle::Arc => t!("editor.vp.h_lob_tip"),
                };
                self.kit.tip(crate::ui::id(name), Rect::new(p.x - 8.0, p.y - 8.0, 16.0, 16.0), &t!("editor.vp.h_tip", tip = tip), "");
            }
        }
        if !over && self.view.drag.is_none() {
            return;
        }
        let pressed = ctx.ui.pressed && !ctx.ui.consumed && over;
        let rpressed = ctx.ui.rpressed && over;
        if pressed || rpressed {
            if let Some((h, _)) = handles.iter().find(|(_, p)| (m - *p).length() < 11.0) {
                let i = sel[0];
                ctx.ui.consumed = true;
                if rpressed {
                    self.p.checkpoint_named(t!("editor.hist.reset_handle"));
                    let n = &mut self.notes_mut()[i];
                    match h {
                        Handle::From => n.from = None,
                        Handle::Curve => n.curve = None,
                        Handle::Swing => n.swing = None,
                        Handle::Arc => n.arc = None,
                        Handle::Land => {}
                    }
                } else {
                    self.p.checkpoint_named(t!("editor.hist.edit_path"));
                    self.view.drag = Some(VDrag::Handle { idx: i, h: *h });
                }
                return;
            }
            let hit = marks.iter().rev().find(|(_, p, r)| (m - *p).length() < r.max(9.0)).map(|(i, _, _)| *i);
            if rpressed {
                if let Some(i) = hit {
                    self.p.checkpoint_named(t!("editor.hist.delete_ball"));
                    self.notes_mut().remove(i);
                    self.sel = Sel::None;
                }
                return;
            }
            ctx.ui.consumed = true;
            match (self.tool, hit) {
                (Tool::Erase, Some(i)) => {
                    self.p.checkpoint_named(t!("editor.hist.erase_ball"));
                    self.notes_mut().remove(i);
                    self.sel = Sel::None;
                }
                (Tool::Speed, Some(i)) => {
                    self.sel = Sel::Notes(vec![i]);
                    self.p.checkpoint_named(t!("editor.hist.ball_speed"));
                    let v0 = self.notes()[i].speed.unwrap_or(1.0);
                    self.view.drag = Some(VDrag::Speed { idx: i, y0: m.y, v0 });
                }
                (_, Some(i)) => {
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
                        if !v.contains(&i) {
                            self.sel = Sel::Notes(vec![i]);
                        }
                        self.p.checkpoint_named(t!("editor.hist.move_ball"));
                        let x0 = self.notes()[i].x;
                        self.view.drag = Some(VDrag::Ball { idx: i, x0, mx0: m.x });
                    }
                }
                (Tool::Draw, None) => {
                    // Place at the playhead under the pointer's lane position.
                    let x = self.lane_x_for(f, m, 0.0).clamp(-1.0, 1.0);
                    let tsnap = self.p.snap(self.t, self.snap_div());
                    let kind = KINDS[self.kind];
                    self.p.checkpoint_named(t!("editor.hist.place_ball"));
                    let mut n = Note::new(tsnap, (x * 20.0).round() / 20.0, kind);
                    if kind == NoteKind::Slide {
                        n.end_t = Some(tsnap + self.p.beat_len());
                        n.end_x = Some(n.x);
                    }
                    self.notes_mut().push(n);
                    self.sel = Sel::Notes(Vec::new());
                    self.sort_notes();
                    let idx = self.notes().iter().position(|q| *q == n).unwrap_or(0);
                    self.sel = Sel::Notes(vec![idx]);
                }
                (_, None) => {
                    if !shift {
                        if matches!(self.sel, Sel::Notes(_)) {
                            self.sel = Sel::None;
                        }
                    }
                    self.view.drag = Some(VDrag::Box { start: m });
                }
            }
        }
        // Drags.
        let Some(d) = self.view.drag.take() else { return };
        let keep = ctx.ui.down;
        let d = match d {
            VDrag::Handle { idx, h } => {
                if idx < self.notes().len() {
                    let len = self.view.game.as_ref().map(|g| g.studio_court_len()).unwrap_or(LEN);
                    let z = match h {
                        Handle::Land | Handle::Arc => 0.0,
                        Handle::From => len,
                        Handle::Curve => len * 0.5,
                        Handle::Swing => len * 0.75,
                    };
                    let x = self.lane_x_for(f, m, z);
                    // Curve / swing: the offset from where the ball would be without it.
                    let base = |s: &Studio, p: f32, clear: fn(&mut Note)| -> f32 {
                        let mut ns = s.notes().clone();
                        clear(&mut ns[idx]);
                        let fl = flights(&s.p.entry.id, s.diff, &ns, s.approach());
                        fx(&ns[idx], &fl[idx], p)
                    };
                    let (lo, hi) = crate::chart::CURVE_RANGE;
                    match h {
                        Handle::Land => self.notes_mut()[idx].x = ((x * 40.0).round() / 40.0).clamp(-1.0, 1.0),
                        Handle::From => self.notes_mut()[idx].from = Some(((x * 40.0).round() / 40.0).clamp(-1.0, 1.0)),
                        Handle::Curve => {
                            let b = base(self, 0.5, |n| n.curve = Some(0.0));
                            self.notes_mut()[idx].curve = Some(((x - b) * 40.0).round().clamp(lo * 40.0, hi * 40.0) / 40.0);
                        }
                        Handle::Swing => {
                            let b = base(self, 0.25, |n| n.swing = Some(0.0));
                            self.notes_mut()[idx].swing = Some(((x - b) * 40.0).round().clamp(lo * 40.0, hi * 40.0) / 40.0);
                        }
                        Handle::Arc => {}
                    }
                }
                Some(VDrag::Handle { idx, h })
            }
            VDrag::Ball { idx, x0, mx0 } => {
                if idx < self.notes().len() {
                    let x1 = self.lane_x_for(f, m, 0.0);
                    let xs = self.lane_x_for(f, vec2(mx0, m.y), 0.0);
                    let nx = ((x0 + x1 - xs) * 40.0).round() / 40.0;
                    self.notes_mut()[idx].x = nx.clamp(-1.0, 1.0);
                }
                Some(VDrag::Ball { idx, x0, mx0 })
            }
            VDrag::Speed { idx, y0, v0 } => {
                if idx < self.notes().len() {
                    let v = (v0 * (1.0 + (y0 - m.y) / 200.0)).clamp(crate::chart::SPEED_RANGE.0, crate::chart::SPEED_RANGE.1);
                    let v = (v * 20.0).round() / 20.0;
                    self.notes_mut()[idx].speed = if (v - 1.0).abs() < 1e-3 { None } else { Some(v) };
                    let n = self.notes()[idx];
                    let ft = n.flight_time(self.approach());
                    let beats = ft / self.p.beat_len();
                    let tip = format!("{}  ·  {ft:.2} s  ·  {}", t!("editor.speed_x", v = format!("{v:.2}")), t!("editor.vp.beats", n = format!("{beats:.1}")));
                    draw::text_t(&ctx.gfx, F::Mono, &tip, m.x + 16.0, m.y - 16.0, 14.0, 0.0, WHITE, Align::Left);
                }
                Some(VDrag::Speed { idx, y0, v0 })
            }
            VDrag::Box { start } => {
                let b = Rect::new(start.x.min(m.x), start.y.min(m.y), (start.x - m.x).abs(), (start.y - m.y).abs());
                draw_rectangle(b.x, b.y, b.w, b.h, alpha(ctx.stage.accent, 0.12));
                draw_rectangle_lines(b.x, b.y, b.w, b.h, 1.5, alpha(ctx.stage.accent, 0.8));
                if !keep && b.w > 3.0 {
                    let mut v: Vec<usize> = marks.iter().filter(|(_, p, _)| b.contains(*p)).map(|(i, _, _)| *i).collect();
                    if shift {
                        v.extend(self.sel_notes());
                    }
                    v.sort_unstable();
                    v.dedup();
                    self.sel = Sel::Notes(v);
                }
                Some(VDrag::Box { start })
            }
            other => Some(other),
        };
        if keep {
            self.view.drag = d;
        } else {
            self.p.drop_checkpoint_if_same();
            self.sort_notes();
        }
    }

    /// The lane x under the pointer at depth `z` (0 = paddle line, LEN = far wall): through the
    /// game preview's camera in the Game view, straight across in the Top view.
    fn lane_x_for(&self, f: Rect, m: Vec2, z: f32) -> f32 {
        match self.view.mode {
            Mode::Top => {
                let (cx, s) = (f.x + f.w / 2.0, f.w / (2.0 * RAIL + 0.6));
                (m.x - cx) / s
            }
            _ => {
                if self.view.tex.is_some() {
                    if let Some(x) = self.view.game.as_ref().and_then(|g| g.studio_lane_at((m - vec2(f.x, f.y)) * (FRAME.x / f.w), z)) {
                        return x;
                    }
                }
                let s = 1.0 / (1.0 + z * 0.62);
                (m.x - (f.x + f.w / 2.0)) / (f.h * 0.52 * s)
            }
        }
    }

    // ------------------------------------------------------------ top view

    fn draw_top_view(&mut self, ctx: &mut Ctx, body: Rect) {
        let g = &ctx.gfx;
        let pad = 26.0;
        let h = body.h - pad * 2.0;
        let w = (h * (2.0 * RAIL + 0.6) / LEN * 1.8).min(body.w - pad * 2.0);
        let f = Rect::new(body.x + (body.w - w) / 2.0, body.y + pad, w, h);
        self.view.frame = f;
        let s = f.w / (2.0 * RAIL + 0.6);
        let cx = f.x + f.w / 2.0;
        let zy = |z: f32| f.y + f.h - z / LEN * f.h;
        let xs = |x: f32| cx + x * s;
        draw_rectangle(xs(-RAIL), f.y, xs(RAIL) - xs(-RAIL), f.h, alpha(BG1, 0.8));
        // Lane x grid and depth (time) lines.
        for k in -4..=4 {
            let x = xs(k as f32 * 0.25);
            draw_rectangle(x, f.y, 1.0, f.h, alpha(WHITE, if k == 0 { 0.12 } else { 0.04 }));
        }
        let approach = self.approach();
        let beat = self.p.beat_len();
        let first = ((self.t - self.p.level.offset) / beat).ceil() as i64;
        for b in first.. {
            let bt = self.p.level.offset + b as f64 * beat;
            let z = ((bt - self.t) / approach) as f32 * LEN;
            if z > LEN {
                break;
            }
            let y = zy(z);
            draw_rectangle(xs(-RAIL), y, xs(RAIL) - xs(-RAIL), 1.0, alpha(WHITE, if b.rem_euclid(4) == 0 { 0.16 } else { 0.06 }));
            if b.rem_euclid(4) == 0 {
                let (bar, _, _) = self.p.bar_beat(bt + 1e-6);
                draw::text_t(g, F::Mono, &format!("{bar}"), xs(-RAIL) - 8.0, y, 11.0, 0.0, TEXT_FAINT, Align::Right);
            }
        }
        draw_rectangle(xs(-RAIL) - 1.0, f.y, 2.0, f.h, alpha(CYAN, 0.5));
        draw_rectangle(xs(RAIL) - 1.0, f.y, 2.0, f.h, alpha(CYAN, 0.5));
        draw_rectangle(xs(-RAIL), zy(0.0) - 1.0, xs(RAIL) - xs(-RAIL), 3.0, alpha(WHITE, 0.8));
        draw::text_t(g, F::UiBold, t!("editor.vp.far_wall"), cx, f.y - 10.0, 10.0, 0.24, TEXT_FAINT, Align::Center);
        draw::text_t(g, F::UiBold, t!("editor.vp.paddle_line"), cx, f.y + f.h + 12.0, 10.0, 0.24, TEXT_FAINT, Align::Center);
        // Paths and balls.
        let fl = self.flights();
        let sel = self.sel_notes();
        let t = self.t;
        let notes = self.notes().clone();
        let start = notes.partition_point(|n| n.end() < t - 0.2);
        let mut marks: Vec<(usize, Vec2, f32)> = Vec::new();
        for (i, n) in notes.iter().enumerate().skip(start) {
            if n.t > t + approach * 3.2 {
                break;
            }
            let p = self.progress(n, t);
            let selected = sel.binary_search(&i).is_ok();
            if (self.view.paths && (0.0..=1.0).contains(&p)) || selected {
                let path: Vec<Vec2> = (0..=32).map(|k| {
                    let q = k as f32 / 32.0;
                    vec2(xs(fx(n, &fl[i], q)), zy((1.0 - q) * LEN))
                }).collect();
                draw::aa_outline(&path, if selected { 2.5 } else { 1.4 }, alpha(kind_color(n.kind), if selected { 0.9 } else { 0.35 }), false);
            }
            if !(-0.05..=1.02).contains(&p) {
                continue;
            }
            let bp = vec2(xs(fx(n, &fl[i], p)), zy((1.0 - p) * LEN));
            draw_ball(g, n.kind, bp, 22.0, 1.0);
            if selected {
                draw::aa_ring(bp, 15.0, 2.0, WHITE);
            }
            marks.push((i, bp, 13.0));
            if self.view.landing {
                draw_line(xs(n.x) - 8.0, zy(0.0) + 6.0, xs(n.x) + 8.0, zy(0.0) + 6.0, 2.0, alpha(kind_color(n.kind), 0.7));
            }
        }
        hair(f, HAIR);
        self.handle_ball_clicks(ctx, body, &marks, move |s, idx, q| {
            let n = s.notes()[idx];
            let f = s.view.frame;
            let sc = f.w / (2.0 * RAIL + 0.6);
            fl.get(idx).map(|fi| vec2(f.x + f.w / 2.0 + fx(&n, fi, q) * sc, f.y + f.h - (1.0 - q) * f.h)).unwrap_or(vec2(-1.0e5, -1.0e5))
        }, f);
    }

    // ------------------------------------------------------------ side view

    fn draw_side_view(&mut self, ctx: &mut Ctx, body: Rect) {
        let g = &ctx.gfx;
        let pad = 40.0;
        let f = Rect::new(body.x + pad, body.y + pad, body.w - pad * 2.0, body.h - pad * 2.0);
        self.view.frame = f;
        let ground = f.y + f.h * 0.82;
        let hs = f.h * 0.5;
        let zx = |z: f32| f.x + f.w - z / LEN * f.w;
        draw_rectangle(f.x, ground, f.w, 2.0, alpha(WHITE, 0.6));
        draw::text_t(g, F::UiBold, t!("editor.vp.far_wall"), f.x, ground + 18.0, 10.0, 0.24, TEXT_FAINT, Align::Left);
        draw::text_t(g, F::UiBold, t!("editor.vp.paddle"), f.x + f.w, ground + 18.0, 10.0, 0.24, TEXT_FAINT, Align::Right);
        for k in 1..=3 {
            let y = ground - k as f32 * 0.4 * hs;
            draw_rectangle(f.x, y, f.w, 1.0, alpha(WHITE, 0.05));
            draw::text_t(g, F::Mono, &format!("{:.1}", k as f32 * 0.4), f.x - 6.0, y, 10.0, 0.0, TEXT_FAINT, Align::Right);
        }
        let fl = self.flights();
        let sel = self.sel_notes();
        let t = self.t;
        let approach = self.approach();
        let notes = self.notes().clone();
        let start = notes.partition_point(|n| n.end() < t - 0.2);
        let m = ctx.ui.mouse;
        let mut hit: Option<usize> = None;
        for (i, n) in notes.iter().enumerate().skip(start) {
            if n.t > t + approach * 3.2 {
                break;
            }
            let p = self.progress(n, t);
            let selected = sel.binary_search(&i).is_ok();
            if (self.view.paths && (0.0..=1.0).contains(&p)) || selected {
                let path: Vec<Vec2> = (0..=32).map(|k| {
                    let q = k as f32 / 32.0;
                    vec2(zx((1.0 - q) * LEN), ground - fy(n, &fl[i], q) * hs)
                }).collect();
                draw::aa_outline(&path, if selected { 2.5 } else { 1.2 }, alpha(kind_color(n.kind), if selected { 0.9 } else { 0.3 }), false);
            }
            if !(-0.05..=1.02).contains(&p) {
                continue;
            }
            let bp = vec2(zx((1.0 - p) * LEN), ground - fy(n, &fl[i], p) * hs - 10.0);
            draw_ball(g, n.kind, bp, 20.0, 1.0);
            if sel.first() == Some(&i) {
                self.kit.anchor("vball:sel", Rect::new(bp.x - 10.0, bp.y - 10.0, 20.0, 20.0));
            }
            if selected {
                draw::aa_ring(bp, 14.0, 2.0, WHITE);
            }
            if (m - bp).length() < 12.0 {
                hit = Some(i);
            }
        }
        // Lob handle for one selected ball.
        let mut lob: Option<(usize, Vec2)> = None;
        if sel.len() == 1 && sel[0] < notes.len() {
            let n = &notes[sel[0]];
            let hp = vec2(zx(0.5 * LEN), ground - fy(n, &fl[sel[0]], 0.5) * hs);
            self.kit.anchor("handle:LOB", Rect::new(hp.x - 8.0, hp.y - 8.0, 16.0, 16.0));
            draw::aa_diamond(hp, if (m - hp).length() < 10.0 { 9.0 } else { 7.0 }, MINT);
            draw::text_t(g, F::UiBold, t!("editor.vp.h_lob"), hp.x + 12.0, hp.y - 10.0, 10.0, 0.2, MINT, Align::Left);
            lob = Some((sel[0], hp));
        }
        hair(f, HAIR);
        if body.contains(m) && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            if let Some((i, hp)) = lob.filter(|(_, hp)| (m - *hp).length() < 11.0) {
                let _ = hp;
                self.p.checkpoint_named(t!("editor.hist.ball_lob"));
                self.view.drag = Some(VDrag::Handle { idx: i, h: Handle::Arc });
            } else if let Some(i) = hit {
                if self.tool == Tool::Speed {
                    self.p.checkpoint_named(t!("editor.hist.ball_speed"));
                    let v0 = self.notes()[i].speed.unwrap_or(1.0);
                    self.view.drag = Some(VDrag::Speed { idx: i, y0: m.y, v0 });
                }
                self.sel = Sel::Notes(vec![i]);
            } else {
                self.sel = Sel::None;
            }
        }
        if body.contains(m) && ctx.ui.rpressed {
            if let Some((i, _)) = lob.filter(|(_, hp)| (m - *hp).length() < 11.0) {
                self.p.checkpoint_named(t!("editor.hist.reset_lob"));
                self.notes_mut()[i].arc = None;
            }
        }
        match self.view.drag.take() {
            Some(VDrag::Handle { idx, h: Handle::Arc }) => {
                if idx < self.notes().len() {
                    let a = ((ground - m.y) / hs).clamp(crate::chart::ARC_RANGE.0, crate::chart::ARC_RANGE.1);
                    self.notes_mut()[idx].arc = Some((a * 50.0).round() / 50.0);
                }
                if ctx.ui.down {
                    self.view.drag = Some(VDrag::Handle { idx, h: Handle::Arc });
                } else {
                    self.p.drop_checkpoint_if_same();
                }
            }
            Some(VDrag::Speed { idx, y0, v0 }) => {
                if idx < self.notes().len() {
                    let v = (v0 * (1.0 + (y0 - m.y) / 200.0)).clamp(crate::chart::SPEED_RANGE.0, crate::chart::SPEED_RANGE.1);
                    let v = (v * 20.0).round() / 20.0;
                    self.notes_mut()[idx].speed = if (v - 1.0).abs() < 1e-3 { None } else { Some(v) };
                    let ft = self.notes()[idx].flight_time(approach);
                    draw::text_t(&ctx.gfx, F::Mono, &format!("{}  ·  {ft:.2} s", t!("editor.speed_x", v = format!("{v:.2}"))), m.x + 16.0, m.y - 16.0, 14.0, 0.0, WHITE, Align::Left);
                }
                if ctx.ui.down {
                    self.view.drag = Some(VDrag::Speed { idx, y0, v0 });
                } else {
                    self.p.drop_checkpoint_if_same();
                }
            }
            other => self.view.drag = other,
        }
    }

    // ------------------------------------------------------------ layer gizmos

    /// Outlines of the visible screen / backdrop layers; the selected one gets move, scale and
    /// rotate handles (editing keys the prop at the playhead when it's animated).
    fn draw_layer_gizmos(&mut self, ctx: &mut Ctx, f: Rect) {
        let k = f.h / 1080.0;
        let c = vec2(f.x + f.w / 2.0, f.y + f.h / 2.0);
        let t = self.t;
        let sel_id = match &self.sel {
            Sel::Target(Target::Layer(id)) | Sel::Key { target: Target::Layer(id), .. } => Some(id.clone()),
            _ => None,
        };
        let m = ctx.ui.mouse;
        let mut clicked_layer: Option<String> = None;
        let layers: Vec<ld::Layer> = self.p.level.doc.layers.clone();
        for l in &layers {
            if l.space == Space::World || l.hidden || t < l.t_in || (l.t_out >= 0.0 && t > l.t_out) {
                continue;
            }
            let specs = ld::layer_specs(l.kind);
            let get = |n: &str| ld::sample(&l.props, &specs, n, t).f();
            let (x, y, w, h, sx, sy, rot) = (get("x"), get("y"), get("w"), get("h"), get("sx"), get("sy"), get("rot").to_radians());
            let (w, h) = match l.kind {
                ld::LayerKind::Text => {
                    let size = get("size");
                    (draw::measure(&ctx.gfx, F::Hero, &l.text, size, 0.0).max(size), size)
                }
                ld::LayerKind::Lasers => (get("length") * 0.3, get("length") * 0.3),
                _ => (w, h),
            };
            let center = c + vec2(x, y) * k;
            let half = vec2(w * sx.abs(), h * sy.abs()) * 0.5 * k;
            let rotp = |v: Vec2| center + vec2(v.x * rot.cos() - v.y * rot.sin(), v.x * rot.sin() + v.y * rot.cos());
            let corners = [rotp(vec2(-half.x, -half.y)), rotp(vec2(half.x, -half.y)), rotp(vec2(half.x, half.y)), rotp(vec2(-half.x, half.y))];
            let selected = sel_id.as_deref() == Some(l.id.as_str());
            let inside = point_in_quad(m, &corners);
            if selected {
                self.kit.anchor("gizmo:center", Rect::new(center.x - 6.0, center.y - 6.0, 12.0, 12.0));
                self.kit.anchor("gizmo:corner2", Rect::new(corners[2].x - 5.0, corners[2].y - 5.0, 10.0, 10.0));
                draw::aa_outline(&corners, 1.5, ctx.stage.accent, true);
                for p in corners {
                    draw_rectangle(p.x - 4.0, p.y - 4.0, 8.0, 8.0, WHITE);
                    draw_rectangle_lines(p.x - 4.0, p.y - 4.0, 8.0, 8.0, 1.0, ctx.stage.accent);
                }
                let top = rotp(vec2(0.0, -half.y - 26.0));
                let mid = rotp(vec2(0.0, -half.y));
                draw::aa_line(mid, top, 1.0, ctx.stage.accent);
                draw::aa_disc(top, 5.0, ctx.stage.accent);
                draw::aa_disc(center, 3.0, WHITE);
                // Start drags.
                if ctx.ui.pressed && !ctx.ui.consumed && f.contains(m) {
                    if (m - top).length() < 9.0 {
                        ctx.ui.consumed = true;
                        self.p.checkpoint_named(t!("editor.hist.rotate_layer"));
                        self.view.drag = Some(VDrag::LayerRotate { id: l.id.clone(), rot0: get("rot"), a0: (m - center).y.atan2((m - center).x) });
                    } else if let Some(cp) = corners.iter().find(|p| (m - **p).length() < 9.0) {
                        ctx.ui.consumed = true;
                        self.p.checkpoint_named(t!("editor.hist.scale_layer"));
                        self.view.drag = Some(VDrag::LayerScale { id: l.id.clone(), sx0: sx, sy0: sy, d0: *cp - center });
                    } else if inside {
                        ctx.ui.consumed = true;
                        self.p.checkpoint_named(t!("editor.hist.move_layer"));
                        self.view.drag = Some(VDrag::LayerMove { id: l.id.clone(), grab: m, x0: x, y0: y });
                    }
                }
            } else {
                if inside {
                    draw::aa_outline(&corners, 1.0, alpha(ctx.stage.accent, 0.45), true);
                    draw::text_t(&ctx.gfx, F::UiBold, &Target::Layer(l.id.clone()).label(&self.p), corners[0].x, corners[0].y - 8.0, 10.0, 0.2, alpha(TEXT, 0.8), Align::Left);
                }
                if inside && ctx.ui.pressed && !ctx.ui.consumed && kit::alt() {
                    clicked_layer = Some(l.id.clone());
                }
            }
        }
        if let Some(id) = clicked_layer {
            ctx.ui.consumed = true;
            self.sel = Sel::Target(Target::Layer(id));
        }
        // Gizmo drags (other drags belong to the ball handling).
        if !matches!(self.view.drag, Some(VDrag::LayerMove { .. } | VDrag::LayerScale { .. } | VDrag::LayerRotate { .. })) {
            return;
        }
        let Some(d) = self.view.drag.take() else { return };
        let keep = ctx.ui.down;
        let next = match d {
            VDrag::LayerMove { id, grab, x0, y0 } => {
                let dv = (m - grab) / k;
                let snap = |v: f32| if kit::shift() { (v / 20.0).round() * 20.0 } else { v.round() };
                panels::set_prop(&mut self.p, &Target::Layer(id.clone()), "x", Value::F(snap(x0 + dv.x)), t);
                panels::set_prop(&mut self.p, &Target::Layer(id.clone()), "y", Value::F(snap(y0 + dv.y)), t);
                Some(VDrag::LayerMove { id, grab, x0, y0 })
            }
            VDrag::LayerScale { id, sx0, sy0, d0 } => {
                let l = self.p.level.doc.layer(&id).cloned();
                if let Some(l) = l {
                    let specs = ld::layer_specs(l.kind);
                    let (x, y) = (ld::sample(&l.props, &specs, "x", t).f(), ld::sample(&l.props, &specs, "y", t).f());
                    let center = c + vec2(x, y) * k;
                    let d1 = m - center;
                    let (kx, ky) = ((d1.x / d0.x.abs().max(1.0)).abs(), (d1.y / d0.y.abs().max(1.0)).abs());
                    let (nsx, nsy) = if kit::shift() {
                        let u = (kx + ky) / 2.0;
                        (sx0 * u, sy0 * u)
                    } else {
                        (sx0 * kx, sy0 * ky)
                    };
                    let tg = Target::Layer(id.clone());
                    panels::set_prop(&mut self.p, &tg, "sx", Value::F((nsx * 100.0).round() / 100.0), t);
                    panels::set_prop(&mut self.p, &tg, "sy", Value::F((nsy * 100.0).round() / 100.0), t);
                }
                Some(VDrag::LayerScale { id, sx0, sy0, d0 })
            }
            VDrag::LayerRotate { id, rot0, a0 } => {
                let l = self.p.level.doc.layer(&id).cloned();
                if let Some(l) = l {
                    let specs = ld::layer_specs(l.kind);
                    let (x, y) = (ld::sample(&l.props, &specs, "x", t).f(), ld::sample(&l.props, &specs, "y", t).f());
                    let center = c + vec2(x, y) * k;
                    let a = (m - center).y.atan2((m - center).x);
                    let mut r = rot0 + (a - a0).to_degrees();
                    if kit::shift() {
                        r = (r / 15.0).round() * 15.0;
                    }
                    panels::set_prop(&mut self.p, &Target::Layer(id.clone()), "rot", Value::F(r.round()), t);
                }
                Some(VDrag::LayerRotate { id, rot0, a0 })
            }
            other => Some(other),
        };
        if keep {
            self.view.drag = next;
        } else {
            self.p.drop_checkpoint_if_same();
        }
    }
}

fn point_in_quad(p: Vec2, q: &[Vec2; 4]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let c = (b - a).perp_dot(p - a);
        if c.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    true
}
