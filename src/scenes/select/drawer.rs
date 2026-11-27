//! The right-edge drawer of song select: SONG (this song's board), RANKINGS (players by total
//! score) and FRIENDS (requests, friends with online dots, add, the feed). Collapsed by
//! default behind a slim handle; Tab or a click slides it open. Uses the shared friends store,
//! so live events show up here and in the FRIENDS screen alike.

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::online::hub::{diff_key, BoardKey, RANK_PAGE};
use crate::online::types::{ago, now_unix, thousands};
use crate::online::Status;
use crate::sfx::Sfx;
use crate::song::SongEntry;
use crate::ui::theme::*;
use crate::ui::{self, FieldOpts};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

fn tab_name(i: usize) -> &'static str {
    match i {
        0 => t!("menus.select.drawer.tab_song"),
        1 => t!("menus.select.drawer.tab_rankings"),
        _ => t!("menus.select.drawer.tab_friends"),
    }
}

// Open / closed and the tab are remembered while the game runs (it always starts collapsed).
static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TAB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const ADD: &str = "drawer_add";
const ROW: f32 = 46.0;

/// Something in the drawer the keyboard can land on.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    AddField,
    Incoming(String, String),
    Outgoing(String),
    Player(String),
}

#[derive(Clone, Debug, PartialEq)]
enum DAct {
    Toggle,
    Tab(usize),
    Scope(bool),
    Accept(String),
    Decline(String),
    Cancel(String),
    Profile(String),
    Add,
    Retry,
    Login,
}

pub struct Drawer {
    pub open: bool,
    t: f32,
    tab: usize,
    song_friends: bool,
    rank_friends: bool,
    sel: [usize; 3],
    scroll: [f32; 3],
    /// Content height of each tab from the last draw.
    content: [f32; 3],
    targets: Vec<(Target, f32)>,
    add_text: String,
    acts: Vec<DAct>,
    board_key: Option<BoardKey>,
    board_t: f32,
    profile: Option<String>,
    /// Set by song select each frame: what Y / R would report here (None = nothing).
    pub report_label: Option<&'static str>,
    /// Y / R / the chip asked to report (song select opens the dialog).
    pub report_req: bool,
    /// LOG IN pressed while logged out (song select opens the login screen).
    pub login_req: bool,
}

impl Drawer {
    pub fn new() -> Drawer {
        use std::sync::atomic::Ordering::Relaxed;
        let open = OPEN.load(Relaxed);
        Drawer {
            open,
            t: if open { 1.0 } else { 0.0 },
            tab: TAB.load(Relaxed).min(2),
            song_friends: false,
            rank_friends: false,
            sel: [0; 3],
            scroll: [0.0; 3],
            content: [0.0; 3],
            targets: Vec::new(),
            add_text: String::new(),
            acts: Vec::new(),
            board_key: None,
            board_t: 0.0,
            profile: None,
            report_label: None,
            report_req: false,
            login_req: false,
        }
    }

    pub fn open_on(&mut self, tab: usize) {
        self.open = true;
        self.t = 1.0;
        self.tab = tab.min(2);
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// Slide position 0..1 (eased, ~200 ms).
    pub fn k(&self) -> f32 {
        ease_out_cubic(clamp01(self.t))
    }

    fn width(g: &Gfx) -> f32 {
        (g.vw * 0.32).clamp(500.0, 640.0)
    }

    pub fn panel(&self, g: &Gfx) -> Rect {
        let w = Self::width(g);
        Rect::new(g.vw - w * self.k(), 20.0, w, g.vh - 40.0)
    }

    pub fn handle(&self, g: &Gfx) -> Rect {
        let p = self.panel(g);
        Rect::new(p.x - 34.0, g.vh / 2.0 - 96.0, 34.0, 192.0)
    }

    pub fn wheel(&mut self, dy: f32) {
        let i = self.tab;
        self.scroll[i] = (self.scroll[i] - dy * 46.0).max(0.0);
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let pad = crate::prompts::active();
        let mut v = vec![("TAB", t!("menus.close")), (if pad { "Q E" } else { "← →" }, t!("menus.select.drawer.hint_section")), ("↑ ↓", t!("menus.select.hint_pick"))];
        match self.tab {
            0 | 1 => {
                v.push((if pad { "F" } else { "SPACE" }, t!("menus.select.drawer.hint_scope")));
                if let (0, Some(l)) = (self.tab, self.report_label) {
                    v.push((if pad { "P" } else { "R" }, l));
                }
            }
            _ => {
                v.push(("ENTER", t!("menus.select.drawer.hint_open_accept")));
                v.push((if pad { "P" } else { "DEL" }, t!("menus.select.drawer.hint_decline")));
            }
        }
        v
    }

    /// Keys while the drawer is open (it has the keyboard).
    pub fn keys(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let typing = ctx.ui.focus == ui::id(ADD);
        if typing {
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                self.acts.push(DAct::Add);
            }
            if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Tab) {
                ctx.ui.focus = 0;
            }
            return None;
        }
        if is_key_pressed(KeyCode::Tab) || is_key_pressed(KeyCode::Escape) {
            self.open = false;
            ctx.play(Sfx::UiBack);
            return None;
        }
        let right = is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) || is_key_pressed(KeyCode::E);
        let left = is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) || is_key_pressed(KeyCode::Q);
        if right || left {
            self.tab = if right { (self.tab + 1) % 3 } else { (self.tab + 2) % 3 };
            ctx.play(Sfx::UiToggle);
            return None;
        }
        // Y on a controller (arrives as P) or R: report the map / shared playlist.
        if self.tab == 0 && self.report_label.is_some() && (is_key_pressed(KeyCode::P) || is_key_pressed(KeyCode::R)) {
            self.report_req = true;
            return None;
        }
        // Space, or X on a controller (it arrives as F).
        if self.tab < 2 && (is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::F)) {
            let f = if self.tab == 0 { !self.song_friends } else { !self.rank_friends };
            self.acts.push(DAct::Scope(f));
            return None;
        }
        let n = self.targets.len();
        let i = self.tab;
        if n > 0 {
            if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S) {
                self.sel[i] = (self.sel[i] + 1).min(n - 1);
                ctx.play(Sfx::UiScroll);
            }
            if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W) {
                self.sel[i] = self.sel[i].saturating_sub(1);
                ctx.play(Sfx::UiScroll);
            }
            if let Some((t, _)) = self.targets.get(self.sel[i].min(n - 1)).cloned() {
                if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                    match t.clone() {
                        Target::AddField => ctx.ui.focus = ui::id(ADD),
                        Target::Incoming(id, _) => self.acts.push(DAct::Accept(id)),
                        Target::Outgoing(_) => {}
                        Target::Player(name) => self.acts.push(DAct::Profile(name)),
                    }
                }
                // Delete / Backspace, or Y on a controller (it arrives as P).
                if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) || is_key_pressed(KeyCode::P) {
                    match t {
                        Target::Incoming(id, _) => self.acts.push(DAct::Decline(id)),
                        Target::Outgoing(id) => self.acts.push(DAct::Cancel(id)),
                        _ => {}
                    }
                }
            }
        }
        if i == 1 && n > 0 && self.sel[1] + 8 >= n {
            ctx.online.ranking_more(self.rank_friends, ctx.account.token());
        }
        None
    }

    /// Per frame: animation, the clicks of the last draw, data the open tab needs.
    pub fn update(&mut self, ctx: &mut Ctx, song: Option<(String, usize)>) {
        // A hidden ADD FRIEND field must not keep the keyboard (Enter would still send it).
        if (!self.open || self.tab != 2) && ctx.ui.focus == ui::id(ADD) {
            ctx.ui.focus = 0;
        }
        self.t = (self.t + ctx.dt / 0.2 * if self.open { 1.0 } else { -1.0 }).clamp(0.0, 1.0);
        OPEN.store(self.open, std::sync::atomic::Ordering::Relaxed);
        TAB.store(self.tab, std::sync::atomic::Ordering::Relaxed);
        let token = ctx.account.token().cloned();
        for a in std::mem::take(&mut self.acts) {
            match a {
                DAct::Toggle => {
                    self.open = !self.open;
                    ctx.play(Sfx::UiToggle);
                }
                DAct::Tab(t) => {
                    self.tab = t;
                    ctx.play(Sfx::UiToggle);
                }
                DAct::Scope(f) => {
                    if self.tab == 0 {
                        self.song_friends = f;
                    } else {
                        self.rank_friends = f;
                        self.scroll[1] = 0.0;
                        self.sel[1] = 0;
                    }
                    ctx.play(Sfx::UiToggle);
                }
                DAct::Accept(id) => {
                    ctx.online.social.accept(&id, token.as_ref());
                    ctx.play(Sfx::UiSelect);
                }
                DAct::Decline(id) => {
                    ctx.online.social.decline(&id, token.as_ref());
                    ctx.play(Sfx::UiBack);
                }
                DAct::Cancel(id) => {
                    ctx.online.social.cancel(&id, token.as_ref());
                    ctx.play(Sfx::UiBack);
                }
                DAct::Profile(name) => self.profile = Some(name),
                DAct::Add => {
                    let target = self.add_text.trim().to_string();
                    if target.chars().count() < 2 {
                        ctx.online.toast(t!("menus.select.drawer.toast_add_hint"), false);
                    } else {
                        ctx.online.social.add(&target, token.as_ref());
                    }
                }
                DAct::Login => self.login_req = true,
                DAct::Retry => {
                    if ctx.account.status == Status::Offline {
                        ctx.account.start_check();
                    }
                    match self.tab {
                        0 => {
                            if let Some(k) = self.board_key.clone() {
                                ctx.online.invalidate_boards(&k.song);
                            }
                        }
                        1 => ctx.online.ranking_retry(self.rank_friends),
                        _ => ctx.online.social.reload(token.as_ref()),
                    }
                }
            }
        }
        if std::mem::take(&mut ctx.online.social.added) {
            self.add_text.clear();
            ctx.ui.focus = 0;
        }
        let online = ctx.account.status == Status::Online;
        // SONG board follows the selection (300 ms debounce).
        // ULTRA has no online board (yet).
        let want = song.filter(|(_, d)| *d < 4).map(|(id, d)| BoardKey { song: id, diff: diff_key(Difficulty::from_index(d)).to_string(), friends: self.song_friends });
        if want != self.board_key {
            self.board_key = want;
            self.board_t = 0.0;
        } else {
            self.board_t += ctx.dt;
        }
        if !online || self.k() <= 0.0 {
            // Friends data is cheap and drives the handle badge: keep it loaded anyway.
            if online {
                ctx.online.social.ensure(token.as_ref());
            }
            return;
        }
        match self.tab {
            0 => {
                if let (Some(k), true) = (self.board_key.clone(), self.board_t >= 0.3) {
                    ctx.online.board(&k, ctx.time as f64, token.as_ref());
                }
            }
            1 => {
                ctx.online.ranking(self.rank_friends, ctx.time as f64, token.as_ref());
            }
            _ => {}
        }
        ctx.online.social.ensure(token.as_ref());
    }

    /// The FRIENDS screen with a profile open, if one was picked.
    pub fn take_scene(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let name = self.profile.take()?;
        ctx.play(Sfx::UiSelect);
        Some(Box::new(crate::scenes::friends::Friends::with_profile(ctx, &name)))
    }

    // ------------------------------------------------------------ drawing

    pub fn draw(&mut self, ctx: &mut Ctx, song: Option<(SongEntry, usize)>) {
        let acc = ctx.stage.accent;
        let k = self.k();
        self.draw_handle(ctx);
        if k <= 0.001 {
            return;
        }
        let p = self.panel(&ctx.gfx);
        {

            // 0.4.1: a flat near-black panel with a solid line in the song's colour.
            draw_rectangle(p.x - 10.0, p.y + 12.0, p.w + 40.0, p.h, alpha(BLACK, 0.35 * k));
            draw_rectangle(p.x, p.y, p.w + 30.0, p.h, alpha(Color::new(0.06, 0.055, 0.09, 1.0), 0.97));
            draw_rectangle(p.x, p.y, 3.0, p.h, alpha(acc, 0.9));
            draw::hatch(Rect::new(p.x + 20.0, p.y + 20.0, p.w - 40.0, 70.0), 10.0, 1.0, alpha(WHITE, 0.03));
        }
        // Tabs.
        let tw = (p.w - 56.0) / 3.0;
        for i in 0..3 {
            let label = tab_name(i);
            let r = Rect::new(p.x + 24.0 + i as f32 * tw, p.y + 22.0, tw - 8.0, 44.0);
            let over = r.contains(ctx.ui.mouse);
            if over {
                ctx.ui.hot = ui::id(&format!("dtab{i}"));
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    self.acts.push(DAct::Tab(i));
                }
            }
            let g = &ctx.gfx;
            if i == self.tab {
                draw::skew(r, 10.0, acc);
            } else {
                draw::skew_line(r, 10.0, 1.2, alpha(mix(LINE, acc, if over { 0.9 } else { 0.35 }), 1.0));
            }
            let ink = if i == self.tab { WHITE } else { TEXT_DIM };
            let ts = (16.0 * (r.w - 46.0) / draw::measure(g, F::UiBold, label, 16.0, 0.14)).min(16.0);
            let lw = draw::measure(g, F::UiBold, label, ts, 0.14);
            let icon = [crate::icons::Icon::Board, crate::icons::Icon::Trophy, crate::icons::Icon::Friends][i];
            let x0 = r.x + (r.w - lw - 30.0) / 2.0 + 4.0;
            crate::icons::draw(icon, vec2(x0 + 10.0, r.y + r.h / 2.0), 22.0, ink);
            draw::text_t(g, F::UiBold, label, x0 + 28.0, r.y + r.h / 2.0, ts, 0.14, ink, Align::Left);
            // Pending requests on the FRIENDS tab.
            let n = ctx.online.social.incoming_count();
            if i == 2 && n > 0 {
                let c = vec2(r.x + r.w - 8.0, r.y + 4.0);
                draw::disc(c, 11.0, CORAL, 20);
                draw::text_t(g, F::UiBold, &n.to_string(), c.x, c.y, 12.0, 0.0, WHITE, Align::Center);
            }
        }
        let body = Rect::new(p.x + 24.0, p.y + 86.0, p.w - 48.0, p.h - 106.0);
        self.targets.clear();
        let online = ctx.account.status == Status::Online;
        if !online {
            let (head, sub) = match ctx.account.status {
                Status::Offline => (t!("menus.select.drawer.offline"), t!("menus.select.drawer.offline_sub")),
                _ => (t!("menus.select.drawer.logged_out"), t!("menus.select.drawer.logged_out_sub")),
            };
            let g = &ctx.gfx;
            let head = draw::fit(g, F::Light, head, 36.0, 0.0, body.w - 8.0);
            draw::text_t(g, F::Light, &head, body.x + 4.0, body.y + 40.0, 36.0, 0.0, WHITE, Align::Left);
            let sub = draw::fit(g, F::UiSemi, sub, 16.0, 0.02, body.w - 8.0);
            draw::text_t(g, F::UiSemi, &sub, body.x + 4.0, body.y + 76.0, 16.0, 0.02, TEXT_DIM, Align::Left);
            if ctx.account.status == Status::Offline {
                if ctx.ui.button(&ctx.gfx, "dr_reconnect", Rect::new(body.x, body.y + 110.0, 280.0, 52.0), if ctx.account.checking() { t!("menus.checking") } else { t!("menus.reconnect") }, true) {
                    self.acts.push(DAct::Retry);
                }
            } else if ctx.ui.button(&ctx.gfx, "dr_login", Rect::new(body.x, body.y + 110.0, 280.0, 52.0), t!("menus.log_in"), true) {
                self.acts.push(DAct::Login);
            }
            return;
        }
        match self.tab {
            0 => self.draw_song(ctx, body, song),
            1 => self.draw_rankings(ctx, body),
            _ => self.draw_friends(ctx, body),
        }
    }

    fn draw_handle(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let r = self.handle(&ctx.gfx);
        let over = r.contains(ctx.ui.mouse);
        if over {
            ctx.ui.hot = ui::id("drawer_handle");
            if ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.acts.push(DAct::Toggle);
            }
        }
        let g = &ctx.gfx;
        let pulse_age = ctx.time as f64 - ctx.online.social.pulse_at;
        let pulse = if pulse_age < 3.0 { (1.0 - pulse_age as f32 / 3.0) * (0.5 + 0.5 * (ctx.time * 9.0).sin()) } else { 0.0 };
        if pulse > 0.0 {
            g.additive(true);
            draw::glow_ellipse_raw(g, r.center(), 60.0, 130.0, alpha(acc, 0.5 * pulse));
            g.additive(false);
        }
        // Slim cut-corner tab.
        let pts = [vec2(r.x + r.w, r.y), vec2(r.x + 10.0, r.y), vec2(r.x, r.y + 14.0), vec2(r.x, r.y + r.h - 14.0), vec2(r.x + 10.0, r.y + r.h), vec2(r.x + r.w, r.y + r.h)];
        draw::poly(&pts, alpha(mix(crate::scenes::shell::PLATE, acc, if over { 0.35 } else { 0.12 }), 0.96));
        draw::outline(&pts, 1.5, alpha(mix(LINE, acc, if over || self.open { 1.0 } else { 0.6 }), 1.0), false);
        // Icons: board + friends, and an arrow pointing where it slides.
        let cx = r.x + r.w / 2.0 + 1.0;
        let ink = if over { WHITE } else { TEXT };
        crate::icons::draw(crate::icons::Icon::Board, vec2(cx, r.y + 24.0), 24.0, ink);
        let arrow = if self.open { crate::icons::Icon::Right } else { crate::icons::Icon::Left };
        crate::icons::draw(arrow, vec2(cx, r.y + r.h - 22.0), 20.0, alpha(acc, 0.95));
        draw::text_rot(g, F::UiBold, t!("menus.select.drawer.handle"), cx + 5.0, r.y + r.h / 2.0 + 4.0, 11.0, -std::f32::consts::FRAC_PI_2, alpha(TEXT_DIM, 0.95));
        // Pending friend requests.
        let n = ctx.online.social.incoming_count();
        if n > 0 && !self.open {
            let c = vec2(r.x + 4.0, r.y + 2.0);
            draw::disc(c, 12.0, CORAL, 20);
            draw::text_t(g, F::UiBold, &n.min(99).to_string(), c.x, c.y, 13.0, 0.0, WHITE, Align::Center);
        }
    }

    /// Clamp / follow the keyboard selection, return the scroll offset for this tab.
    fn follow(&mut self, view_h: f32) -> f32 {
        let i = self.tab;
        if let Some(&(_, y)) = self.targets.get(self.sel[i]) {
            if y - self.scroll[i] > view_h - ROW {
                self.scroll[i] = y - view_h + ROW;
            }
            if y < self.scroll[i] {
                self.scroll[i] = y;
            }
        }
        self.scroll[i] = self.scroll[i].clamp(0.0, (self.content[i] - view_h).max(0.0));
        self.scroll[i]
    }

    fn scope_chips(&mut self, ctx: &mut Ctx, r: Rect, friends: bool, key: &str) {
        let acc = ctx.stage.accent;
        let w = (r.w - 10.0) / 2.0;
        for (i, label) in [t!("menus.select.drawer.global"), t!("menus.select.drawer.tab_friends")].iter().enumerate() {
            let on = (i == 1) == friends;
            if ctx.ui.chip(&ctx.gfx, &format!("{key}{i}"), Rect::new(r.x + i as f32 * (w + 10.0), r.y, w, 36.0), label, on, acc) && !on {
                self.acts.push(DAct::Scope(i == 1));
            }
        }
    }

    fn message(ctx: &Ctx, body: Rect, y: f32, m: &str) {
        let g = &ctx.gfx;
        // Up to two lines (longer languages wrap rather than cut).
        let lines = crate::ui::wrap_text(g, F::UiBold, m, 15.0, 0.12, body.w - 8.0);
        for (i, l) in lines.iter().take(2).enumerate() {
            let t = if i == 1 && lines.len() > 2 { draw::fit(g, F::UiBold, &format!("{l} {}", lines[2..].join(" ")), 15.0, 0.12, body.w - 8.0) } else { l.clone() };
            draw::text_t(g, F::UiBold, &t, body.x + 4.0, y + i as f32 * 20.0, 15.0, 0.12, TEXT_DIM, Align::Left);
        }
    }

    fn skeleton(ctx: &Ctx, body: Rect, y: f32, n: usize) {
        let pulse = 0.5 + 0.5 * (ctx.time * 3.0).sin();
        for i in 0..n {
            let ry = y + i as f32 * ROW;
            draw::chamfer(Rect::new(body.x, ry + 8.0, 30.0, 30.0), 5.0, alpha(BG2, 0.5 + 0.2 * pulse));
            draw_rectangle(body.x + 44.0, ry + 17.0, body.w * (0.35 + 0.1 * ((i * 7) % 3) as f32), 12.0, alpha(BG2, 0.55 + 0.15 * pulse));
            draw_rectangle(body.x + body.w - 90.0, ry + 17.0, 86.0, 12.0, alpha(BG2, 0.45));
        }
    }

    fn retry(&mut self, ctx: &mut Ctx, body: Rect, y: f32, why: &str) {
        Self::message(ctx, body, y, why);
        if ctx.ui.button(&ctx.gfx, "dr_retry", Rect::new(body.x, y + 24.0, 200.0, 48.0), t!("menus.retry"), true) {
            self.acts.push(DAct::Retry);
        }
    }

    /// Avatar square (image or initial).
    fn avatar(ctx: &mut Ctx, image: &Option<String>, name: &str, x: f32, y: f32, s: f32) {
        let acc = ctx.stage.accent;
        let tex = image.as_deref().and_then(|u| ctx.online.images.get(u));
        let g = &ctx.gfx;
        match tex {
            Some(t) => draw_texture_ex(&t, x, y, WHITE, DrawTextureParams { dest_size: Some(vec2(s, s)), ..Default::default() }),
            None => {
                draw::chamfer(Rect::new(x, y, s, s), s * 0.18, mix(BG2, acc, 0.35));
                let init: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                draw::text_t(g, F::HeroB, &init, x + s / 2.0, y + s / 2.0, s * 0.5, 0.0, WHITE, Align::Center);
            }
        }
    }

    /// Row highlight for hover / keyboard focus; returns (hovered, clicked).
    fn row(&mut self, ctx: &mut Ctx, r: Rect, idx: usize, key: &str) -> (bool, bool) {
        let acc = ctx.stage.accent;
        let over = r.contains(ctx.ui.mouse);
        let mut clicked = false;
        if over {
            ctx.ui.hot = ui::id(key);
            if ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                clicked = true;
                self.sel[self.tab] = idx;
            }
        }
        let focused = self.sel[self.tab] == idx;
        if over || focused {
            draw::chamfer(r, 6.0, alpha(acc, if focused { 0.2 } else { 0.12 }));
        }
        if focused {
            draw::chamfer_line(r, 6.0, 1.2, alpha(WHITE, 0.55));
        }
        (over, clicked)
    }

    // ------------------------------------------------------------ SONG

    fn draw_song(&mut self, ctx: &mut Ctx, body: Rect, song: Option<(SongEntry, usize)>) {
        let acc = ctx.stage.accent;
        let sf = self.song_friends;
        self.scope_chips(ctx, Rect::new(body.x, body.y, body.w, 36.0), sf, "dsong");
        let y0 = body.y + 66.0;
        let Some((e, d)) = song else {
            return Self::message(ctx, body, y0 + 10.0, t!("menus.select.drawer.pick_online_song"));
        };
        let report_w = (draw::measure(&ctx.gfx, F::UiBold, t!("menus.report"), 30.0 * 0.42, 0.08) + 24.0).max(104.0);
        {
            let g = &ctx.gfx;
            let head = draw::fit(g, F::UiBold, &format!("{}  ·  {}", crate::i18n::upper(&e.meta.title), Difficulty::from_index(d).name()), 14.0, 0.2, body.w - report_w - 16.0);
            draw::text_t(g, F::UiBold, &head, body.x + 2.0, y0, 14.0, 0.2, TEXT_DIM, Align::Left);
        }
        if self.report_label.is_some() && ctx.ui.chip(&ctx.gfx, "dr_report", Rect::new(body.x + body.w - report_w, y0 - 15.0, report_w, 30.0), t!("menus.report"), false, CORAL) {
            self.report_req = true;
        }
        let list_y = y0 + 22.0;
        let me_h = 50.0;
        let Some(key) = self.board_key.clone() else { return };
        let (data, refreshing) = match ctx.online.board_cached(&key) {
            Some(slot) => (slot.data.clone(), slot.loading()),
            None => (None, true),
        };
        let board = match data {
            None => return Self::skeleton(ctx, body, list_y, 10),
            Some(Err(e)) => return self.retry(ctx, body, list_y + 20.0, &e.message().to_uppercase()),
            Some(Ok(b)) => b,
        };
        if refreshing {
            draw::diamond(vec2(body.x + body.w - 6.0, y0), 3.0 + 2.0 * (ctx.time * 6.0).sin().abs(), acc);
        }
        if board.total > 0 {
            draw::text_t(&ctx.gfx, F::Ui, &tn!("menus.select.drawer.n_players", board.total, count = thousands(board.total)), body.x + body.w - 18.0, y0, 13.0, 0.04, TEXT_FAINT, Align::Right);
        }
        if board.entries.is_empty() {
            Self::message(ctx, body, list_y + 20.0, if sf { t!("menus.select.drawer.no_friend_scores") } else { t!("menus.select.drawer.no_scores") });
        }
        let me = ctx.account.user.as_ref().map(|u| u.username.clone()).unwrap_or_default();
        let view_h = body.y + body.h - me_h - 14.0 - list_y;
        let rows: Vec<_> = board.entries.iter().take(10).cloned().collect();
        for (i, en) in rows.iter().enumerate() {
            self.targets.push((Target::Player(en.user.username.clone()), i as f32 * ROW));
        }
        self.content[0] = rows.len() as f32 * ROW;
        let scroll = self.follow(view_h);
        for (i, en) in rows.iter().enumerate() {
            let y = list_y + i as f32 * ROW - scroll;
            if y < list_y - 4.0 || y + ROW > list_y + view_h + 4.0 {
                continue;
            }
            let r = Rect::new(body.x - 6.0, y, body.w + 12.0, ROW - 4.0);
            let (_, clicked) = self.row(ctx, r, i, &format!("dsr{i}"));
            if clicked {
                self.acts.push(DAct::Profile(en.user.username.clone()));
            }
            let mine = !me.is_empty() && en.user.username == me;
            let cy = y + (ROW - 4.0) / 2.0;
            if mine {
                draw_rectangle(r.x + 2.0, r.y + 3.0, 4.0, r.h - 6.0, acc);
            }
            let rc = match en.rank {
                1 => AMBER,
                2 => hex(0xd8dcf0),
                3 => hex(0xe0a070),
                _ => TEXT_DIM,
            };
            draw::text_t(&ctx.gfx, F::Mono, &en.rank.to_string(), body.x + 24.0, cy, 16.0, 0.0, rc, Align::Right);
            Self::avatar(ctx, &en.user.image, &en.user.username, body.x + 34.0, cy - 14.0, 28.0);
            let g = &ctx.gfx;
            let name = draw::fit(g, F::UiSemi, &en.user.username, 16.0, 0.0, body.w - 230.0);
            draw::text_t(g, F::UiSemi, &name, body.x + 72.0, cy, 16.0, 0.0, if mine { WHITE } else { TEXT }, Align::Left);
            draw::text_t(g, F::Mono, &thousands(en.score), body.x + body.w - 50.0, cy, 16.0, 0.0, WHITE, Align::Right);
            draw::grade(g, &en.grade, vec2(body.x + body.w - 22.0, cy), 16.0 * 0.78, 1.0);
            if en.full_combo {
                draw::diamond(vec2(body.x + body.w - 4.0, cy), 3.5, MINT);
            }
        }
        // You, pinned.
        let g = &ctx.gfx;
        let yr = Rect::new(body.x - 6.0, body.y + body.h - me_h, body.w + 12.0, me_h);
        draw::chamfer(yr, 8.0, alpha(mix(BG1, acc, 0.2), 0.95));
        draw::text_t(g, F::UiBold, t!("menus.select.drawer.you"), yr.x + 16.0, yr.y + yr.h / 2.0, 14.0, 0.3, acc, Align::Left);
        let line = match &board.me {
            Some(m) => format!("#{}   ·   {}", thousands(m.rank), thousands(m.score)),
            None => t!("menus.not_ranked_yet").to_string(),
        };
        draw::text_t(g, F::Mono, &line, yr.x + yr.w - 16.0, yr.y + yr.h / 2.0, 16.0, 0.0, TEXT, Align::Right);
    }

    // ------------------------------------------------------------ RANKINGS

    fn draw_rankings(&mut self, ctx: &mut Ctx, body: Rect) {
        let acc = ctx.stage.accent;
        let rf = self.rank_friends;
        self.scope_chips(ctx, Rect::new(body.x, body.y, body.w, 36.0), rf, "drank");
        let y0 = body.y + 66.0;
        {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, t!("menus.select.drawer.players_total"), body.x + 2.0, y0, 14.0, 0.2, TEXT_DIM, Align::Left);
            draw::text_t(g, F::UiBold, "S", body.x + body.w - 18.0, y0, 13.0, 0.2, TEXT_FAINT, Align::Center);
        }
        let list_y = y0 + 22.0;
        let me_h = 54.0;
        let slot = &ctx.online.rankings[rf as usize];
        if !slot.loaded {
            if let Some(e) = slot.err.clone() {
                return self.retry(ctx, body, list_y + 20.0, &e.message().to_uppercase());
            }
            return Self::skeleton(ctx, body, list_y, 10);
        }
        let players = slot.players.clone();
        let me_row = slot.me.clone();
        let total = slot.total;
        let more = slot.loading();
        let me = ctx.account.user.as_ref().map(|u| u.username.clone()).unwrap_or_default();
        if players.is_empty() {
            Self::message(ctx, body, list_y + 20.0, if rf { t!("menus.select.drawer.add_friends_rank") } else { t!("menus.select.drawer.no_ranked") });
        }
        let view_h = body.y + body.h - me_h - 14.0 - list_y;
        for (i, p) in players.iter().enumerate() {
            self.targets.push((Target::Player(p.user.username.clone()), i as f32 * ROW));
        }
        self.content[1] = players.len() as f32 * ROW + if (players.len() as u64) < total { ROW } else { 0.0 };
        let scroll = self.follow(view_h);
        // Paging: near the end of what's loaded, ask for the next page.
        if scroll + view_h > self.content[1] - ROW * 4.0 && (players.len() as u64) < total {
            ctx.online.ranking_more(rf, ctx.account.token());
        }
        let mut me_visible = false;
        for (i, p) in players.iter().enumerate() {
            let y = list_y + i as f32 * ROW - scroll;
            if y < list_y - 4.0 || y + ROW > list_y + view_h + 4.0 {
                continue;
            }
            let mine = !me.is_empty() && p.user.username == me;
            me_visible |= mine;
            let r = Rect::new(body.x - 6.0, y, body.w + 12.0, ROW - 4.0);
            let (_, clicked) = self.row(ctx, r, i, &format!("drk{i}"));
            if clicked {
                self.acts.push(DAct::Profile(p.user.username.clone()));
            }
            self.rank_row(ctx, body, y, p, mine);
        }
        if more && (players.len() as u64) < total {
            let y = list_y + players.len() as f32 * ROW - scroll;
            if y < list_y + view_h {
                Self::skeleton(ctx, body, y, 1);
            }
        }
        // You, pinned when not in view.
        let yr = Rect::new(body.x - 6.0, body.y + body.h - me_h, body.w + 12.0, me_h);
        let g = &ctx.gfx;
        draw::chamfer(yr, 8.0, alpha(mix(BG1, acc, 0.2), 0.95));
        match me_row {
            Some(p) if !me_visible => self.rank_row(ctx, Rect::new(body.x, 0.0, body.w, 0.0), yr.y + 4.0, &p, true),
            Some(_) => {
                draw::text_t(g, F::UiBold, t!("menus.select.drawer.in_view"), yr.x + 16.0, yr.y + yr.h / 2.0, 13.0, 0.24, TEXT_DIM, Align::Left);
            }
            None => {
                draw::text_t(g, F::UiBold, t!("menus.select.drawer.you"), yr.x + 16.0, yr.y + yr.h / 2.0, 14.0, 0.3, acc, Align::Left);
                let you_w = draw::measure(g, F::UiBold, t!("menus.select.drawer.you"), 14.0, 0.3);
                let line = draw::fit(g, F::UiBold, t!("menus.select.drawer.not_ranked_clear"), 13.0, 0.16, yr.w - you_w - 56.0);
                draw::text_t(g, F::UiBold, &line, yr.x + yr.w - 16.0, yr.y + yr.h / 2.0, 13.0, 0.16, TEXT_DIM, Align::Right);
            }
        }
    }

    fn rank_row(&self, ctx: &mut Ctx, body: Rect, y: f32, p: &crate::online::types::RankedPlayer, mine: bool) {
        let acc = ctx.stage.accent;
        let cy = y + (ROW - 4.0) / 2.0;
        let rc = match p.rank {
            1 => AMBER,
            2 => hex(0xd8dcf0),
            3 => hex(0xe0a070),
            _ => TEXT_DIM,
        };
        if mine {
            draw_rectangle(body.x - 4.0, y + 3.0, 4.0, ROW - 10.0, acc);
        }
        draw::text_t(&ctx.gfx, F::Mono, &thousands(p.rank), body.x + 40.0, cy, 15.0, 0.0, rc, Align::Right);
        Self::avatar(ctx, &p.user.image, &p.user.username, body.x + 50.0, cy - 15.0, 30.0);
        let g = &ctx.gfx;
        let shown = p.user.display_name.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| p.user.username.clone());
        let name_w = body.w - 290.0;
        let name = draw::fit(g, F::UiBold, &shown, 16.0, 0.0, name_w);
        draw::text_t(g, F::UiBold, &name, body.x + 90.0, cy - 8.0, 16.0, 0.0, if mine { WHITE } else { TEXT }, Align::Left);
        let at = draw::fit(g, F::Ui, &format!("@{}", p.user.username), 13.0, 0.0, name_w);
        draw::text_t(g, F::Ui, &at, body.x + 90.0, cy + 11.0, 13.0, 0.0, TEXT_DIM, Align::Left);
        draw::text_t(g, F::Mono, &thousands(p.total_score), body.x + body.w - 44.0, cy, 16.0, 0.0, WHITE, Align::Right);
        draw::text_t(g, F::HeroB, &p.s_ranks.to_string(), body.x + body.w - 18.0, cy, 15.0, 0.0, AMBER, Align::Center);
    }

    // ------------------------------------------------------------ FRIENDS

    fn draw_friends(&mut self, ctx: &mut Ctx, body: Rect) {
        let acc = ctx.stage.accent;
        // Add friend.
        let busy = ctx.online.social.adding();
        let add_w = (draw::measure(&ctx.gfx, F::UiBold, t!("menus.select.drawer.add"), 46.0 * 0.4, 0.14) + 40.0).max(100.0);
        let fr = Rect::new(body.x, body.y, body.w - add_w - 10.0, 46.0);
        let add_focus = ctx.ui.focus == ui::id(ADD);
        if self.sel[2] == 0 && !add_focus {
            draw::chamfer_line(Rect::new(fr.x - 5.0, fr.y - 5.0, fr.w + 10.0, fr.h + 10.0), 8.0, 1.2, alpha(WHITE, 0.55));
        }
        ctx.ui.text_field_ex(&ctx.gfx, ADD, fr, "", &mut self.add_text, &FieldOpts { max_chars: 40, placeholder: t!("menus.select.drawer.add_placeholder"), enabled: !busy, scene_keys: true, ..FieldOpts::default() });
        if ctx.ui.button_ex(&ctx.gfx, "dr_add", Rect::new(body.x + body.w - add_w, body.y, add_w, 46.0), if busy { "…" } else { t!("menus.select.drawer.add") }, true, !busy) {
            self.acts.push(DAct::Add);
        }
        self.targets.push((Target::AddField, 0.0));
        let list_y = body.y + 66.0;
        let social = &ctx.online.social;
        let Some(data) = social.friends.clone() else {
            if let Some(e) = social.friends_err.clone() {
                return self.retry(ctx, body, list_y + 20.0, &e.message().to_uppercase());
            }
            return Self::skeleton(ctx, body, list_y, 8);
        };
        let feed = social.feed.clone().unwrap_or_default();
        let feed_loading = social.feed.is_none() && social.feed_loading();
        let view_h = body.y + body.h - list_y;
        // Layout (content y) first, so keyboard focus can scroll.
        enum Item {
            Head(String, Color),
            Incoming(crate::online::types::Incoming),
            Outgoing(crate::online::types::Outgoing),
            Friend(crate::online::types::Friend),
            Feed(crate::online::types::FeedItem),
            Note(String),
        }
        let mut items: Vec<(Item, f32)> = Vec::new();
        let mut y = 0.0;
        fn put<T>(items: &mut Vec<(T, f32)>, y: &mut f32, it: T, h: f32) {
            items.push((it, *y));
            *y += h;
        }
        macro_rules! push {
            ($it:expr, $h:expr, $items:expr) => {
                put($items, &mut y, $it, $h)
            };
        }
        if !data.incoming.is_empty() || !data.outgoing.is_empty() {
            push!(Item::Head(format!("{}  {}", t!("menus.select.drawer.requests"), data.incoming.len() + data.outgoing.len()), AMBER), 30.0, &mut items);
            for r in &data.incoming {
                push!(Item::Incoming(r.clone()), ROW + 6.0, &mut items);
            }
            for r in &data.outgoing {
                push!(Item::Outgoing(r.clone()), ROW, &mut items);
            }
            y += 10.0;
        }
        let online_n = data.friends.iter().filter(|f| f.online).count();
        push!(Item::Head(format!("{}  {}  ·  {}", t!("menus.select.drawer.tab_friends"), data.friends.len(), t!("menus.title.online", n = online_n)), acc), 30.0, &mut items);
        let mut friends = data.friends.clone();
        friends.sort_by_key(|f| (!f.online, f.username.to_lowercase()));
        if friends.is_empty() {
            push!(Item::Note(t!("menus.select.drawer.no_friends").into()), 34.0, &mut items);
        }
        for f in friends {
            push!(Item::Friend(f), ROW, &mut items);
        }
        y += 10.0;
        push!(Item::Head(t!("menus.select.drawer.latest").into(), acc), 30.0, &mut items);
        if feed.is_empty() {
            push!(Item::Note(if feed_loading { t!("menus.loading").into() } else { t!("menus.select.drawer.feed_empty").into() }), 34.0, &mut items);
        }
        for it in feed.into_iter().take(12) {
            push!(Item::Feed(it), ROW + 8.0, &mut items);
        }
        self.content[2] = y;
        for (it, iy) in &items {
            match it {
                Item::Incoming(r) => self.targets.push((Target::Incoming(r.id.clone(), r.from.username.clone()), *iy)),
                Item::Outgoing(r) => self.targets.push((Target::Outgoing(r.id.clone()), *iy)),
                Item::Friend(f) => self.targets.push((Target::Player(f.username.clone()), *iy)),
                Item::Feed(f) => self.targets.push((Target::Player(f.user.username.clone()), *iy)),
                _ => {}
            }
        }
        self.sel[2] = self.sel[2].min(self.targets.len().saturating_sub(1));
        let scroll = self.follow(view_h);
        let mut ti = 0; // target index (0 is the add field)
        for (it, iy) in items {
            let y = list_y + iy - scroll;
            let visible = y > list_y - 8.0 && y + ROW < list_y + view_h + 8.0;
            let is_target = !matches!(it, Item::Head(..) | Item::Note(_));
            if is_target {
                ti += 1;
            }
            if !visible {
                continue;
            }
            match it {
                Item::Head(t, c) => ui::header(&ctx.gfx, body.x, y + 12.0, body.w, &t, c),
                Item::Note(t) => {
                    let g = &ctx.gfx;
                    let t = draw::fit(g, F::UiSemi, &t, 15.0, 0.02, body.w);
                    draw::text_t(g, F::UiSemi, &t, body.x + 2.0, y + 14.0, 15.0, 0.02, TEXT_DIM, Align::Left);
                }
                Item::Incoming(r) => {
                    let row = Rect::new(body.x - 6.0, y, body.w + 12.0, ROW);
                    self.row(ctx, row, ti, &format!("din{}", r.id));
                    let cy = y + ROW / 2.0;
                    Self::avatar(ctx, &r.from.image, &r.from.username, body.x, cy - 16.0, 32.0);
                    let g = &ctx.gfx;
                    let n = draw::fit(g, F::UiBold, &format!("@{}", r.from.username), 16.0, 0.0, body.w - 210.0);
                    draw::text_t(g, F::UiBold, &n, body.x + 44.0, cy - 8.0, 16.0, 0.0, WHITE, Align::Left);
                    let wants = draw::fit(g, F::Ui, &format!("{} · {}", t!("menus.select.drawer.wants_friends"), ago(&r.created_at, now_unix())), 13.0, 0.0, body.w - 210.0);
                    draw::text_t(g, F::Ui, &wants, body.x + 44.0, cy + 11.0, 13.0, 0.0, TEXT_DIM, Align::Left);
                    let aw = (draw::measure(g, F::UiBold, t!("menus.select.drawer.accept"), 34.0 * 0.42, 0.08) + 20.0).max(84.0);
                    if ctx.ui.chip(&ctx.gfx, &format!("dacc{}", r.id), Rect::new(body.x + body.w - 66.0 - aw, cy - 17.0, aw, 34.0), t!("menus.select.drawer.accept"), false, MINT) {
                        self.acts.push(DAct::Accept(r.id.clone()));
                    }
                    if super::glyph_chip(ctx, &format!("ddec{}", r.id), Rect::new(body.x + body.w - 58.0, cy - 17.0, 58.0, 34.0), "", super::Glyph::Cross, false, CORAL) {
                        self.acts.push(DAct::Decline(r.id.clone()));
                    }
                }
                Item::Outgoing(r) => {
                    let row = Rect::new(body.x - 6.0, y, body.w + 12.0, ROW - 4.0);
                    self.row(ctx, row, ti, &format!("dout{}", r.id));
                    let cy = y + (ROW - 4.0) / 2.0;
                    Self::avatar(ctx, &r.to.image, &r.to.username, body.x, cy - 14.0, 28.0);
                    let g = &ctx.gfx;
                    let cw = (draw::measure(g, F::UiBold, t!("menus.cancel"), 32.0 * 0.42, 0.08) + 20.0).max(90.0);
                    let n = draw::fit(g, F::UiSemi, &format!("@{}  ·  {}", r.to.username, t!("menus.select.drawer.request_sent")), 15.0, 0.0, body.w - cw - 60.0);
                    draw::text_t(g, F::UiSemi, &n, body.x + 40.0, cy, 15.0, 0.0, TEXT_DIM, Align::Left);
                    if ctx.ui.chip(&ctx.gfx, &format!("dcan{}", r.id), Rect::new(body.x + body.w - cw, cy - 16.0, cw, 32.0), t!("menus.cancel"), false, TEXT_DIM) {
                        self.acts.push(DAct::Cancel(r.id.clone()));
                    }
                }
                Item::Friend(f) => {
                    let row = Rect::new(body.x - 6.0, y, body.w + 12.0, ROW - 4.0);
                    let (_, clicked) = self.row(ctx, row, ti, &format!("dfr{}", f.username));
                    if clicked {
                        self.acts.push(DAct::Profile(f.username.clone()));
                    }
                    let cy = y + (ROW - 4.0) / 2.0;
                    Self::avatar(ctx, &f.image, &f.username, body.x, cy - 15.0, 30.0);
                    let g = &ctx.gfx;
                    // Online dot.
                    let dot = vec2(body.x + 29.0, cy + 12.0);
                    draw::disc(dot, 6.0, hex(0x0b0819), 14);
                    draw::disc(dot, 4.2, if f.online { MINT } else { TEXT_FAINT }, 14);
                    let shown = f.display_name.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| f.username.clone());
                    let n = draw::fit(g, F::UiBold, &shown, 16.0, 0.0, body.w - 70.0);
                    draw::text_t(g, F::UiBold, &n, body.x + 44.0, cy - 8.0, 16.0, 0.0, if f.online { WHITE } else { TEXT }, Align::Left);
                    let sub = match &f.last_played {
                        Some(l) => format!("@{} · {} · {}", f.username, t!("menus.select.drawer.played", song = l.song.title), ago(&l.at, now_unix())),
                        None => format!("@{}", f.username),
                    };
                    let sub = draw::fit(g, F::Ui, &sub, 13.0, 0.0, body.w - 50.0);
                    draw::text_t(g, F::Ui, &sub, body.x + 44.0, cy + 11.0, 13.0, 0.0, TEXT_DIM, Align::Left);
                }
                Item::Feed(it) => {
                    let row = Rect::new(body.x - 6.0, y, body.w + 12.0, ROW + 4.0);
                    let (_, clicked) = self.row(ctx, row, ti, &format!("dfd{}{}", it.user.username, it.created_at));
                    if clicked {
                        self.acts.push(DAct::Profile(it.user.username.clone()));
                    }
                    let cy = y + (ROW + 4.0) / 2.0;
                    Self::avatar(ctx, &it.user.image, &it.user.username, body.x, cy - 15.0, 30.0);
                    let g = &ctx.gfx;
                    let line = match it.beat_me_by.filter(|b| *b > 0) {
                        Some(by) => t!("menus.select.drawer.feed_beat", name = it.user.username, song = it.song.title, by = thousands(by as u64)),
                        None => t!("menus.select.drawer.feed_scored", name = it.user.username, score = thousands(it.score), song = it.song.title),
                    };
                    let line = draw::fit(g, F::UiSemi, &line, 15.0, 0.0, body.w - 90.0);
                    let col = if it.beat_me_by.unwrap_or(0) > 0 { CORAL } else { TEXT };
                    draw::text_t(g, F::UiSemi, &line, body.x + 44.0, cy - 8.0, 15.0, 0.0, col, Align::Left);
                    let mut sub = format!("{} · {}", it.difficulty.to_uppercase(), ago(&it.created_at, now_unix()));
                    if it.full_combo {
                        sub += &format!(" · {}", t!("menus.full_combo"));
                    }
                    draw::text_t(g, F::Ui, &sub, body.x + 44.0, cy + 11.0, 13.0, 0.04, TEXT_DIM, Align::Left);
                    draw::grade(g, &it.grade, vec2(body.x + body.w - 20.0, cy), 24.0 * 0.72, 1.0);
                }
            }
        }
        let _ = RANK_PAGE;
    }
}
