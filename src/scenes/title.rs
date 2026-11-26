//! Title: the main menu. A numbered track list of modes on the left (PLAY first and biggest)
//! on a timeline rail, a live dashboard on the right (jump back into the last song, your
//! stats, friends online), and stage spotlights that follow the selection.
//!
//! Keys / controller: ↑ ↓ pick a mode, → / ← move between the list and JUMP BACK IN,
//! Enter / A open, 1–6 jump, Esc / B quit.

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::settings::Scores;
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui;
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

/// The modes' icons; names and blurbs come from `mode_name` / `mode_desc`.
const MODES: [&str; 6] = ["play", "learn", "friends", "build", "gear", "star"];

fn mode_name(i: usize) -> &'static str {
    match i {
        0 => t!("menus.title.play"),
        1 => t!("menus.title.tutorial"),
        2 => t!("menus.title.friends"),
        3 => t!("menus.title.builder"),
        4 => t!("menus.title.settings"),
        _ => t!("menus.title.credits"),
    }
}

fn mode_desc(i: usize) -> &'static str {
    match i {
        0 => t!("menus.title.play_desc"),
        1 => t!("menus.title.tutorial_desc"),
        2 => t!("menus.title.friends_desc"),
        3 => t!("menus.title.builder_desc"),
        4 => t!("menus.title.settings_desc"),
        _ => t!("menus.title.credits_desc"),
    }
}

/// Left edge of the list and the rail.
const RAIL_X: f32 = 128.0;
const LIST_X: f32 = 152.0;

/// Vertical centre and text size of each mode in the list.
fn row(i: usize) -> (f32, f32) {
    if i == 0 {
        (404.0, 118.0)
    } else {
        (524.0 + (i - 1) as f32 * 66.0, 48.0)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    List,
    Card,
}

/// The last song you played, for JUMP BACK IN.
struct Last {
    entry: crate::song::SongEntry,
    diff: Difficulty,
    best: Option<crate::settings::ScoreRecord>,
}

pub struct Title {
    sel: usize,
    /// Rail marker / spotlight position (eased toward the selected row).
    sel_y: f32,
    anim: [f32; 6],
    focus: Focus,
    card_k: f32,
    intro: f32,
    quit_confirm: bool,
    quit_t: f32,
    quit_now: bool,
    quit_cancel: bool,
    /// Set by the action button / the card during draw, consumed next update.
    next_clicked: bool,
    card_clicked: bool,
    /// First launch: "play the tutorial?" prompt.
    tut: Option<TutPrompt>,
    /// Short message under the list (seconds left).
    flash: Option<(String, f32)>,
    /// Update banner click from the last draw.
    update_click: Option<u8>,
    /// The first-run prompt closed this frame (its Enter isn't also the action button's).
    tut_closed: bool,
    last: Option<Last>,
    /// Dashboard numbers (worked out once).
    cleared: usize,
    s_ranks: u32,
    full_combos: usize,
}

struct TutPrompt {
    t: f32,
    /// Said yes, the tutorial song is still downloading.
    waiting: bool,
    /// Clicked in draw, handled next update: Some(true) = yes.
    click: Option<bool>,
}

impl Title {
    pub fn new(ctx: &mut Ctx) -> Title {
        ensure_menu_music(ctx);
        // First launch: offer the tutorial once (players with scores have clearly played before).
        if ctx.settings.first_run && !ctx.scores.records.is_empty() {
            ctx.settings.first_run = false;
            ctx.settings.save();
        }
        let tut = (ctx.settings.first_run && !ctx.recording).then(|| TutPrompt { t: 0.0, waiting: false, click: None });
        let last = ctx.settings.last_song.clone().and_then(|id| ctx.lib.find(&id).cloned()).and_then(|e| {
            let d = ctx.settings.last_difficulty.min(4);
            // Last played ULTRA on a song that has none: EXPERT.
            let d = if e.charts.get(d).is_some_and(|c| c.is_some()) { d } else { d.min(3) };
            let info = e.charts[d]?;
            let best = ctx.scores.get(&Scores::key(&e.id, d, info.fingerprint)).cloned();
            Some(Last { entry: e, diff: Difficulty::from_index(d), best })
        });
        let cleared = ctx.scores.records.len();
        let full_combos = ctx.scores.records.values().filter(|r| r.full_combo).count();
        let s_ranks = crate::cosmetics::s_ranks(ctx);
        Title {
            sel: 0,
            sel_y: row(0).0,
            anim: [0.0; 6],
            focus: Focus::List,
            card_k: 0.0,
            intro: 0.0,
            quit_confirm: false,
            quit_t: 0.0,
            quit_now: false,
            quit_cancel: false,
            next_clicked: false,
            card_clicked: false,
            tut,
            flash: None,
            update_click: None,
            tut_closed: false,
            last,
            cleared,
            s_ranks,
            full_combos,
        }
    }
    pub fn with_selection(ctx: &mut Ctx, sel: usize) -> Title {
        let mut t = Title::new(ctx);
        t.sel = sel.min(5);
        t.sel_y = row(t.sel).0;
        t.anim[t.sel] = 1.0;
        t.intro = 1.0;
        t
    }

    /// The dashboard column (x, width).
    fn dash(vw: f32) -> (f32, f32) {
        let w = (vw - 90.0 - 800.0).clamp(500.0, 760.0);
        (vw - 90.0 - w, w)
    }

    fn card_rect(vw: f32) -> Rect {
        let (x, w) = Self::dash(vw);
        Rect::new(x, 300.0, w, 296.0)
    }

    /// Mouse hit area of a mode in the list.
    fn row_rect(i: usize) -> Rect {
        let (cy, size) = row(i);
        Rect::new(LIST_X - 16.0, cy - size * 0.55, 640.0, size * 1.1)
    }

    /// JUMP BACK IN: straight into the last song (loading loop, READY, play).
    fn jump_in(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let Some(l) = &self.last else {
            return Some(Box::new(super::select::Select::new(ctx)));
        };
        match super::game::LoadThenPlay::song(ctx, &l.entry, l.diff) {
            Some(s) => {
                ctx.play(Sfx::Start);
                ctx.start_loading_music();
                Some(Box::new(s))
            }
            None => {
                ctx.play(Sfx::UiError);
                self.flash = Some((t!("menus.title.song_not_ready").into(), 4.0));
                None
            }
        }
    }

    fn open(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        match self.sel {
            0 => Some(Box::new(super::select::Select::new(ctx)) as Box<dyn Scene>),
            1 => match start_tutorial(ctx) {
                Some(l) => Some(l),
                None => {
                    ctx.play(Sfx::UiError);
                    self.flash = Some((t!("menus.title.tut_not_yet").into(), 4.0));
                    None
                }
            },
            2 => Some(Box::new(super::friends::Friends::new(ctx))),
            3 => Some(Box::new(super::builder_loading::BuilderLoading::new(ctx))),
            4 => Some(Box::new(super::settings::SettingsScene::new(ctx))),
            _ => Some(Box::new(super::credits::Credits::new(ctx))),
        }
    }
}

/// Keep something playing in menus: last played song, else the first song.
pub fn ensure_menu_music(ctx: &mut Ctx) {
    if ctx.lib.songs.is_empty() {
        return;
    }
    if ctx.music.song_id.is_some() {
        ctx.keep_music_alive(None);
        return;
    }
    let pick = ctx
        .settings
        .last_song
        .clone()
        .and_then(|id| ctx.lib.find(&id).cloned())
        .or_else(|| {
            let i = (ctx.time * 1000.0) as usize % ctx.lib.songs.len();
            ctx.lib.songs.get(i).cloned()
        });
    if let Some(e) = pick {
        ctx.preview(&e);
    }
}

impl Scene for Title {
    fn name(&self) -> &'static str {
        "title"
    }
    fn mobile_ui(&self) -> bool {
        true
    }
    fn portrait_split(&self) -> Option<(f32, f32)> {
        // The tutorial offer is a full-width band: upright layout while it shows.
        if self.tut.is_some() {
            None
        } else {
            crate::mobile::split_for("title")
        }
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.intro = (self.intro + ctx.dt * 1.2).min(1.0);
        ensure_menu_music(ctx);
        if let Some((_, t)) = &mut self.flash {
            *t -= ctx.dt;
            if *t <= 0.0 {
                self.flash = None;
            }
        }
        for i in 0..6 {
            self.anim[i] = damp(self.anim[i], if i == self.sel && self.focus == Focus::List { 1.0 } else if i == self.sel { 0.55 } else { 0.0 }, 12.0, ctx.dt);
        }
        self.sel_y = damp(self.sel_y, row(self.sel).0, 14.0, ctx.dt);
        self.card_k = damp(self.card_k, if self.focus == Focus::Card { 1.0 } else { 0.0 }, 12.0, ctx.dt);
        if let Some(c) = self.update_click.take() {
            super::update_banner_click(ctx, c);
        }
        super::finish_update(ctx);
        if ctx.quit {
            return None;
        }
        // The prompt eats this frame's keys (Esc = "not now" must not also open QUIT GAME?).
        let had_prompt = self.tut.is_some();
        self.tut_closed = false;
        if let Some(next) = self.update_tutorial_prompt(ctx) {
            return Some(next);
        }
        if had_prompt {
            self.tut_closed = self.tut.is_none();
            return None;
        }
        if self.quit_confirm {
            self.quit_t += ctx.dt;
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Y) || std::mem::take(&mut self.quit_now) {
                ctx.quit = true;
            }
            if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::N) || std::mem::take(&mut self.quit_cancel) {
                self.quit_confirm = false;
                ctx.play(Sfx::UiBack);
            }
            return None;
        }
        // ---- keys: ↑ ↓ modes (wrapping), → / ← list ⇄ JUMP BACK IN, 1–6 jump.
        let before = (self.sel, self.focus);
        let down = is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S);
        let up = is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W);
        if down || up {
            if self.focus == Focus::Card {
                self.focus = Focus::List;
            } else {
                self.sel = if down { (self.sel + 1) % 6 } else { (self.sel + 5) % 6 };
            }
        }
        if (is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D)) && self.last.is_some() {
            self.focus = Focus::Card;
        }
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) {
            self.focus = Focus::List;
        }
        for (i, k) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6].iter().enumerate() {
            if is_key_pressed(*k) {
                self.sel = i;
                self.focus = Focus::List;
            }
        }
        if (self.sel, self.focus) != before {
            ctx.play(Sfx::UiScroll);
        }
        // ---- mouse: hover picks, click opens (phones: the touch layout sets next_clicked).
        let mut choose = false;
        for i in (0..6).filter(|_| !ctx.gfx.mobile_ui) {
            if Self::row_rect(i).contains(ctx.ui.mouse) {
                if ctx.ui.mouse_moved && (self.sel != i || self.focus != Focus::List) {
                    self.sel = i;
                    self.focus = Focus::List;
                    ctx.play(Sfx::UiHover);
                }
                if ctx.ui.pressed && !ctx.ui.consumed {
                    self.sel = i;
                    self.focus = Focus::List;
                    choose = true;
                    ctx.ui.consumed = true;
                }
            }
        }
        if self.last.is_some() && !ctx.gfx.mobile_ui && Self::card_rect(ctx.gfx.vw).contains(ctx.ui.mouse) && ctx.ui.mouse_moved && self.focus != Focus::Card {
            self.focus = Focus::Card;
            ctx.play(Sfx::UiHover);
        }
        if is_key_pressed(KeyCode::Escape) {
            self.quit_confirm = true;
            self.quit_t = 0.0;
            ctx.play(Sfx::UiBack);
            return None;
        }
        if std::mem::take(&mut self.card_clicked) {
            return self.jump_in(ctx);
        }
        let next = std::mem::take(&mut self.next_clicked);
        if next || is_key_pressed(KeyCode::Space) || choose {
            if self.focus == Focus::Card && !choose {
                return self.jump_in(ctx);
            }
            return self.open(ctx);
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = super::menu_look(ctx, 0);
        ctx.stage.draw(&ctx.gfx, &look);
        let beat = ctx.beat();
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        // Spotlights converging on the selection (the card when it has focus).
        let list_t = vec2(LIST_X + 240.0, self.sel_y);
        let card = Self::card_rect(g.vw);
        let card_t = vec2(card.x + card.w * 0.3, card.y + card.h * 0.6);
        let target = list_t + (card_t - list_t) * self.card_k;
        g.additive(true);
        for (sx, al) in [(target.x - 480.0, 0.10f32), (target.x + 560.0, 0.10), (target.x + 60.0, 0.06)] {
            let src = vec2(sx, -80.0);
            let dir = (target - src).normalize();
            let nrm = vec2(-dir.y, dir.x);
            let len = (target - src).length() + 260.0;
            let end = src + dir * len;
            for (k, wd) in [1.0f32, 1.8].iter().enumerate() {
                let c0 = alpha(brighten(acc, 0.5), al * (1.0 + beat.pulse * 0.6) / (k as f32 + 1.0));
                draw::quad([src - nrm * 14.0, src + nrm * 14.0, end + nrm * 170.0 * *wd, end - nrm * 170.0 * *wd], [c0, c0, alpha(c0, 0.0), alpha(c0, 0.0)]);
            }
        }
        g.additive(false);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        if ctx.gfx.mobile_ui {
            return self.draw_mobile(ctx);
        }
        let beat = ctx.beat();
        let acc = ctx.stage.accent;
        let acc2 = ctx.stage.accent2;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);

        // ---- logo
        let lk = ease_out_expo(self.intro);
        crate::logo::draw_logo(&ctx.gfx, 0, vec2(318.0 - (1.0 - lk) * 120.0, 158.0), 0.38, 1.0, ctx.time, beat.pulse, acc, acc2);

        self.draw_list(ctx, beat.pulse);
        self.draw_dashboard(ctx);

        // ---- footer
        super::now_playing(ctx, 40.0, vh - 92.0);
        account_line(ctx, 40.0, vh - 30.0);
        let hints: Vec<(&str, &str)> = if self.focus == Focus::Card {
            vec![("↑ ↓", t!("menus.title.hint_modes")), ("←", t!("menus.title.hint_back_to_list")), ("ESC", t!("menus.title.quit"))]
        } else if self.last.is_some() {
            vec![("↑ ↓", t!("menus.title.hint_modes")), ("→", t!("menus.title.jump_back_in")), ("ESC", t!("menus.title.quit"))]
        } else {
            vec![("↑ ↓", t!("menus.title.hint_modes")), ("ESC", t!("menus.title.quit"))]
        };
        let label = if self.focus == Focus::Card { t!("menus.title.jump_in") } else { mode_name(self.sel) };
        let bw = draw::measure(&ctx.gfx, F::Hero, label, 34.0, 0.02) + 84.0;
        ui::hint_bar_fit(&ctx.gfx, vw - bw - 80.0, vh - 56.0, (vw - bw - 820.0).max(300.0), &hints);
        super::import_status(ctx);
        draw::text_t(&ctx.gfx, F::Ui, &format!("v{}", crate::update::current_version()), vw - 40.0, 30.0, 14.0, 0.2, TEXT_FAINT, Align::Right);
        if self.tut.is_none() && !self.quit_confirm {
            if let Some(c) = super::update_banner(ctx, vec2(vw - 760.0, 52.0), 700.0) {
                self.update_click = Some(c);
            }
        }
        if ui::next_button(&mut ctx.ui, &ctx.gfx, label, acc) && !self.quit_confirm && self.tut.is_none() && !self.tut_closed {
            self.next_clicked = true;
        }
        if let Some((m, t)) = &self.flash {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, m, LIST_X, 878.0, 15.0, 0.2, alpha(AMBER, clamp01(*t / 0.4)), Align::Left);
        }
        self.draw_tutorial_prompt(ctx);
        if self.quit_confirm {
            self.draw_quit(ctx);
        }
    }
}

impl Title {
    /// The modes as a numbered track list on a timeline rail.
    fn draw_list(&mut self, ctx: &mut Ctx, pulse: f32) {
        let acc = ctx.stage.accent;
        let g = &ctx.gfx;
        let top = row(0).0 - 70.0;
        let bottom = row(5).0 + 40.0;
        let appear_rail = ease_out_cubic(clamp01(self.intro * 2.0));
        // Rail with a tick per mode and the marker riding it.
        let rail_bottom = top + (bottom - top) * appear_rail;
        draw_line(RAIL_X, top, RAIL_X, rail_bottom, 2.0, alpha(LINE, 0.9));
        for i in 0..6 {
            let (cy, _) = row(i);
            if cy < rail_bottom {
                let on = self.anim[i];
                draw_line(RAIL_X - 6.0 - 4.0 * on, cy, RAIL_X + 6.0 + 4.0 * on, cy, 2.0, alpha(mix(LINE, acc, on), 1.0));
            }
        }
        let my = self.sel_y;
        g.additive(true);
        draw::glow_raw(g, vec2(RAIL_X, my), 34.0 + 16.0 * pulse, alpha(acc, 0.35 + 0.35 * pulse));
        g.additive(false);
        draw::diamond(vec2(RAIL_X, my), 9.0 + 3.0 * pulse, mix(acc, WHITE, 0.35));
        draw_line(RAIL_X, top - 6.0, RAIL_X, my - 14.0, 3.0, alpha(acc, 0.7 * appear_rail));

        for (i, icon) in MODES.iter().enumerate() {
            let (name, desc) = (mode_name(i), mode_desc(i));
            let (cy, size) = row(i);
            let a = self.anim[i];
            let appear = ease_out_cubic(clamp01(self.intro * 2.4 - 0.15 - i as f32 * 0.12));
            if appear <= 0.0 {
                continue;
            }
            let slide = (1.0 - appear) * -60.0 + a * 18.0;
            let x = LIST_X + slide;
            // Index number.
            let num = format!("{:02}", i + 1);
            draw::text_t(g, F::Mono, &num, x, cy, 15.0, 0.0, alpha(mix(TEXT_FAINT, acc, a), appear), Align::Left);
            let ix = x + 46.0;
            let isz = if i == 0 { 46.0 } else { 26.0 };
            draw_icon(icon, vec2(ix + isz * 0.4, cy), isz, alpha(mix(TEXT_DIM, WHITE, a), appear), acc);
            let lx = ix + isz + 22.0;
            let tw = draw::measure(g, F::Hero, name, size, 0.0);
            // Selection band behind the label.
            if a > 0.02 {
                let band = Rect::new(lx - 26.0, cy - size * 0.52, (tw + 90.0) * ease_out_cubic(a), size * 1.04);
                draw::skew_grad(band, size * 0.3, alpha(acc, 0.85 * a), alpha(acc, 0.0));
                draw::hatch(band, 12.0, 1.0, alpha(WHITE, 0.05 * a));
            }
            if a > 0.5 {
                draw::text_stroke(g, F::Hero, name, lx, cy, size, 0.0, alpha(WHITE, appear), alpha(scale_rgb(acc, 0.45), appear * a), 3.0, Align::Left);
            } else {
                draw::text_t(g, F::Hero, name, lx, cy, size, 0.0, alpha(mix(TEXT_DIM, WHITE, a), appear), Align::Left);
            }
            // What it is: under PLAY, beside the others.
            if a > 0.3 {
                let k = clamp01((a - 0.3) / 0.7) * appear;
                if i == 0 {
                    draw::text_t(g, F::UiSemi, desc, lx + 4.0, cy + size * 0.62, 19.0, 0.02, alpha(WHITE, 0.85 * k), Align::Left);
                    if ctx.lib.songs.is_empty() {
                        draw::text_t(g, F::UiBold, t!("menus.title.no_songs"), lx + 4.0, cy + size * 0.62 + 30.0, 14.0, 0.14, alpha(AMBER, k), Align::Left);
                    }
                } else {
                    draw::text_t(g, F::UiSemi, desc, lx + tw + 34.0, cy + 2.0, 16.0, 0.02, alpha(TEXT, 0.8 * k), Align::Left);
                }
            }
        }
    }

    /// Right column: JUMP BACK IN, your numbers, friends online.
    fn draw_dashboard(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let vw = ctx.gfx.vw;
        let (x0, w) = Self::dash(vw);
        let k = ease_out_cubic(clamp01(self.intro * 1.8 - 0.35));
        if k <= 0.0 {
            return;
        }
        let dx = (1.0 - k) * 80.0;
        let x0 = x0 + dx;

        // ---- JUMP BACK IN
        let card = Rect::new(x0, 300.0, w, 296.0);
        let focus = self.card_k;
        let over = card.contains(ctx.ui.mouse) && self.last.is_some();
        if over && ctx.ui.pressed && !ctx.ui.consumed && !self.quit_confirm && self.tut.is_none() {
            ctx.ui.consumed = true;
            self.card_clicked = true;
            ctx.ui.sounds.push(Sfx::UiSelect);
        }
        draw::chamfer(card, 22.0, alpha(hex(0x0d0a1e), 0.86 * k));
        draw::chamfer_line(card, 22.0, 1.5 + focus, alpha(mix(acc, WHITE, focus * 0.7), (0.45 + 0.55 * focus) * k));
        let beat = ctx.beat();
        match self.last.as_ref().map(|l| (l.entry.clone(), l.diff, l.best.clone())) {
            Some((e, d, best)) => {
                let cover = ctx.cover(&e);
                let g = &ctx.gfx;
                draw::text_t(g, F::UiBold, t!("menus.title.jump_back_in"), card.x + 32.0, card.y + 36.0, 14.0, 0.4, alpha(acc, k), Align::Left);
                let cs = 196.0;
                let cr = Rect::new(card.x + 32.0, card.y + 66.0, cs, cs);
                g.additive(true);
                draw::glow_raw(g, vec2(cr.x + cs / 2.0, cr.y + cs / 2.0), cs * (0.8 + 0.08 * beat.pulse), alpha(e.accent(), (0.25 + 0.2 * focus) * k));
                g.additive(false);
                draw_rectangle(cr.x - 3.0, cr.y - 3.0, cs + 6.0, cs + 6.0, alpha(WHITE, 0.85 * k));
                match cover {
                    Some(t) => draw_texture_ex(&t, cr.x, cr.y, alpha(WHITE, k), DrawTextureParams { dest_size: Some(vec2(cs, cs)), ..Default::default() }),
                    None => draw_rectangle(cr.x, cr.y, cs, cs, alpha(mix(BG1, e.accent(), 0.4), k)),
                }
                let tx = cr.x + cs + 34.0;
                let tw = card.x + card.w - tx - 30.0;
                let title = draw::fit(g, F::Hero, &crate::i18n::upper(&e.meta.title), 44.0, 0.0, tw);
                draw::text_t(g, F::Hero, &title, tx, cr.y + 26.0, 44.0, 0.0, alpha(WHITE, k), Align::Left);
                let artist = draw::fit(g, F::UiSemi, &e.meta.artist, 19.0, 0.04, tw);
                draw::text_t(g, F::UiSemi, &artist, tx, cr.y + 66.0, 19.0, 0.04, alpha(TEXT_DIM, k), Align::Left);
                // Difficulty chip, then your best on it.
                let dc = d.color();
                let dn = d.name();
                let dw = draw::measure(g, F::HeroB, dn, 17.0, 0.04) + 28.0;
                let dr = Rect::new(tx, cr.y + 94.0, dw, 32.0);
                draw::skew(dr, 8.0, alpha(dc, k));
                draw::text_t(g, F::HeroB, dn, dr.x + dw / 2.0 + 4.0, dr.y + 16.0, 17.0, 0.04, alpha(BG0, k), Align::Center);
                let bx = dr.x + dw + 22.0;
                let room = (tx + tw - bx).max(60.0);
                match best {
                    Some(b) => {
                        let gh = 38.0 * 0.72;
                        let gw0 = draw::grade_width(g, &b.grade, gh);
                        draw::grade(g, &b.grade, vec2(bx + gw0 / 2.0, dr.y + 16.0), gh, k);
                        let gw = gw0 + 14.0;
                        let line = format!("{}  ·  {:.2}%{}", crate::online::types::thousands(b.score), b.accuracy * 100.0, if b.full_combo { "  ·  FC" } else { "" });
                        let line = draw::fit(g, F::Mono, &line, 16.0, 0.0, (room - gw).max(40.0));
                        draw::text_t(g, F::Mono, &line, bx + gw, dr.y + 17.0, 16.0, 0.0, alpha(TEXT, k), Align::Left);
                    }
                    None => {
                        let line = draw::fit(g, F::UiSemi, t!("menus.title.not_cleared"), 16.0, 0.02, room);
                        draw::text_t(g, F::UiSemi, &line, bx, dr.y + 16.0, 16.0, 0.02, alpha(TEXT_DIM, k), Align::Left);
                    }
                }
                // Play button under the text, level with the cover's bottom (Enter / A while
                // the card has focus).
                let br = Rect::new(tx, cr.y + cs - 54.0, tw.min(230.0), 54.0);
                let hot = focus.max(if over { 1.0 } else { 0.0 });
                let pulse = 0.5 + 0.5 * (ctx.time * 4.0).sin();
                draw::skew(br, 14.0, alpha(mix(alpha(acc, 0.25), acc, hot), k));
                if focus > 0.5 {
                    draw::skew_line(Rect::new(br.x - 5.0, br.y - 5.0, br.w + 10.0, br.h + 10.0), 14.0, 1.5, alpha(acc, (0.35 + 0.4 * pulse) * k));
                }
                draw::text_t(g, F::Hero, t!("menus.title.play"), br.x + br.w / 2.0 - 16.0, br.y + br.h / 2.0, 28.0, 0.02, alpha(if hot > 0.5 { BG0 } else { WHITE }, k), Align::Center);
                let gx = br.x + br.w - 40.0;
                let gy = br.y + br.h / 2.0;
                let gc = alpha(if hot > 0.5 { BG0 } else { WHITE }, k);
                if crate::prompts::active() {
                    crate::prompts::draw(g, crate::prompts::Glyph::A, gx - 10.0, gy, 13.0, k);
                } else {
                    draw_line(gx + 10.0, gy - 9.0, gx + 10.0, gy + 2.0, 3.0, gc);
                    draw_line(gx + 11.0, gy + 2.0, gx - 4.0, gy + 2.0, 3.0, gc);
                    draw::poly(&[vec2(gx - 10.0, gy + 2.0), vec2(gx - 2.0, gy - 5.0), vec2(gx - 2.0, gy + 9.0)], gc);
                }
            }
            None => {
                let g = &ctx.gfx;
                draw::text_t(g, F::UiBold, t!("menus.title.welcome"), card.x + 32.0, card.y + 36.0, 14.0, 0.4, alpha(acc, k), Align::Left);
                let head = draw::fit(g, F::Hero, t!("menus.title.first_track"), 44.0, 0.0, card.w - 64.0);
                draw::text_t(g, F::Hero, &head, card.x + 32.0, card.y + 104.0, 44.0, 0.0, alpha(WHITE, k), Align::Left);
                let n = ctx.lib.songs.len();
                let line = if n == 0 { t!("menus.title.library_empty").to_string() } else { tn!("menus.title.songs_ready", n) };
                let line = draw::fit(g, F::UiSemi, &line, 18.0, 0.02, card.w - 64.0);
                draw::text_t(g, F::UiSemi, &line, card.x + 32.0, card.y + 152.0, 18.0, 0.02, alpha(TEXT_DIM, k), Align::Left);
            }
        }

        // ---- your numbers
        let ty = card.y + card.h + 26.0;
        let tiles = [(t!("menus.title.cleared"), self.cleared.to_string()), (t!("menus.title.s_ranks"), self.s_ranks.to_string()), (t!("menus.title.full_combos"), self.full_combos.to_string())];
        let gap = 16.0;
        let tw = (w - gap * 2.0) / 3.0;
        for (i, (label, value)) in tiles.iter().enumerate() {
            let r = Rect::new(x0 + i as f32 * (tw + gap), ty, tw, 104.0);
            let g = &ctx.gfx;
            draw::chamfer(r, 14.0, alpha(hex(0x0d0a1e), 0.8 * k));
            draw::chamfer_line(r, 14.0, 1.0, alpha(LINE, 0.9 * k));
            draw::text_t(g, F::HeroB, value, r.x + 24.0, r.y + 44.0, 46.0, 0.0, alpha(WHITE, k), Align::Left);
            let label = draw::fit(g, F::UiBold, label, 12.0, 0.3, r.w - 36.0);
            draw::text_t(g, F::UiBold, &label, r.x + 26.0, r.y + 82.0, 12.0, 0.3, alpha(TEXT_DIM, k), Align::Left);
        }

        // ---- friends online
        let fy = ty + 104.0 + 30.0;
        self.draw_friends(ctx, x0, fy, w, k);
    }

    fn draw_friends(&mut self, ctx: &mut Ctx, x: f32, y: f32, w: f32, k: f32) {
        use crate::online::Status;
        let acc = ctx.stage.accent;
        let status = ctx.account.status;
        let friends = ctx.online.social.friends.as_ref().map(|f| f.friends.clone());
        {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, t!("menus.title.friends"), x + 2.0, y, 14.0, 0.4, alpha(acc, k), Align::Left);
        }
        let msg = match (status, &friends) {
            (Status::Offline, _) => Some(t!("menus.title.friends_offline")),
            (Status::LoggedOut, _) | (Status::Idle, _) => Some(t!("menus.title.friends_login")),
            (_, None) => Some(t!("menus.loading")),
            (_, Some(f)) if f.is_empty() => Some(t!("menus.title.friends_none")),
            _ => None,
        };
        if let Some(m) = msg {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiSemi, m, x + 2.0, y + 36.0, 16.0, 0.02, alpha(TEXT_DIM, k), Align::Left);
            return;
        }
        let mut list = friends.unwrap_or_default();
        list.sort_by_key(|f| (!f.online, f.username.to_lowercase()));
        let online = list.iter().filter(|f| f.online).count();
        {
            let g = &ctx.gfx;
            let lw = draw::measure(g, F::UiBold, t!("menus.title.friends"), 14.0, 0.4);
            draw::text_t(g, F::UiBold, &format!("·  {}", t!("menus.title.online", n = online)), x + lw + 14.0, y, 14.0, 0.3, alpha(if online > 0 { MINT } else { TEXT_DIM }, k), Align::Left);
        }
        let s = 50.0;
        let step = 84.0;
        let n = ((w / step) as usize).max(1);
        for (i, f) in list.iter().take(n).enumerate() {
            let ax = x + i as f32 * step;
            let ay = y + 22.0;
            let tex = f.image.as_deref().and_then(|u| ctx.online.images.get(u));
            let g = &ctx.gfx;
            match tex {
                Some(t) => draw_texture_ex(&t, ax, ay, alpha(WHITE, k * if f.online { 1.0 } else { 0.55 }), DrawTextureParams { dest_size: Some(vec2(s, s)), ..Default::default() }),
                None => {
                    draw::chamfer(Rect::new(ax, ay, s, s), s * 0.18, alpha(mix(BG2, acc, if f.online { 0.45 } else { 0.15 }), k));
                    let init: String = f.username.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    draw::text_t(g, F::HeroB, &init, ax + s / 2.0, ay + s / 2.0, s * 0.48, 0.0, alpha(if f.online { WHITE } else { TEXT_DIM }, k), Align::Center);
                }
            }
            let dot = vec2(ax + s - 2.0, ay + s - 2.0);
            draw::disc(dot, 7.0, alpha(hex(0x0b0819), k), 14);
            draw::disc(dot, 5.0, alpha(if f.online { MINT } else { TEXT_FAINT }, k), 14);
            let shown = f.display_name.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| f.username.clone());
            let shown = draw::fit(g, F::UiSemi, &shown, 13.0, 0.02, step - 8.0);
            draw::text_t(g, F::UiSemi, &shown, ax + s / 2.0, ay + s + 18.0, 13.0, 0.02, alpha(if f.online { TEXT } else { TEXT_DIM }, k), Align::Center);
        }
    }

    fn draw_quit(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let k = ease_out_expo(clamp01(self.quit_t / 0.35));
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.78 * k));
        // Full-width slanted band.
        let cy = vh / 2.0 - 30.0;
        let band_h = 210.0;
        let off = (1.0 - k) * vw;
        draw::poly(
            &[vec2(-off, cy - band_h / 2.0 + 40.0), vec2(vw - off, cy - band_h / 2.0 - 40.0), vec2(vw - off, cy + band_h / 2.0 - 40.0), vec2(-off, cy + band_h / 2.0 + 40.0)],
            alpha(scale_rgb(acc, 0.85), 0.95),
        );
        draw::hatch(Rect::new(0.0, cy - 160.0, vw, 320.0), 16.0, 1.0, alpha(WHITE, 0.04 * k));
        draw::poly(
            &[vec2(off, cy + band_h / 2.0 + 50.0), vec2(vw + off, cy + band_h / 2.0 - 30.0), vec2(vw + off, cy + band_h / 2.0 - 22.0), vec2(off, cy + band_h / 2.0 + 58.0)],
            alpha(WHITE, 0.9 * k),
        );
        draw::text_stroke(g, F::Hero, t!("menus.title.quit_game"), vw / 2.0, cy - 6.0, 110.0, 0.0, WHITE, scale_rgb(acc, 0.35), 4.0, Align::Center);
        // Buttons.
        let labels = [("ENTER", t!("menus.title.quit")), ("ESC", t!("menus.title.stay"))];
        for (i, (key, label)) in labels.iter().enumerate() {
            let w = 300.0;
            let r = Rect::new(vw / 2.0 - w - 20.0 + i as f32 * (w + 40.0), cy + 170.0, w, 70.0);
            let over = r.contains(ctx.ui.mouse);
            if over && ctx.ui.pressed {
                if i == 0 {
                    self.quit_now = true;
                } else {
                    self.quit_cancel = true;
                }
            }
            let fill = if i == 0 { if over { CORAL } else { alpha(CORAL, 0.75) } } else if over { alpha(WHITE, 0.95) } else { alpha(WHITE, 0.15) };
            draw::skew(r, 18.0, alpha(fill, k));
            let tc = if i == 0 || over { if i == 0 { WHITE } else { BG0 } } else { WHITE };
            let kw = draw::keycap(g, r.x + 40.0, r.y + r.h / 2.0, key, 15.0, alpha(tc, k));
            draw::text_t(g, F::Hero, label, r.x + 60.0 + kw, r.y + r.h / 2.0, 34.0, 0.02, alpha(tc, k), Align::Left);
        }
    }
}

/// The tutorial in controller words (Settings → CONTROLS, or the prompt when a controller
/// connects). None while the tutorial song isn't downloaded.
pub fn start_pad_tutorial(ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
    let l = super::game::LoadThenPlay::pad_tutorial(ctx)?;
    ctx.audio.set_lowpass(350.0, 0.45);
    ctx.audio.set_music_gain(0.0, 0.6);
    Some(Box::new(l))
}

/// The tutorial (the tutorial song with its captions), or None if it isn't downloaded yet.
fn start_tutorial(ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
    let l = super::game::LoadThenPlay::tutorial(ctx)?;
    ctx.audio.set_lowpass(350.0, 0.45);
    ctx.audio.set_music_gain(0.0, 0.6);
    Some(Box::new(l))
}

/// Bottom-left "logged in as <name>" (+ an OFFLINE badge when tokigame.com can't be reached).
pub fn account_line(ctx: &Ctx, x: f32, y: f32) {
    use crate::online::Status;
    let g = &ctx.gfx;
    let (name, offline) = match ctx.account.status {
        Status::Online => (ctx.account.user.as_ref().map(|u| u.username.clone()), false),
        Status::Offline => (ctx.settings.account_name.clone(), true),
        _ => return,
    };
    let mut x = x;
    if let Some(n) = name {
        let lead = t!("menus.title.logged_in_as");
        draw::text_t(g, F::UiSemi, lead, x, y, 14.0, 0.04, TEXT_DIM, Align::Left);
        x += draw::measure(g, F::UiSemi, lead, 14.0, 0.04) + 8.0;
        let n = draw::fit(g, F::UiBold, &n, 15.0, 0.04, 360.0);
        draw::text_t(g, F::UiBold, &n, x, y, 15.0, 0.04, TEXT, Align::Left);
        x += draw::measure(g, F::UiBold, &n, 15.0, 0.04) + 14.0;
    }
    if offline {
        let w = draw::measure(g, F::UiBold, t!("menus.title.offline"), 12.0, 0.2) + 20.0;
        let r = Rect::new(x, y - 12.0, w, 24.0);
        draw::chamfer(r, 5.0, alpha(AMBER, 0.16));
        draw::chamfer_line(r, 5.0, 1.2, AMBER);
        draw::text_t(g, F::UiBold, t!("menus.title.offline"), r.x + w / 2.0, y, 12.0, 0.2, AMBER, Align::Center);
    }
}

impl Title {
    fn update_tutorial_prompt(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let tut = self.tut.as_mut()?;
        tut.t += ctx.dt;
        let click = tut.click.take();
        if tut.waiting {
            // Said yes before the song finished downloading: start as soon as it's here.
            if let Some(s) = start_tutorial(ctx) {
                self.tut = None;
                return Some(s);
            }
            if is_key_pressed(KeyCode::Escape) || click == Some(false) || !ctx.lib.download.active() {
                if !ctx.lib.download.active() {
                    ctx.play(Sfx::UiError);
                    self.flash = Some((t!("menus.title.tut_failed").into(), 5.0));
                }
                self.tut = None;
                self.sel = 1;
            }
            return None;
        }
        let yes = click == Some(true) || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Y);
        let no = click == Some(false) || is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::N);
        if !(yes || no) {
            return None;
        }
        ctx.settings.first_run = false;
        ctx.settings.save();
        if no {
            ctx.play(Sfx::UiBack);
            self.tut = None;
            self.sel = 1;
            return None;
        }
        if let Some(s) = start_tutorial(ctx) {
            self.tut = None;
            return Some(s);
        }
        if ctx.lib.download.active() {
            ctx.play(Sfx::UiSelect);
            tut.waiting = true;
            tut.t = 0.0;
        } else {
            ctx.play(Sfx::UiError);
            self.flash = Some((t!("menus.title.tut_later").into(), 5.0));
            self.tut = None;
            self.sel = 1;
        }
        None
    }

    fn draw_tutorial_prompt(&mut self, ctx: &mut Ctx) {
        let Some(tut) = self.tut.as_mut() else { return };
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let k = ease_out_expo(clamp01(tut.t / 0.35));
        let g = &ctx.gfx;
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.8 * k));
        let cy = vh / 2.0 - 40.0;
        let band_h = 250.0;
        let off = (1.0 - k) * vw;
        draw::poly(
            &[vec2(-off, cy - band_h / 2.0 + 40.0), vec2(vw - off, cy - band_h / 2.0 - 40.0), vec2(vw - off, cy + band_h / 2.0 - 40.0), vec2(-off, cy + band_h / 2.0 + 40.0)],
            alpha(scale_rgb(acc, 0.85), 0.95),
        );
        draw::hatch(Rect::new(0.0, cy - 170.0, vw, 340.0), 16.0, 1.0, alpha(WHITE, 0.04 * k));
        if tut.waiting {
            draw::text_stroke(g, F::Hero, t!("menus.title.tut_getting"), vw / 2.0, cy - 30.0, 84.0, 0.0, WHITE, scale_rgb(acc, 0.35), 4.0, Align::Center);
            let dl = &ctx.lib.download;
            let bar = Rect::new(vw / 2.0 - 300.0, cy + 40.0, 600.0, 10.0);
            draw::skew(bar, 6.0, alpha(WHITE, 0.25));
            draw::skew(Rect::new(bar.x, bar.y, bar.w * dl.fraction(), bar.h), 6.0, WHITE);
            let line = format!("{}  ·  {}", dl.headline(), dl.bytes_line().to_uppercase());
            draw::text_t(g, F::UiBold, &line, vw / 2.0, cy + 78.0, 15.0, 0.16, alpha(WHITE, 0.9), Align::Center);
            draw::text_t(g, F::UiSemi, t!("menus.title.tut_autostart"), vw / 2.0, cy + 108.0, 17.0, 0.02, alpha(WHITE, 0.8), Align::Center);
        } else {
            draw::text_stroke(g, F::Hero, t!("menus.title.first_time"), vw / 2.0, cy - 40.0, 96.0, 0.0, WHITE, scale_rgb(acc, 0.35), 4.0, Align::Center);
            draw::text_t(g, F::UiSemi, t!("menus.title.tut_offer"), vw / 2.0, cy + 34.0, 21.0, 0.02, alpha(WHITE, 0.9), Align::Center);
            draw::text_t(g, F::UiSemi, t!("menus.title.tut_find_again"), vw / 2.0, cy + 66.0, 17.0, 0.02, alpha(WHITE, 0.7), Align::Center);
        }
        let labels: &[(&str, &str, bool)] = if tut.waiting { &[("ESC", t!("menus.cancel"), false)] } else { &[("ENTER", t!("menus.title.play_tutorial"), true), ("ESC", t!("menus.title.not_now"), false)] };
        let w = 400.0;
        let total = labels.len() as f32 * w + (labels.len() as f32 - 1.0) * 40.0;
        for (i, (key, label, yes)) in labels.iter().enumerate() {
            let r = Rect::new(vw / 2.0 - total / 2.0 + i as f32 * (w + 40.0), cy + 180.0, w, 70.0);
            let over = r.contains(ctx.ui.mouse);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                tut.click = Some(*yes);
            }
            let fill = if *yes { if over { WHITE } else { alpha(WHITE, 0.9) } } else if over { alpha(WHITE, 0.3) } else { alpha(WHITE, 0.15) };
            draw::skew(r, 18.0, alpha(fill, k));
            let tc = if *yes { scale_rgb(acc, 0.45) } else { WHITE };
            let kw = draw::keycap(g, r.x + 40.0, r.y + r.h / 2.0, key, 15.0, alpha(tc, k));
            draw::text_t(g, F::Hero, label, r.x + 60.0 + kw, r.y + r.h / 2.0, 32.0, 0.02, alpha(tc, k), Align::Left);
        }
    }
}

/// Simple vector icons for the mode panels.
pub fn draw_icon(kind: &str, c: Vec2, s: f32, col: Color, acc: Color) {
    match kind {
        "play" => {
            draw::poly(&[c + vec2(-s * 0.35, -s * 0.45), c + vec2(s * 0.5, 0.0), c + vec2(-s * 0.35, s * 0.45)], col);
            draw::outline(&[c + vec2(-s * 0.55, -s * 0.62), c + vec2(s * 0.75, 0.0), c + vec2(-s * 0.55, s * 0.62)], 2.0, alpha(acc, col.a), true);
        }
        "build" => {
            for i in 0..5 {
                let hgt = [0.5, 0.9, 0.65, 1.0, 0.4][i] * s;
                let x = c.x - s * 0.6 + i as f32 * s * 0.3;
                draw_rectangle(x, c.y + s * 0.45 - hgt, s * 0.18, hgt, col);
            }
            draw::diamond(c + vec2(s * 0.55, -s * 0.5), s * 0.16, alpha(acc, col.a));
        }
        "learn" => {
            draw::ring(c, s * 0.5, 3.0, col, 40);
            draw::poly(&[c + vec2(-s * 0.12, -s * 0.22), c + vec2(s * 0.22, 0.0), c + vec2(-s * 0.12, s * 0.22)], col);
            draw::sparkle(c + vec2(s * 0.5, -s * 0.5), s * 0.2, 0.0, alpha(acc, col.a));
        }
        "friends" => {
            for (dx, r, a) in [(-s * 0.22, s * 0.2, 1.0f32), (s * 0.24, s * 0.16, 0.7)] {
                let hc = c + vec2(dx, -s * 0.22);
                draw::ring(hc, r, 3.0, alpha(col, col.a * a), 28);
                draw::arc(hc + vec2(0.0, r * 2.9), r * 1.7, 3.0, std::f32::consts::PI * 1.15, std::f32::consts::PI * 1.85, alpha(col, col.a * a), 20);
            }
            draw::sparkle(c + vec2(s * 0.55, -s * 0.55), s * 0.16, 0.0, alpha(acc, col.a));
        }
        "gear" => {
            let n = 8;
            let mut pts = Vec::new();
            for i in 0..n * 4 {
                let a = i as f32 / (n * 4) as f32 * std::f32::consts::TAU;
                let r = if (i / 2) % 2 == 0 { s * 0.55 } else { s * 0.42 };
                pts.push(c + vec2(a.cos(), a.sin()) * r);
            }
            draw::outline(&pts, 3.0, col, true);
            draw::ring(c, s * 0.18, 3.0, alpha(acc, col.a), 24);
        }
        _ => {
            draw::sparkle(c, s * 0.6, 0.0, col);
            draw::sparkle(c + vec2(s * 0.55, -s * 0.45), s * 0.22, 0.0, alpha(acc, col.a));
        }
    }
}

// ---------------------------------------------------------------- phones

/// Modes on a phone (index in MODES). No Song Builder (it needs files and a mouse).
const PHONE_MODES: [usize; 4] = [1, 2, 4, 5];

impl Title {
    /// Phones: the logo, JUMP BACK IN, your numbers, and the modes as big buttons (PLAY first,
    /// near the thumb). Upright: one column; sideways: logo and your stuff left, buttons right.
    fn draw_mobile(&mut self, ctx: &mut Ctx) {
        use super::mui;
        let beat = ctx.beat();
        let (acc, acc2) = (ctx.stage.accent, ctx.stage.accent2);
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let port = vh > vw;
        let pad = mui::PAD;
        let real = ctx.ui.mouse;
        if self.quit_confirm || self.tut.is_some() {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        let (lx, lw, rx, rw) = if port { (pad, vw - 2.0 * pad, pad, vw - 2.0 * pad) } else { (pad * 1.5, vw * 0.5 - pad * 2.5, vw * 0.5 + pad * 0.5, vw * 0.5 - pad * 2.0) };
        let lk = ease_out_expo(self.intro);
        let logo_c = if port { vec2(vw / 2.0, 150.0) } else { vec2(lx + lw / 2.0, 118.0) };
        crate::logo::draw_logo(&ctx.gfx, 0, logo_c - vec2(0.0, (1.0 - lk) * 40.0), 0.34, 1.0, ctx.time, beat.pulse, acc, acc2);
        let mut y = if port { 290.0 } else { 230.0 };
        if let Some(u) = &ctx.account.user {
            let hi = t!("menus.title.hi", name = crate::i18n::upper(&u.username));
            mui::label(ctx, F::UiBold, &hi, lx + lw / 2.0, y - 34.0, 22.0, lw, TEXT_DIM, Align::Center);
        }

        // JUMP BACK IN: the last song, one tap to play it again.
        if let Some(l) = &self.last {
            let r = Rect::new(lx, y, lw, 150.0);
            if mui::tap(ctx, "m_jump", r) {
                self.card_clicked = true;
                ctx.ui.sounds.push(Sfx::UiSelect);
            }
            mui::card(r);
            let cs = r.h - 28.0;
            if let Some(t) = ctx.cover(&l.entry) {
                draw_texture_ex(&t, r.x + 14.0, r.y + 14.0, WHITE, DrawTextureParams { dest_size: Some(vec2(cs, cs)), ..Default::default() });
            }
            let tx = r.x + cs + 34.0;
            let tw = r.w - cs - 60.0;
            draw::text_t(&ctx.gfx, F::UiBold, t!("menus.title.jump_back_in"), tx, r.y + 30.0, 17.0, 0.3, acc, Align::Left);
            mui::label(ctx, F::Hero, &crate::i18n::upper(&l.entry.meta.title), tx, r.y + 70.0, 38.0, tw, WHITE, Align::Left);
            let sub = match &l.best {
                Some(b) => format!("{}  ·  {} {} {:.1}%", l.diff.name(), t!("menus.title.best"), b.grade, b.accuracy * 100.0),
                None => l.diff.name().to_string(),
            };
            mui::label(ctx, F::UiBold, &sub, tx, r.y + 112.0, 20.0, tw, mix(l.diff.color(), WHITE, 0.3), Align::Left);
            y += 170.0;
        }
        // Your numbers.
        let tiles = [(t!("menus.title.cleared"), self.cleared.to_string()), (t!("menus.title.s_ranks"), self.s_ranks.to_string()), (t!("menus.title.full_combos"), self.full_combos.to_string())];
        let tw = (lw - 24.0) / 3.0;
        for (i, (name, v)) in tiles.iter().enumerate() {
            let r = Rect::new(lx + i as f32 * (tw + 12.0), y, tw, 92.0);
            mui::card(r);
            draw::text_t(&ctx.gfx, F::Hero, v, r.center().x, r.y + 40.0, 38.0, 0.0, WHITE, Align::Center);
            mui::label(ctx, F::UiBold, name, r.center().x, r.y + 74.0, 15.0, r.w - 12.0, TEXT_DIM, Align::Center);
        }

        // Buttons: PLAY big, then the other modes two by two (upright: anchored to the bottom).
        let (tile_h, play_h, gap) = (112.0, 150.0, 16.0);
        let block = play_h + gap + 2.0 * tile_h + gap;
        let by = if port { vh - 56.0 - block } else { (vh - block) / 2.0 };
        if mui::button(ctx, "m_play", Rect::new(rx, by, rw, play_h), t!("menus.title.play"), true) {
            self.sel = 0;
            self.focus = Focus::List;
            self.next_clicked = true;
        }
        let hw = (rw - gap) / 2.0;
        for (k, idx) in PHONE_MODES.iter().enumerate() {
            let name = mode_name(*idx);
            let r = Rect::new(rx + (k % 2) as f32 * (hw + gap), by + play_h + gap + (k / 2) as f32 * (tile_h + gap), hw, tile_h);
            if mui::button(ctx, &format!("m_mode{idx}"), r, name, false) {
                self.sel = *idx;
                self.focus = Focus::List;
                self.next_clicked = true;
            }
        }
        if let Some((m, t)) = &self.flash {
            let fy = by - 34.0;
            mui::label(ctx, F::UiBold, m, rx + rw / 2.0, fy, 18.0, rw, alpha(AMBER, clamp01(*t / 0.4)), Align::Center);
        }
        ctx.ui.mouse = real;
        if self.quit_confirm {
            self.draw_mobile_dialog(ctx, t!("menus.title.quit_toki"), t!("menus.title.quit_bye"), t!("menus.title.quit"), t!("menus.title.stay"), false);
        } else if self.tut.is_some() {
            self.draw_mobile_dialog(ctx, t!("menus.title.first_time"), t!("menus.title.tut_offer_phone"), t!("menus.title.play_tutorial"), t!("menus.title.not_now"), true);
        }
    }

    /// Centred yes / no card over a dimmed screen (quit, the tutorial offer).
    fn draw_mobile_dialog(&mut self, ctx: &mut Ctx, title: &str, text: &str, yes: &str, no: &str, tutorial: bool) {
        use super::mui;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.8));
        let w = (vw - 2.0 * mui::PAD).min(640.0);
        let r = Rect::new((vw - w) / 2.0, vh / 2.0 - 190.0, w, 380.0);
        mui::card(r);
        draw::text_t(&ctx.gfx, F::Hero, title, r.center().x, r.y + 70.0, 52.0, 0.02, WHITE, Align::Center);
        let waiting = tutorial && self.tut.as_ref().is_some_and(|t| t.waiting);
        let line = if waiting { format!("{}  ·  {}", ctx.lib.download.headline(), ctx.lib.download.bytes_line()) } else { text.to_string() };
        for (i, l) in crate::ui::wrap_text(&ctx.gfx, F::Ui, &line, 22.0, 0.02, w - 60.0).iter().enumerate().take(3) {
            draw::text_t(&ctx.gfx, F::Ui, l, r.center().x, r.y + 140.0 + i as f32 * 32.0, 22.0, 0.02, TEXT, Align::Center);
        }
        let bw = (w - 60.0 - 16.0) / 2.0;
        let yes_hit = mui::button(ctx, "m_dlg_yes", Rect::new(r.x + 30.0, r.y + r.h - 130.0, bw, 100.0), yes, true);
        let no_hit = mui::button(ctx, "m_dlg_no", Rect::new(r.x + 30.0 + bw + 16.0, r.y + r.h - 130.0, bw, 100.0), no, false);
        if tutorial {
            if let Some(t) = self.tut.as_mut() {
                if yes_hit && !t.waiting {
                    t.click = Some(true);
                } else if no_hit {
                    t.click = Some(false);
                }
            }
        } else if yes_hit {
            self.quit_now = true;
        } else if no_hit {
            self.quit_cancel = true;
        }
    }
}
