//! FRIENDS: friend list + requests (left), what friends played (right), add by player name or
//! friend code with live search, and player profiles. Every request runs on a worker thread.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::online::api::{self, ApiError, Token};
use crate::online::net::{poll, spawn, Job};
use crate::online::types::{self, ago, now_unix, song_title, thousands, ProfileResponse, UserRef};
use crate::online::Status;
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar, FieldOpts};
use crate::util::*;
use macroquad::miniquad;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

#[derive(Clone, PartialEq)]
enum Click {
    Accept(String),
    Decline(String),
    Cancel(String),
    Open(String),
    Add,
    CopyCode,
    Retry,
    Login,
    Remove(String),
    ProfileClose,
    ProfileWeb(String),
    Report(String),
    EditOpen,
    EditSave,
    EditCancel,
}

struct Edit {
    display: String,
    bio: String,
    job: Option<Job<Result<(), ApiError>>>,
}

struct ProfileView {
    name: String,
    t: f32,
    data: Option<Result<ProfileResponse, ApiError>>,
    job: Option<Job<Result<ProfileResponse, ApiError>>>,
    edit: Option<Edit>,
}

pub struct Friends {
    t: f32,
    add_text: String,
    search: Vec<UserRef>,
    search_job: Option<Job<Result<Vec<UserRef>, ApiError>>>,
    search_seen: String,
    search_t: f32,
    searched: String,
    msg: Option<(String, Color, f32)>,
    profile: Option<ProfileView>,
    clicks: Vec<Click>,
    /// Reporting a player (from their profile).
    report: Option<super::report::ReportDialog>,
    scroll_l: f32,
    scroll_r: f32,
    back: bool,
    copied: f32,
    /// Esc already used this frame (closing the profile) — don't also leave the screen.
    esc_eaten: bool,
    /// An action from the profile is on its way: reload the profile once the store settles.
    profile_dirty: bool,
    /// Phones: FRIENDS (0) or ACTIVITY (1) when upright, and the scroll.
    m_tab: usize,
    m_scroll: super::mui::Scroll,
}

const ADD_KEY: &str = "friends_add";

fn looks_like_code(s: &str) -> bool {
    let s = s.trim();
    s.len() == 9 && s.as_bytes()[4] == b'-' && s.chars().enumerate().all(|(i, c)| i == 4 || c.is_ascii_alphanumeric())
}

impl Friends {
    pub fn new(ctx: &mut Ctx) -> Friends {
        let mut f = Friends {
            t: 0.0,
            add_text: String::new(),
            search: Vec::new(),
            search_job: None,
            search_seen: String::new(),
            search_t: 0.0,
            searched: String::new(),
            msg: None,
            profile: None,
            clicks: Vec::new(),
            report: None,
            scroll_l: 0.0,
            scroll_r: 0.0,
            back: false,
            copied: 0.0,
            esc_eaten: false,
            profile_dirty: false,
            m_tab: 0,
            m_scroll: Default::default(),
        };
        f.reload(ctx);
        f
    }

    /// Straight into a player's profile (from the song-select drawer).
    pub fn with_profile(ctx: &mut Ctx, name: &str) -> Friends {
        let mut f = Friends::new(ctx);
        f.open_profile(ctx, name);
        f
    }

    fn token(ctx: &Ctx) -> Option<Token> {
        ctx.account.token().cloned()
    }

    fn reload(&mut self, ctx: &mut Ctx) {
        let t = Self::token(ctx);
        ctx.online.social.reload(t.as_ref());
    }

    fn open_profile(&mut self, ctx: &Ctx, name: &str) {
        let t = Self::token(ctx);
        let n = name.to_string();
        self.profile = Some(ProfileView { name: name.to_string(), t: 0.0, data: None, job: Some(spawn(move || types::profile(&n, t.as_ref()))), edit: None });
    }

    fn reload_profile(&mut self, ctx: &Ctx) {
        if let Some(p) = &mut self.profile {
            let t = Self::token(ctx);
            let n = p.name.clone();
            p.job = Some(spawn(move || types::profile(&n, t.as_ref())));
        }
    }

    /// Bottom hints: in a profile, REPORT (not your own) and CLOSE; otherwise ADD / refresh / BACK.
    fn hints(&self, ctx: &Ctx, live: Option<(&'static str, &'static str)>) -> Vec<(&'static str, &'static str)> {
        if let Some(p) = &self.profile {
            let mut v = Vec::new();
            if p.edit.is_none() && !super::report::is_me(ctx, &p.name) {
                v.push((if crate::prompts::active() { "P" } else { "R" }, t!("menus.report")));
            }
            v.push(("ESC", t!("menus.close")));
            return v;
        }
        match ctx.account.status {
            Status::Online => {}
            Status::Offline => return vec![("ENTER", t!("menus.reconnect")), ("ESC", t!("menus.back"))],
            _ => return vec![("ENTER", t!("menus.log_in")), ("ESC", t!("menus.back"))],
        }
        let mut v = vec![("ENTER", t!("menus.select.drawer.add"))];
        if let Some(l) = live {
            v.push(l);
        }
        v.push(("ESC", t!("menus.back")));
        v
    }

    fn say(&mut self, m: impl Into<String>, c: Color) {
        self.msg = Some((m.into(), c, 5.0));
    }

    /// accept / decline / cancel / remove: through the shared store (optimistic, reconciled).
    fn act(&mut self, ctx: &mut Ctx, what: Click) {
        let t = Self::token(ctx);
        let s = &mut ctx.online.social;
        match what {
            Click::Accept(id) => s.accept(&id, t.as_ref()),
            Click::Decline(id) => s.decline(&id, t.as_ref()),
            Click::Cancel(id) => s.cancel(&id, t.as_ref()),
            Click::Remove(id) => {
                let name = self.profile.as_ref().map(|p| p.name.clone()).unwrap_or_default();
                s.remove(&id, &name, t.as_ref());
            }
            _ => return,
        }
        if self.profile.is_some() {
            self.profile_dirty = true;
        }
    }

}

impl Scene for Friends {
    fn mobile_ui(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "friends"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        self.esc_eaten = false;
        // The report dialog has the keyboard; dropped the update after it closes.
        if self.report.as_ref().is_some_and(|r| r.closed()) {
            self.report = None;
            self.esc_eaten = true;
        }
        if let Some(r) = &mut self.report {
            r.update(ctx);
            self.esc_eaten = true;
            return None;
        }
        self.copied = (self.copied - ctx.dt).max(0.0);
        super::title::ensure_menu_music(ctx);
        // Session came online after we opened (or reconnected): load now.
        if ctx.account.status == Status::Online {
            let t = Self::token(ctx);
            ctx.online.social.ensure(t.as_ref());
        }
        if std::mem::take(&mut ctx.online.social.added) {
            self.add_text.clear();
            self.search.clear();
            ctx.play(Sfx::UiSelect);
            self.profile_dirty = self.profile.is_some();
        }
        if self.profile_dirty && !ctx.online.social.busy() {
            self.profile_dirty = false;
            self.reload_profile(ctx);
        }
        if let Some((_, _, t)) = &mut self.msg {
            *t -= ctx.dt;
            if *t <= 0.0 {
                self.msg = None;
            }
        }
        if let Some(r) = poll(&mut self.search_job) {
            self.search = r.unwrap_or_default();
            let me = ctx.account.user.as_ref().map(|u| u.username.clone()).unwrap_or_default();
            self.search.retain(|p| p.username != me);
        }
        if let Some(p) = &mut self.profile {
            p.t += ctx.dt;
            if let Some(r) = poll(&mut p.job) {
                p.data = Some(r);
            }
            if let Some(e) = &mut p.edit {
                if let Some(r) = poll(&mut e.job) {
                    match r {
                        Ok(()) => {
                            p.edit = None;
                            self.msg = Some((t!("menus.friends.profile_saved").into(), MINT, 4.0));
                            self.reload_profile(ctx);
                        }
                        Err(err) => self.msg = Some((err.message().to_uppercase(), CORAL, 5.0)),
                    }
                }
            }
        }

        // Search as you type (player names; friend codes go straight to ADD).
        if self.add_text != self.search_seen {
            self.search_seen = self.add_text.clone();
            self.search_t = 0.0;
        } else {
            self.search_t += ctx.dt;
        }
        let q = self.search_seen.trim().to_string();
        if self.search_t >= 0.3 && q != self.searched && self.search_job.is_none() {
            self.searched = q.clone();
            if q.chars().count() >= 2 && !looks_like_code(&q) {
                let t = Self::token(ctx);
                self.search_job = Some(spawn(move || types::search_players(&q, t.as_ref())));
            } else {
                self.search.clear();
            }
        }

        // Not online: Enter does what the screen's one button does.
        if ctx.account.status != Status::Online && self.profile.is_none() && is_key_pressed(KeyCode::Enter) {
            self.clicks.push(if ctx.account.status == Status::Offline { Click::Retry } else { Click::Login });
        }
        // Clicks from the last draw.
        for c in std::mem::take(&mut self.clicks) {
            match c {
                Click::Add => {
                    let target = self.add_text.trim().to_string();
                    if target.chars().count() < 2 {
                        self.say(t!("menus.friends.type_name"), AMBER);
                    } else {
                        let t = Self::token(ctx);
                        ctx.online.social.add(&target, t.as_ref());
                    }
                }
                Click::CopyCode => {
                    if let Some(code) = ctx.account.user.as_ref().and_then(|u| u.friend_code.clone()) {
                        miniquad::window::clipboard_set(&code);
                        self.copied = 2.0;
                    }
                }
                Click::Login => {
                    ctx.play(Sfx::UiSelect);
                    ctx.settings.save();
                    return Some(Box::new(super::login::Login::new(ctx)));
                }
                Click::Retry => {
                    if ctx.account.status == Status::Offline {
                        ctx.account.start_check();
                    }
                    self.reload(ctx);
                }
                Click::Open(name) => {
                    ctx.ui.focus = 0;
                    self.open_profile(ctx, &name);
                }
                Click::ProfileClose => self.profile = None,
                Click::ProfileWeb(name) => crate::online::open_in_browser(format!("{}/u/{}", api::base_url(), api::enc(&name))),
                Click::Report(name) => {
                    if !super::report::is_me(ctx, &name) {
                        ctx.ui.focus = 0;
                        self.report = Some(super::report::ReportDialog::content(super::report::Target::user(&name)));
                        ctx.play(Sfx::UiSelect);
                    }
                }
                Click::EditOpen => {
                    if let Some(p) = &mut self.profile {
                        let (d, b) = match &p.data {
                            Some(Ok(r)) => (r.player.display_name.clone().unwrap_or_default(), r.player.bio.clone().unwrap_or_default()),
                            _ => Default::default(),
                        };
                        p.edit = Some(Edit { display: d, bio: b, job: None });
                    }
                }
                Click::EditCancel => {
                    if let Some(p) = &mut self.profile {
                        p.edit = None;
                    }
                }
                Click::EditSave => {
                    let t = Self::token(ctx);
                    if let (Some(p), Some(t)) = (&mut self.profile, t) {
                        if let Some(e) = &mut p.edit {
                            if e.job.is_none() {
                                let (d, b) = (e.display.clone(), e.bio.clone());
                                e.job = Some(spawn(move || types::edit_profile(&d, &b, &t)));
                            }
                        }
                    }
                }
                other => self.act(ctx, other),
            }
        }
        // Keys.
        let typing = ctx.ui.typing();
        if typing && ctx.ui.focus == ui::id(ADD_KEY) && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter)) {
            self.clicks.push(Click::Add);
        }
        if is_key_pressed(KeyCode::Escape) && !typing {
            if let Some(p) = &mut self.profile {
                if p.edit.is_some() {
                    p.edit = None;
                } else {
                    self.profile = None;
                }
                self.esc_eaten = true;
                ctx.play(Sfx::UiBack);
            } else {
                self.back = true;
            }
        }
        if !typing && is_key_pressed(KeyCode::R) && self.profile.is_none() {
            self.reload(ctx);
        }
        // In a profile: R (controller Y) reports the player.
        if !typing && (is_key_pressed(KeyCode::R) || is_key_pressed(KeyCode::P)) {
            if let Some(name) = self.profile.as_ref().filter(|p| p.edit.is_none()).map(|p| p.name.clone()) {
                if !super::report::is_me(ctx, &name) {
                    self.clicks.push(Click::Report(name));
                }
            }
        }
        // Wheel scrolling per column.
        if self.profile.is_none() && ctx.ui.wheel != 0.0 {
            if ctx.ui.mouse.x < 780.0 {
                self.scroll_l = (self.scroll_l - ctx.ui.wheel * 40.0).max(0.0);
            } else {
                self.scroll_r = (self.scroll_r - ctx.ui.wheel * 40.0).max(0.0);
            }
        }
        if std::mem::take(&mut self.back) {
            return Some(Box::new(super::title::Title::with_selection(ctx, 2)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        if ctx.gfx.mobile_ui {
            return self.draw_mobile(ctx);
        }
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let real_mouse = ctx.ui.mouse;
        if self.report.is_some() {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        {
            // 0.4.1 title: a small-caps kicker with a diamond, the name big and thin.
            let g = &ctx.gfx;
            draw::diamond(vec2(126.0, 96.0), 4.0, acc);
            draw::text_t(g, F::UiBold, &crate::i18n::upper(t!("menus.friends.sub")), 140.0, 96.0, 14.0, 0.36, acc, Align::Left);
            draw::text_t(g, F::Light, t!("ui.home.friends"), 120.0, 156.0, 84.0, 0.0, WHITE, Align::Left);
        }
        let blocked = self.profile.is_some();
        if ctx.account.status != Status::Online {
            let g = &ctx.gfx;
            let (head, sub) = match ctx.account.status {
                Status::Offline => (t!("menus.select.drawer.offline"), t!("menus.friends.offline_sub")),
                _ => (t!("menus.select.drawer.logged_out"), t!("menus.friends.login_sub")),
            };
            draw::text_t(g, F::Light, head, 124.0, 380.0, 60.0, 0.0, WHITE, Align::Left);
            draw::text_t(g, F::UiSemi, sub, 126.0, 440.0, 20.0, 0.02, TEXT_DIM, Align::Left);
            if ctx.account.status == Status::Offline {
                if ctx.ui.button(&ctx.gfx, "fr_retry", Rect::new(124.0, 500.0, 320.0, 60.0), if ctx.account.checking() { t!("menus.checking") } else { t!("menus.reconnect") }, true) {
                    self.clicks.push(Click::Retry);
                }
            } else if ctx.ui.button(&ctx.gfx, "fr_login", Rect::new(124.0, 500.0, 320.0, 60.0), t!("menus.log_in"), true) {
                self.clicks.push(Click::Login);
            }
        } else {
            self.draw_left(ctx, blocked);
            self.draw_feed(ctx, blocked);
        }
        if let Some((m, c, t)) = &self.msg {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, m, 124.0, 214.0, 15.0, 0.2, alpha(*c, clamp01(*t / 0.4)), Align::Left);
        }
        if self.profile.is_some() {
            self.draw_profile(ctx);
        }
        if !blocked && !self.esc_eaten && (super::shell::back_button(ctx, 1.0) || (is_key_pressed(KeyCode::Escape) && !ctx.ui.typing())) {
            if !ctx.ui.consumed {
                ctx.play(Sfx::UiBack);
            }
            self.back = true;
        }
        let _ = acc;
        let live = match ctx.online.social.live_state {
            crate::online::social::LiveState::Live => ("", t!("menus.friends.live")),
            _ => ("R", t!("menus.friends.refresh")),
        };
        if live.0.is_empty() && ctx.account.status == Status::Online && self.profile.is_none() {
            let g = &ctx.gfx;
            draw::disc(vec2(vw - 470.0, vh - 56.0), 5.0, alpha(MINT, 0.6 + 0.4 * (ctx.time * 3.0).sin().abs()), 14);
            draw::text_t(g, F::UiBold, t!("menus.friends.live"), vw - 458.0, vh - 56.0, 13.0, 0.24, MINT, Align::Left);
            hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &self.hints(ctx, None));
        } else {
            hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &self.hints(ctx, Some(live)));
        }
        ctx.ui.mouse = real_mouse;
        if let Some(r) = &mut self.report {
            r.draw(ctx);
        }
    }
}

/// Avatar square: the image, or the first letter.
fn avatar(g: &crate::gfx::Gfx, tex: Option<&Texture2D>, name: &str, x: f32, y: f32, s: f32, acc: Color) {
    match tex {
        Some(t) => draw_texture_ex(t, x, y, WHITE, DrawTextureParams { dest_size: Some(vec2(s, s)), ..Default::default() }),
        None => {
            draw::chamfer(Rect::new(x, y, s, s), s * 0.18, mix(BG2, acc, 0.35));
            let init: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            draw::text_t(g, F::HeroB, &init, x + s / 2.0, y + s / 2.0, s * 0.5, 0.0, WHITE, Align::Center);
        }
    }
}

impl Friends {
    fn img(ctx: &mut Ctx, path: &Option<String>) -> Option<Texture2D> {
        path.as_deref().and_then(|p| ctx.online.images.get(p))
    }

    fn draw_left(&mut self, ctx: &mut Ctx, blocked: bool) {
        let acc = ctx.stage.accent;
        let x = 120.0;
        let w = 620.0;
        // Friend code.
        let code = ctx.account.user.as_ref().and_then(|u| u.friend_code.clone());
        {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, t!("menus.friends.your_code"), x + 4.0, 262.0, 14.0, 0.3, TEXT_DIM, Align::Left);
            draw::text_t(g, F::Mono, code.as_deref().unwrap_or("—"), x + 130.0, 262.0, 24.0, 0.0, WHITE, Align::Left);
        }
        if code.is_some() {
            let label = if self.copied > 0.0 { t!("menus.friends.copied") } else { t!("menus.friends.copy") };
            if ctx.ui.chip(&ctx.gfx, "fr_copy", Rect::new(x + 300.0, 244.0, 110.0, 36.0), label, self.copied > 0.0, acc) && !blocked {
                self.clicks.push(Click::CopyCode);
            }
        }
        // Add friend + live search.
        let fr = Rect::new(x, 330.0, w - 180.0, 54.0);
        let busy = ctx.online.social.adding();
        ctx.ui.text_field_ex(
            &ctx.gfx,
            ADD_KEY,
            fr,
            t!("menus.friends.add_label"),
            &mut self.add_text,
            &FieldOpts { max_chars: 40, placeholder: t!("menus.friends.add_placeholder"), enabled: !blocked && !busy, scene_keys: true, ..FieldOpts::default() },
        );
        if ctx.ui.button_ex(&ctx.gfx, "fr_add", Rect::new(x + w - 164.0, 330.0, 164.0, 54.0), if busy { t!("menus.friends.sending") } else { t!("menus.select.drawer.add") }, true, !busy && !blocked) {
            self.clicks.push(Click::Add);
        }
        let mut y = 410.0;
        let typing_here = ctx.ui.focus == ui::id(ADD_KEY);
        if typing_here && !self.search.is_empty() && !self.add_text.trim().is_empty() {
            let results: Vec<UserRef> = self.search.iter().take(5).cloned().collect();
            let texs: Vec<Option<Texture2D>> = results.iter().map(|p| Self::img(ctx, &p.image)).collect();
            let g = &ctx.gfx;
            let box_r = Rect::new(x, y - 14.0, w - 180.0, results.len() as f32 * 46.0 + 8.0);
            draw_rectangle(box_r.x, box_r.y, box_r.w, box_r.h, super::shell::PLATE);
            draw_rectangle(box_r.x, box_r.y + box_r.h, box_r.w, 3.0, acc);
            for (i, p) in results.iter().enumerate() {
                let r = Rect::new(x + 6.0, y - 10.0 + i as f32 * 46.0, w - 192.0, 42.0);
                let over = r.contains(ctx.ui.mouse);
                if over {
                    draw::poly(&super::shell::slant(r, 10.0), alpha(acc, 0.2));
                    if ctx.ui.pressed && !ctx.ui.consumed && !blocked {
                        ctx.ui.consumed = true;
                        self.clicks.push(Click::Open(p.username.clone()));
                    }
                }
                avatar(g, texs[i].as_ref(), &p.username, r.x + 6.0, r.y + 5.0, 32.0, acc);
                draw::text_t(g, F::UiBold, &p.username, r.x + 50.0, r.y + 21.0, 17.0, 0.0, WHITE, Align::Left);
                if let Some(d) = &p.display_name {
                    let lw = draw::measure(g, F::UiBold, &p.username, 17.0, 0.0);
                    draw::text_t(g, F::Ui, d, r.x + 62.0 + lw, r.y + 21.0, 15.0, 0.0, TEXT_DIM, Align::Left);
                }
                draw::text_t(g, F::UiBold, &format!("{} ›", t!("menus.select.hint_profile")), r.x + r.w - 8.0, r.y + 21.0, 12.0, 0.2, TEXT_DIM, Align::Right);
            }
            return;
        }

        let Some(data) = ctx.online.social.friends.clone() else {
            let g = &ctx.gfx;
            let m = match &ctx.online.social.friends_err {
                Some(e) => e.message().to_uppercase(),
                None => t!("menus.friends.loading_caps").into(),
            };
            draw::text_t(g, F::UiBold, &m, x + 4.0, y + 10.0, 15.0, 0.2, TEXT_DIM, Align::Left);
            return;
        };
        let top = y - 20.0;
        let bottom = ctx.gfx.vh - 130.0;
        y -= self.scroll_l;
        // Requests.
        if !data.incoming.is_empty() || !data.outgoing.is_empty() {
            if y > top {
                ui::header(&ctx.gfx, x, y, w, t!("menus.select.drawer.requests"), AMBER);
            }
            y += 30.0;
            for r in &data.incoming {
                if y > top && y < bottom {
                    let tex = Self::img(ctx, &r.from.image);
                    let g = &ctx.gfx;
                    avatar(g, tex.as_ref(), &r.from.username, x, y, 40.0, acc);
                    draw::text_t(g, F::UiBold, &r.from.username, x + 54.0, y + 12.0, 18.0, 0.0, WHITE, Align::Left);
                    draw::text_t(g, F::Ui, &format!("{} · {}", t!("menus.select.drawer.wants_friends"), ago(&r.created_at, now_unix())), x + 54.0, y + 32.0, 14.0, 0.0, TEXT_DIM, Align::Left);
                    if ctx.ui.chip(&ctx.gfx, &format!("acc{}", r.id), Rect::new(x + w - 250.0, y + 2.0, 120.0, 36.0), t!("menus.select.drawer.accept"), false, MINT) && !blocked {
                        self.clicks.push(Click::Accept(r.id.clone()));
                    }
                    if ctx.ui.chip(&ctx.gfx, &format!("dec{}", r.id), Rect::new(x + w - 120.0, y + 2.0, 120.0, 36.0), t!("menus.select.drawer.hint_decline"), false, CORAL) && !blocked {
                        self.clicks.push(Click::Decline(r.id.clone()));
                    }
                }
                y += 56.0;
            }
            for r in &data.outgoing {
                if y > top && y < bottom {
                    let tex = Self::img(ctx, &r.to.image);
                    let g = &ctx.gfx;
                    avatar(g, tex.as_ref(), &r.to.username, x, y, 40.0, acc);
                    draw::text_t(g, F::UiBold, &r.to.username, x + 54.0, y + 12.0, 18.0, 0.0, TEXT, Align::Left);
                    draw::text_t(g, F::Ui, &format!("{} · {}", t!("menus.select.drawer.request_sent"), ago(&r.created_at, now_unix())), x + 54.0, y + 32.0, 14.0, 0.0, TEXT_DIM, Align::Left);
                    if ctx.ui.chip(&ctx.gfx, &format!("can{}", r.id), Rect::new(x + w - 120.0, y + 2.0, 120.0, 36.0), t!("menus.cancel"), false, TEXT_DIM) && !blocked {
                        self.clicks.push(Click::Cancel(r.id.clone()));
                    }
                }
                y += 56.0;
            }
            y += 16.0;
        }
        // Friends.
        if y > top {
            ui::header(&ctx.gfx, x, y, w, &format!("{}  {}", t!("menus.title.friends"), data.friends.len()), acc);
        }
        y += 30.0;
        if data.friends.is_empty() && y > top {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiSemi, t!("menus.friends.none"), x + 4.0, y + 14.0, 17.0, 0.02, TEXT_DIM, Align::Left);
        }
        for f in &data.friends {
            if y > top && y < bottom {
                let tex = Self::img(ctx, &f.image);
                let r = Rect::new(x - 8.0, y - 6.0, w + 16.0, 62.0);
                let over = r.contains(ctx.ui.mouse) && !blocked;
                if over && ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    self.clicks.push(Click::Open(f.username.clone()));
                }
                let g = &ctx.gfx;
                if over {
                    draw::poly(&super::shell::slant(r, 14.0), alpha(WHITE, 0.06));
                    draw::outline(&super::shell::slant(r, 14.0), 1.5, alpha(WHITE, 0.5), true);
                }
                avatar(g, tex.as_ref(), &f.username, x, y, 50.0, acc);
                let dot = vec2(x + 46.0, y + 44.0);
                draw::disc(dot, 8.0, BG0, 16);
                draw::disc(dot, 5.5, if f.online { MINT } else { TEXT_FAINT }, 16);
                draw::text_t(g, F::UiBold, &f.username, x + 66.0, y + 16.0, 22.0, 0.04, WHITE, Align::Left);
                let last = match &f.last_played {
                    Some(l) => format!("{} · {} · {}", t!("menus.select.drawer.played", song = l.song.title), thousands(l.score), ago(&l.at, now_unix())),
                    None => t!("menus.friends.not_played").into(),
                };
                let last = draw::fit(g, F::Ui, &last, 15.0, 0.0, w - 100.0);
                draw::text_t(g, F::Ui, &last, x + 66.0, y + 40.0, 15.0, 0.0, TEXT_DIM, Align::Left);
            }
            y += 70.0;
        }
        // Don't scroll past the end.
        let content = y + self.scroll_l - 410.0;
        let room = bottom - 410.0;
        self.scroll_l = self.scroll_l.min((content - room).max(0.0));
    }

    fn draw_feed(&mut self, ctx: &mut Ctx, blocked: bool) {
        let acc = ctx.stage.accent;
        let x = 820.0;
        let w = (ctx.gfx.vw - x - 120.0).max(400.0);
        let top = 250.0;
        let bottom = ctx.gfx.vh - 130.0;
        {
            let g = &ctx.gfx;
            let fr = Rect::new(x - 24.0, top - 26.0, w + 48.0, bottom - top + 40.0);
            draw::poly(&super::shell::slant(fr, 30.0), super::shell::PLATE);
            draw_rectangle(fr.x + 10.0, fr.y + fr.h + 4.0, fr.w * 0.6, 4.0, acc);
            ui::header(g, x, top, w, t!("menus.friends.feed_head"), acc);
        }
        let Some(feed) = ctx.online.social.feed.clone() else {
            let m = match &ctx.online.social.feed_err {
                Some(e) => e.message().to_uppercase(),
                None => t!("menus.friends.loading_caps").into(),
            };
            draw::text_t(&ctx.gfx, F::UiBold, &m, x + 4.0, top + 44.0, 15.0, 0.2, TEXT_DIM, Align::Left);
            return;
        };
        if feed.is_empty() {
            draw::text_t(&ctx.gfx, F::UiSemi, t!("menus.select.drawer.feed_empty"), x + 4.0, top + 46.0, 17.0, 0.02, TEXT_DIM, Align::Left);
        }
        let mut y = top + 34.0 - self.scroll_r;
        for it in &feed {
            if y > top && y + 80.0 < bottom {
                let tex = Self::img(ctx, &it.user.image);
                let cover = Self::img(ctx, &it.song.cover_url);
                let r = Rect::new(x - 8.0, y - 4.0, w + 16.0, 84.0);
                let over = r.contains(ctx.ui.mouse) && !blocked;
                if over && ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    self.clicks.push(Click::Open(it.user.username.clone()));
                }
                let g = &ctx.gfx;
                if over {
                    draw::chamfer(r, 8.0, alpha(acc, 0.12));
                }
                avatar(g, tex.as_ref(), &it.user.username, x, y + 6.0, 44.0, acc);
                let head = t!("menus.friends.feed_scored", name = it.user.username, score = thousands(it.score), song = it.song.title);
                let head = draw::fit(g, F::UiBold, &head, 18.0, 0.0, w - 200.0);
                draw::text_t(g, F::UiBold, &head, x + 60.0, y + 16.0, 18.0, 0.0, WHITE, Align::Left);
                let mut sub = format!("{} · {}", it.difficulty.to_uppercase(), ago(&it.created_at, now_unix()));
                if it.full_combo {
                    sub += &format!(" · {}", t!("menus.full_combo"));
                }
                draw::text_t(g, F::Ui, &sub, x + 60.0, y + 40.0, 14.0, 0.06, TEXT_DIM, Align::Left);
                draw::grade(g, &it.grade, vec2(x + w - 80.0, y + 30.0), 34.0 * 0.72, 1.0);
                if let Some(by) = it.beat_me_by.filter(|b| *b > 0) {
                    draw::text_t(g, F::UiBold, &t!("menus.friends.beat_by", by = thousands(by as u64)), x + 60.0, y + 62.0, 14.0, 0.1, CORAL, Align::Left);
                }
                if let Some(c) = &cover {
                    draw_texture_ex(c, x + w - 40.0, y + 6.0, WHITE, DrawTextureParams { dest_size: Some(vec2(40.0, 40.0)), ..Default::default() });
                }
            }
            y += 92.0;
        }
        let content = y + self.scroll_r - (top + 34.0);
        self.scroll_r = self.scroll_r.min((content - (bottom - top - 60.0)).max(0.0));
    }

    fn draw_profile(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let Some(p) = &self.profile else { return };
        let k = ease_out_expo(clamp01(p.t / 0.3));
        let name = p.name.clone();
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.8 * k));
        let pw = 1180.0f32.min(vw - 120.0);
        let pr = Rect::new((vw - pw) / 2.0, 150.0 + (1.0 - k) * 40.0, pw, 780.0);
        draw_rectangle(pr.x + 8.0, pr.y + 14.0, pr.w, pr.h, alpha(BLACK, 0.35 * k));
        draw_rectangle(pr.x, pr.y, pr.w, pr.h, alpha(Color::new(0.06, 0.055, 0.09, 1.0), 0.98));
        draw_rectangle(pr.x, pr.y, 4.0, pr.h, acc);
        let data = p.data.clone();
        let editing = p.edit.is_some();
        let Some(Ok(resp)) = data else {
            let m = match data {
                Some(Err(e)) => if e.code() == Some("not_found") { t!("menus.friends.not_found").to_string() } else { crate::i18n::upper(&e.message()) },
                _ => t!("menus.friends.loading_profile").into(),
            };
            draw::text_t(&ctx.gfx, F::UiBold, &m, pr.x + 60.0, pr.y + 80.0, 18.0, 0.2, TEXT_DIM, Align::Left);
            if ctx.ui.button(&ctx.gfx, "pf_close", Rect::new(pr.x + pr.w - 240.0, pr.y + pr.h - 100.0, 190.0, 60.0), t!("menus.close"), false) {
                self.clicks.push(Click::ProfileClose);
            }
            return;
        };
        let pl = &resp.player;
        let tex = Self::img(ctx, &pl.image);
        let x = pr.x + 60.0;
        let mut y = pr.y + 60.0;
        {
            let g = &ctx.gfx;
            avatar(g, tex.as_ref(), &pl.username, x, y, 120.0, acc);
            let shown = pl.display_name.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| pl.username.clone());
            let shown = draw::fit(g, F::Light, &shown, 58.0, 0.0, pr.w - 520.0);
            draw::text_t(g, F::Light, &shown, x + 150.0, y + 30.0, 58.0, 0.0, WHITE, Align::Left);
            draw::text_t(g, F::UiBold, &format!("@{}", pl.username), x + 152.0, y + 74.0, 17.0, 0.04, acc, Align::Left);
            let mut meta = tn!("menus.friends.n_friends", pl.friend_count);
            if let Some(t) = types::parse_iso(&pl.joined_at) {
                let days = (now_unix() - t) / 86400;
                meta += &format!(" · {}", if days < 1 { t!("menus.friends.joined_today").to_string() } else { tn!("menus.friends.joined_days", days) });
            }
            draw::text_t(g, F::Ui, &meta, x + 152.0, y + 102.0, 15.0, 0.02, TEXT_DIM, Align::Left);
        }
        y += 150.0;
        if let Some(e) = &mut self.profile.as_mut().unwrap().edit {
            // Edit own profile.
            let busy = e.job.is_some();
            let fo = FieldOpts { max_chars: 40, enabled: !busy, ..FieldOpts::default() };
            ctx.ui.text_field_ex(&ctx.gfx, "pf_display", Rect::new(x, y + 30.0, 520.0, 54.0), t!("menus.friends.display_name"), &mut e.display, &fo);
            let fo = FieldOpts { max_chars: 160, enabled: !busy, ..FieldOpts::default() };
            ctx.ui.text_field_ex(&ctx.gfx, "pf_bio", Rect::new(x, y + 130.0, pr.w - 120.0, 54.0), t!("menus.friends.bio"), &mut e.bio, &fo);
            if ctx.ui.button_ex(&ctx.gfx, "pf_save", Rect::new(x, y + 220.0, 220.0, 60.0), if busy { t!("menus.friends.saving") } else { t!("menus.friends.save") }, true, !busy) {
                self.clicks.push(Click::EditSave);
            }
            if ctx.ui.button(&ctx.gfx, "pf_cancel", Rect::new(x + 240.0, y + 220.0, 200.0, 60.0), t!("menus.cancel"), false) {
                self.clicks.push(Click::EditCancel);
            }
        } else {
            let g = &ctx.gfx;
            if let Some(bio) = pl.bio.as_ref().filter(|b| !b.is_empty()) {
                let b = draw::fit(g, F::UiSemi, bio, 19.0, 0.0, pr.w - 120.0);
                draw::text_t(g, F::UiSemi, &b, x, y, 19.0, 0.0, TEXT, Align::Left);
            }
            y += 40.0;
            // Stats.
            let s = &pl.stats;
            let tiles = [
                (t!("menus.friends.global_rank"), s.global_rank.map(|r| format!("#{}", thousands(r))).unwrap_or_else(|| "—".into())),
                (t!("menus.friends.total_score"), thousands(s.total_score)),
                (t!("menus.title.s_ranks"), s.s_ranks.to_string()),
                (t!("menus.title.full_combos"), s.full_combos.to_string()),
                (t!("menus.friends.songs_played"), s.songs_played.to_string()),
                (t!("menus.friends.avg_accuracy"), s.avg_accuracy.map(|a| format!("{a:.1}%")).unwrap_or_else(|| "—".into())),
            ];
            let tw = (pr.w - 120.0 - 5.0 * 12.0) / 6.0;
            for (i, (label, val)) in tiles.iter().enumerate() {
                let r = Rect::new(x + i as f32 * (tw + 12.0), y, tw, 78.0);
                draw::poly(&super::shell::slant(r, 12.0), super::shell::PLATE);
                draw_rectangle(r.x + 6.0, r.y + r.h + 3.0, r.w * 0.6, 3.0, alpha(acc, 0.8));
                let label = draw::fit(g, F::UiBold, label, 11.0, 0.24, r.w - 20.0);
                draw::text_t(g, F::UiBold, &label, r.x + 14.0, r.y + 20.0, 11.0, 0.24, TEXT_DIM, Align::Left);
                let v = draw::fit(g, F::Light, val, 30.0, 0.0, tw - 24.0);
                draw::text_t(g, F::Light, &v, r.x + 16.0, r.y + 52.0, 30.0, 0.0, WHITE, Align::Left);
            }
            y += 110.0;
            if let Some(fav) = song_title(&pl.favorite_song) {
                draw::text_t(g, F::UiBold, t!("menus.friends.favorite_song"), x, y, 13.0, 0.28, TEXT_DIM, Align::Left);
                draw::text_t(g, F::UiBold, &fav, x + 170.0, y, 17.0, 0.0, TEXT, Align::Left);
                y += 36.0;
            }
            // Recent clears + maps.
            let colw = (pr.w - 160.0) / 2.0;
            ui::header(g, x, y, colw, t!("menus.friends.recent_clears"), acc);
            ui::header(g, x + colw + 40.0, y, colw, t!("menus.friends.maps"), acc);
            for (i, c) in pl.recent_clears.iter().take(5).enumerate() {
                let t = song_title(c).unwrap_or_else(|| "?".into());
                let score = c.get("score").and_then(|v| v.as_u64()).map(thousands).unwrap_or_default();
                let grade = c.get("grade").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let line = draw::fit(g, F::Ui, &format!("{t}  ·  {score}"), 16.0, 0.0, colw - 60.0);
                draw::text_t(g, F::Ui, &line, x, y + 32.0 + i as f32 * 28.0, 16.0, 0.0, TEXT, Align::Left);
                draw::text_t(g, F::HeroB, &grade, x + colw - 10.0, y + 32.0 + i as f32 * 28.0, 16.0, 0.0, super::grade_color(&grade), Align::Right);
            }
            if pl.recent_clears.is_empty() {
                draw::text_t(g, F::Ui, t!("menus.friends.no_clears"), x, y + 32.0, 16.0, 0.0, TEXT_DIM, Align::Left);
            }
            for (i, m) in pl.maps.iter().take(5).enumerate() {
                let t = song_title(m).unwrap_or_else(|| "?".into());
                let t = draw::fit(g, F::Ui, &t, 16.0, 0.0, colw);
                draw::text_t(g, F::Ui, &t, x + colw + 40.0, y + 32.0 + i as f32 * 28.0, 16.0, 0.0, TEXT, Align::Left);
            }
            if pl.maps.is_empty() {
                draw::text_t(g, F::Ui, t!("menus.friends.no_maps"), x + colw + 40.0, y + 32.0, 16.0, 0.0, TEXT_DIM, Align::Left);
            }
        }
        // Actions by relationship.
        let by = pr.y + pr.h - 100.0;
        let rel = resp.relationship.clone();
        let state = rel.as_ref().map(|r| r.state.as_str()).unwrap_or("none");
        let fid = rel.as_ref().and_then(|r| r.friendship_id.clone()).unwrap_or_default();
        let busy = ctx.online.social.busy();
        let mut bx = x;
        if !editing {
            match state {
                "self" => {
                    if ctx.ui.button(&ctx.gfx, "pf_edit", Rect::new(bx, by, 300.0, 60.0), t!("menus.friends.edit_profile"), true) {
                        self.clicks.push(Click::EditOpen);
                    }
                    bx += 280.0;
                }
                "friends" => {
                    if ctx.ui.button_ex(&ctx.gfx, "pf_remove", Rect::new(bx, by, 300.0, 60.0), t!("menus.friends.remove"), false, !busy) {
                        self.clicks.push(Click::Remove(fid.clone()));
                    }
                    bx += 280.0;
                }
                "incoming" => {
                    if ctx.ui.button_ex(&ctx.gfx, "pf_accept", Rect::new(bx, by, 220.0, 60.0), t!("menus.select.drawer.accept"), true, !busy) {
                        self.clicks.push(Click::Accept(fid.clone()));
                    }
                    if ctx.ui.button_ex(&ctx.gfx, "pf_decline", Rect::new(bx + 240.0, by, 200.0, 60.0), t!("menus.select.drawer.hint_decline"), false, !busy) {
                        self.clicks.push(Click::Decline(fid.clone()));
                    }
                    bx += 460.0;
                }
                "outgoing" => {
                    if ctx.ui.button_ex(&ctx.gfx, "pf_cancel_req", Rect::new(bx, by, 300.0, 60.0), t!("menus.friends.cancel_request"), false, !busy) {
                        self.clicks.push(Click::Cancel(fid.clone()));
                    }
                    bx += 320.0;
                }
                _ => {
                    if ctx.ui.button_ex(&ctx.gfx, "pf_add", Rect::new(bx, by, 300.0, 60.0), t!("menus.friends.add_friend"), true, !busy) {
                        self.add_text = name.clone();
                        self.clicks.push(Click::Add);
                    }
                    bx += 280.0;
                }
            }
            if ctx.ui.button(&ctx.gfx, "pf_web", Rect::new(bx, by, 300.0, 60.0), t!("menus.friends.open_web"), false) {
                self.clicks.push(Click::ProfileWeb(pl.username.clone()));
            }
            if state != "self" && !super::report::is_me(ctx, &pl.username) && ctx.ui.chip(&ctx.gfx, "pf_report", Rect::new(bx + 320.0, by + 12.0, 120.0, 36.0), t!("menus.report"), false, CORAL) {
                self.clicks.push(Click::Report(pl.username.clone()));
            }
        }
        if ctx.ui.button(&ctx.gfx, "pf_close2", Rect::new(pr.x + pr.w - 230.0, by, 180.0, 60.0), t!("menus.close"), false) {
            self.clicks.push(Click::ProfileClose);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::looks_like_code;

    #[test]
    fn friend_codes() {
        assert!(looks_like_code("ABCD-1234"));
        assert!(looks_like_code(" abcd-12x4 "));
        assert!(!looks_like_code("vexa"));
        assert!(!looks_like_code("ABCD1234"));
        assert!(!looks_like_code("AB-CD-123"));
    }
}

// ---------------------------------------------------------------- phones

impl Friends {
    /// Phones: your code and ADD on top, then the friends list and what they played (upright
    /// a FRIENDS / ACTIVITY switch, sideways side by side). A profile opens as a card.
    fn draw_mobile(&mut self, ctx: &mut Ctx) {
        use super::mui;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let port = vh > vw;
        let pad = mui::PAD;
        let real = ctx.ui.mouse;
        if self.report.is_some() || self.profile.is_some() {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        if ctx.account.status != Status::Online {
            if mui::top_bar(ctx, t!("menus.title.friends"), t!("menus.friends.sub")) {
                self.back = true;
            }
            let (head, sub) = match ctx.account.status {
                Status::Offline => (t!("menus.select.drawer.offline"), t!("menus.friends.offline_sub")),
                _ => (t!("menus.select.drawer.logged_out"), t!("menus.friends.login_sub")),
            };
            let r = Rect::new(pad, 180.0, vw - 2.0 * pad, 320.0);
            mui::card(r);
            draw::text_t(&ctx.gfx, F::Hero, head, r.x + 30.0, r.y + 64.0, 48.0, 0.0, WHITE, Align::Left);
            for (i, l) in ui::wrap_text(&ctx.gfx, F::Ui, sub, 22.0, 0.02, r.w - 60.0).iter().enumerate() {
                draw::text_t(&ctx.gfx, F::Ui, l, r.x + 30.0, r.y + 120.0 + i as f32 * 32.0, 22.0, 0.02, TEXT_DIM, Align::Left);
            }
            let br = Rect::new(r.x + 30.0, r.y + r.h - 120.0, r.w - 60.0, 96.0);
            if ctx.account.status == Status::Offline {
                if mui::button(ctx, "m_retry", br, if ctx.account.checking() { t!("menus.checking") } else { t!("menus.reconnect") }, true) {
                    self.clicks.push(Click::Retry);
                }
            } else if mui::button(ctx, "m_login", br, t!("menus.log_in"), true) {
                self.clicks.push(Click::Login);
            }
            ctx.ui.mouse = real;
            return;
        }

        // Columns: upright one (switch between the two lists), sideways two.
        let top = if port { 132.0 + 86.0 + 196.0 } else { 132.0 + 196.0 };
        let (lx, lw) = if port { (pad, vw - 2.0 * pad) } else { (pad, vw * 0.5 - pad * 1.5) };
        let (fx, fw) = if port { (pad, vw - 2.0 * pad) } else { (vw * 0.5 + pad * 0.5, vw * 0.5 - pad * 1.5) };
        let show_friends = !port || self.m_tab == 0;
        let show_feed = !port || self.m_tab == 1;
        let area = Rect::new(lx, top, if port { lw } else { vw - 2.0 * pad }, vh - top - 16.0);
        let mut end = top;
        let y0 = top - self.m_scroll.y;
        if show_friends {
            end = end.max(self.draw_mobile_friends(ctx, lx, lw, y0, top));
        }
        if show_feed {
            let fy0 = if port { y0 } else { top - self.m_scroll.y };
            end = end.max(self.draw_mobile_feed(ctx, fx, fw, fy0, top));
        }
        self.m_scroll.update(ctx, area, end - y0 + 40.0);

        // Header: back + title, the switch (upright), your code, add a friend.
        mui::mask(ctx, Rect::new(0.0, 0.0, vw, top - 6.0));
        if mui::top_bar(ctx, t!("menus.title.friends"), t!("menus.friends.sub")) && self.profile.is_none() {
            self.back = true;
        }
        let mut y = 132.0;
        if port {
            if let Some(i) = mui::segmented(ctx, "m_ftab", Rect::new(pad, y, vw - 2.0 * pad, 70.0), &[t!("menus.title.friends"), t!("menus.friends.activity")], self.m_tab) {
                self.m_tab = i;
                self.m_scroll = Default::default();
            }
            y += 86.0;
        }
        let w = vw - 2.0 * pad;
        let code = ctx.account.user.as_ref().and_then(|u| u.friend_code.clone()).unwrap_or_default();
        if !code.is_empty() {
            draw::text_t(&ctx.gfx, F::UiBold, t!("menus.friends.your_code"), pad + 4.0, y + 30.0, 18.0, 0.28, TEXT_DIM, Align::Left);
            draw::text_t(&ctx.gfx, F::Mono, &code, pad + 150.0, y + 30.0, 34.0, 0.1, WHITE, Align::Left);
            let label = if self.copied > 0.0 { t!("menus.friends.copied") } else { t!("menus.friends.copy") };
            if mui::button(ctx, "m_copy", Rect::new(pad + w - 180.0, y, 180.0, 64.0), label, false) {
                self.clicks.push(Click::CopyCode);
            }
        }
        y += 84.0;
        let busy = ctx.online.social.adding();
        let fr = Rect::new(pad, y, w - 200.0, 86.0);
        ctx.ui.text_field_ex(&ctx.gfx, ADD_KEY, fr, "", &mut self.add_text, &FieldOpts { max_chars: 40, placeholder: t!("menus.friends.add_placeholder_phone"), enabled: !busy, ..FieldOpts::default() });
        if mui::button(ctx, "m_add", Rect::new(pad + w - 184.0, y, 184.0, 86.0), if busy { "…" } else { t!("menus.select.drawer.add") }, true) && !busy {
            self.clicks.push(Click::Add);
        }
        if ctx.ui.focus == ui::id(ADD_KEY) && ctx.ui.pressed && !fr.contains(ctx.ui.mouse) {
            ctx.ui.focus = 0;
        }
        if let Some((m, c, t)) = &self.msg {
            mui::label(ctx, F::UiBold, m, pad + 4.0, y + 108.0, 18.0, w, alpha(*c, clamp01(*t / 0.4)), Align::Left);
        }
        ctx.ui.mouse = real;
        if self.profile.is_some() {
            self.draw_mobile_profile(ctx);
        }
        if let Some(r) = &mut self.report {
            r.draw(ctx);
        }
    }

    /// Requests, search results and friends from `y`; returns where the list ends.
    fn draw_mobile_friends(&mut self, ctx: &mut Ctx, x: f32, w: f32, mut y: f32, top: f32) -> f32 {
        use super::mui;
        let acc = ctx.stage.accent;
        let vh = ctx.gfx.vh;
        let visible = move |y: f32, h: f32| y + h > top && y < vh;
        // Matches for what's typed in ADD.
        let results = self.search.clone();
        if !results.is_empty() && !looks_like_code(&self.add_text) {
            mui::caption(ctx, t!("menus.friends.players"), x + 4.0, y + 16.0);
            y += 36.0;
            for p in &results {
                let r = Rect::new(x, y, w, 96.0);
                if visible(y, r.h) {
                    if mui::tap(ctx, &format!("m_sr{}", p.username), r) {
                        self.clicks.push(Click::Open(p.username.clone()));
                    }
                    let tex = Self::img(ctx, &p.image);
                    mui::card(r);
                    avatar(&ctx.gfx, tex.as_ref(), &p.username, r.x + 16.0, r.y + 16.0, 64.0, acc);
                    mui::label(ctx, F::Hero, &p.username, r.x + 100.0, r.center().y, 32.0, w - 120.0, WHITE, Align::Left);
                }
                y += 106.0;
            }
            y += 12.0;
        }
        let Some(data) = ctx.online.social.friends.clone() else {
            let m = match &ctx.online.social.friends_err {
                Some(e) => e.message().to_uppercase(),
                None => t!("menus.friends.loading_friends").into(),
            };
            mui::label(ctx, F::UiBold, &m, x + 4.0, y + 30.0, 20.0, w, TEXT_DIM, Align::Left);
            return y + 60.0;
        };
        if !data.incoming.is_empty() || !data.outgoing.is_empty() {
            mui::caption(ctx, t!("menus.select.drawer.requests"), x + 4.0, y + 16.0);
            y += 36.0;
            for r in &data.incoming {
                let rr = Rect::new(x, y, w, 120.0);
                if visible(y, rr.h) {
                    let tex = Self::img(ctx, &r.from.image);
                    mui::card(rr);
                    avatar(&ctx.gfx, tex.as_ref(), &r.from.username, rr.x + 16.0, rr.y + 16.0, 64.0, acc);
                    mui::label(ctx, F::Hero, &r.from.username, rr.x + 100.0, rr.y + 40.0, 30.0, w - 360.0, WHITE, Align::Left);
                    draw::text_t(&ctx.gfx, F::Ui, t!("menus.select.drawer.wants_friends"), rr.x + 100.0, rr.y + 82.0, 19.0, 0.0, TEXT_DIM, Align::Left);
                    if mui::button(ctx, &format!("m_acc{}", r.id), Rect::new(rr.x + w - 250.0, rr.y + 22.0, 120.0, 76.0), t!("menus.friends.yes"), true) {
                        self.clicks.push(Click::Accept(r.id.clone()));
                    }
                    if mui::button(ctx, &format!("m_dec{}", r.id), Rect::new(rr.x + w - 120.0, rr.y + 22.0, 104.0, 76.0), t!("menus.friends.no"), false) {
                        self.clicks.push(Click::Decline(r.id.clone()));
                    }
                }
                y += 130.0;
            }
            for r in &data.outgoing {
                let rr = Rect::new(x, y, w, 100.0);
                if visible(y, rr.h) {
                    let tex = Self::img(ctx, &r.to.image);
                    mui::card(rr);
                    avatar(&ctx.gfx, tex.as_ref(), &r.to.username, rr.x + 16.0, rr.y + 18.0, 64.0, acc);
                    mui::label(ctx, F::Hero, &r.to.username, rr.x + 100.0, rr.y + 36.0, 28.0, w - 300.0, TEXT, Align::Left);
                    draw::text_t(&ctx.gfx, F::Ui, t!("menus.select.drawer.request_sent"), rr.x + 100.0, rr.y + 72.0, 19.0, 0.0, TEXT_DIM, Align::Left);
                    if mui::button(ctx, &format!("m_can{}", r.id), Rect::new(rr.x + w - 170.0, rr.y + 18.0, 154.0, 64.0), t!("menus.cancel"), false) {
                        self.clicks.push(Click::Cancel(r.id.clone()));
                    }
                }
                y += 110.0;
            }
            y += 12.0;
        }
        mui::caption(ctx, &format!("{}  {}", t!("menus.title.friends"), data.friends.len()), x + 4.0, y + 16.0);
        y += 36.0;
        if data.friends.is_empty() {
            for l in ui::wrap_text(&ctx.gfx, F::Ui, t!("menus.friends.none"), 22.0, 0.02, w) {
                draw::text_t(&ctx.gfx, F::Ui, &l, x + 4.0, y + 20.0, 22.0, 0.02, TEXT_DIM, Align::Left);
                y += 32.0;
            }
            return y + 20.0;
        }
        for f in &data.friends {
            let r = Rect::new(x, y, w, 112.0);
            if visible(y, r.h) {
                if mui::tap(ctx, &format!("m_fr{}", f.username), r) {
                    self.clicks.push(Click::Open(f.username.clone()));
                }
                let tex = Self::img(ctx, &f.image);
                mui::card(r);
                avatar(&ctx.gfx, tex.as_ref(), &f.username, r.x + 16.0, r.y + 16.0, 80.0, acc);
                mui::label(ctx, F::Hero, &f.username, r.x + 116.0, r.y + 40.0, 32.0, w - 140.0, WHITE, Align::Left);
                let last = match &f.last_played {
                    Some(l) => format!("{} · {} · {}", t!("menus.select.drawer.played", song = l.song.title), thousands(l.score), ago(&l.at, now_unix())),
                    None => t!("menus.friends.not_played").into(),
                };
                mui::label(ctx, F::Ui, &last, r.x + 116.0, r.y + 80.0, 19.0, w - 140.0, TEXT_DIM, Align::Left);
            }
            y += 122.0;
        }
        y
    }

    /// What friends played, from `y`; returns where it ends.
    fn draw_mobile_feed(&mut self, ctx: &mut Ctx, x: f32, w: f32, mut y: f32, top: f32) -> f32 {
        use super::mui;
        let acc = ctx.stage.accent;
        mui::caption(ctx, t!("menus.friends.feed_head"), x + 4.0, y + 16.0);
        y += 36.0;
        let Some(feed) = ctx.online.social.feed.clone() else {
            let m = match &ctx.online.social.feed_err {
                Some(e) => e.message().to_uppercase(),
                None => t!("menus.friends.loading_caps").into(),
            };
            mui::label(ctx, F::UiBold, &m, x + 4.0, y + 30.0, 20.0, w, TEXT_DIM, Align::Left);
            return y + 60.0;
        };
        if feed.is_empty() {
            for l in ui::wrap_text(&ctx.gfx, F::Ui, t!("menus.select.drawer.feed_empty"), 22.0, 0.02, w) {
                draw::text_t(&ctx.gfx, F::Ui, &l, x + 4.0, y + 20.0, 22.0, 0.02, TEXT_DIM, Align::Left);
                y += 32.0;
            }
            return y + 20.0;
        }
        for it in &feed {
            let r = Rect::new(x, y, w, 124.0);
            if y + r.h > top && y < ctx.gfx.vh {
                if mui::tap(ctx, &format!("m_feed{}{}", it.user.username, it.created_at), r) {
                    self.clicks.push(Click::Open(it.user.username.clone()));
                }
                let tex = Self::img(ctx, &it.user.image);
                mui::card(r);
                avatar(&ctx.gfx, tex.as_ref(), &it.user.username, r.x + 16.0, r.y + 22.0, 80.0, acc);
                let head = format!("{} · {}", it.user.username, thousands(it.score));
                mui::label(ctx, F::Hero, &head, r.x + 116.0, r.y + 36.0, 28.0, w - 220.0, WHITE, Align::Left);
                mui::label(ctx, F::UiSemi, &it.song.title, r.x + 116.0, r.y + 72.0, 21.0, w - 220.0, TEXT, Align::Left);
                let mut sub = format!("{} · {}", it.difficulty.to_uppercase(), ago(&it.created_at, now_unix()));
                if it.full_combo {
                    sub += &format!(" · {}", t!("menus.full_combo"));
                }
                mui::label(ctx, F::Ui, &sub, r.x + 116.0, r.y + 102.0, 17.0, w - 220.0, TEXT_DIM, Align::Left);
                draw::grade(&ctx.gfx, &it.grade, vec2(r.x + w - 60.0, r.center().y), 36.0, 1.0);
            }
            y += 134.0;
        }
        y
    }

    /// A player's profile as a card: name, numbers, and what you can do.
    fn draw_mobile_profile(&mut self, ctx: &mut Ctx) {
        use super::mui;
        let Some(pv) = &self.profile else { return };
        let name = pv.name.clone();
        let data = pv.data.clone();
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.82));
        let w = (vw - 2.0 * mui::PAD).min(680.0);
        let r = Rect::new((vw - w) / 2.0, (vh - 620.0).max(20.0) / 2.0, w, 620.0f32.min(vh - 40.0));
        mui::card(r);
        let acc = ctx.stage.accent;
        let x = r.x + 30.0;
        let mut y = r.y + 30.0;
        let tex = data.as_ref().and_then(|d| d.as_ref().ok()).and_then(|d| Self::img(ctx, &d.player.image));
        avatar(&ctx.gfx, tex.as_ref(), &name, x, y, 110.0, acc);
        mui::label(ctx, F::Hero, &name, x + 136.0, y + 44.0, 40.0, w - 200.0, WHITE, Align::Left);
        let state = data.as_ref().and_then(|d| d.as_ref().ok()).and_then(|d| d.relationship.clone());
        let st = state.as_ref().map(|s| s.state.clone()).unwrap_or_default();
        let fid = state.as_ref().and_then(|s| s.friendship_id.clone()).unwrap_or_default();
        let sub = match st.as_str() {
            "self" => t!("menus.friends.thats_you"),
            "friends" => t!("menus.title.friends"),
            _ => "",
        };
        draw::text_t(&ctx.gfx, F::UiBold, sub, x + 138.0, y + 88.0, 18.0, 0.28, acc, Align::Left);
        y += 140.0;
        match &data {
            None => mui::label(ctx, F::UiBold, t!("menus.friends.loading_caps"), x, y + 20.0, 20.0, w - 60.0, TEXT_DIM, Align::Left),
            Some(Err(e)) => mui::label(ctx, F::UiBold, &e.message().to_uppercase(), x, y + 20.0, 20.0, w - 60.0, CORAL, Align::Left),
            Some(Ok(d)) => {
                if let Some(bio) = d.player.bio.as_ref().filter(|b| !b.is_empty()) {
                    for l in ui::wrap_text(&ctx.gfx, F::Ui, bio, 21.0, 0.02, w - 60.0).iter().take(3) {
                        draw::text_t(&ctx.gfx, F::Ui, l, x, y + 14.0, 21.0, 0.02, TEXT, Align::Left);
                        y += 30.0;
                    }
                }
            }
        }
        let bw = w - 60.0;
        let mut by = r.y + r.h - 30.0 - 96.0;
        if mui::button(ctx, "m_pclose", Rect::new(x, by, bw, 96.0), t!("menus.close"), true) {
            self.clicks.push(Click::ProfileClose);
        }
        by -= 108.0;
        if mui::button(ctx, "m_pweb", Rect::new(x, by, bw, 92.0), t!("menus.friends.open_web_phone"), false) {
            self.clicks.push(Click::ProfileWeb(name.clone()));
        }
        if st == "friends" && !fid.is_empty() {
            by -= 104.0;
            if mui::button_col(ctx, "m_premove", Rect::new(x, by, bw, 88.0), t!("menus.friends.remove"), false, CORAL) {
                self.clicks.push(Click::Remove(fid));
            }
        }
    }
}
