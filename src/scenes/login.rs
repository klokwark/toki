//! Login screen: blocks the game until the player logs in with their tokigame.com account.
//! Accounts are made on the website (REGISTER opens it in the browser).

use std::sync::mpsc::{Receiver, TryRecvError};

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::online::{self, api, ApiError, LoginResult};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar, FieldOpts};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_down, is_key_pressed};

const USER_KEY: &str = "login_user";
const PASS_KEY: &str = "login_pass";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Retry {
    None,
    /// Re-send the login (it failed for network reasons).
    Login,
    /// Check the server is reachable again.
    Ping,
}

struct Msg {
    text: String,
    color: Color,
    retry: Retry,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Click {
    LogIn,
    Register,
    Quit,
    Forgot,
    Retry,
    Mute,
    Terms,
}

/// How the login screen was left while it runs inside the first-run setup (`Login::onboarding`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Done {
    LoggedIn,
    /// PLAY AS GUEST.
    Guest,
    /// Esc: back to the setup's account step.
    Back,
}

pub struct Login {
    /// Inside the first-run setup (scenes/onboarding.rs): no menu music, and leaving sets
    /// `done` instead of opening the main menu.
    pub onboarding: bool,
    pub done: Option<Done>,
    t: f32,
    login: String,
    password: String,
    pending: Option<Receiver<LoginResult>>,
    ping: Option<Receiver<Result<(), ApiError>>>,
    msg: Option<Msg>,
    msg_t: f32,
    click: Option<Click>,
    shake: f32,
    /// Music muted while on this screen (not saved; volumes come back on leaving).
    muted: bool,
    /// Tab target, applied after the fields took this frame's typing (so a fast "m⇥" keeps the m).
    tab_to: Option<u64>,
}

fn uid() -> u64 {
    ui::id(USER_KEY)
}
fn pid() -> u64 {
    ui::id(PASS_KEY)
}

impl Login {
    pub fn new(ctx: &mut Ctx) -> Login {
        let login = ctx.settings.account_name.clone().unwrap_or_default();
        ctx.ui.focus = if login.is_empty() { uid() } else { pid() };
        let msg = ctx.account.notice.as_ref().map(|e| Msg {
            text: e.message(),
            color: match e {
                ApiError::Banned => CORAL,
                ApiError::Unauthorized => AMBER,
                _ => CORAL,
            },
            retry: if e.is_unreachable() { Retry::Ping } else { Retry::None },
        });
        Login { onboarding: false, done: None, t: 0.0, login, password: String::new(), pending: None, ping: None, msg, msg_t: 0.0, click: None, shake: 0.0, muted: false, tab_to: None }
    }

    /// The login screen inside the first-run setup: it comes back there when it's left.
    pub fn for_onboarding(ctx: &mut Ctx) -> Login {
        let mut l = Login::new(ctx);
        l.onboarding = true;
        l
    }

    /// Leaving: the main menu, or back into the first-run setup.
    fn leave(&mut self, ctx: &mut Ctx, how: Done) -> Option<Box<dyn Scene>> {
        if self.onboarding {
            self.done = Some(how);
            return None;
        }
        Some(Box::new(super::title::Title::new(ctx)))
    }

    fn set_muted(&mut self, ctx: &mut Ctx, muted: bool) {
        self.muted = muted;
        let s = &ctx.settings;
        let music = if muted { 0.0 } else { s.music_volume };
        ctx.audio.set_volumes(s.master_volume, music, s.sfx_volume);
    }

    fn busy(&self) -> bool {
        self.pending.is_some()
    }

    fn say(&mut self, text: impl Into<String>, color: Color, retry: Retry) {
        self.msg = Some(Msg { text: text.into(), color, retry });
        self.msg_t = 0.0;
    }

    fn submit(&mut self, ctx: &mut Ctx) {
        if self.busy() {
            return;
        }
        if let Err(m) = api::validate(&self.login, &self.password) {
            self.say(m, CORAL, Retry::None);
            self.shake = 1.0;
            ctx.play(Sfx::UiError);
            ctx.ui.focus = if m.contains("password") { pid() } else { uid() };
            return;
        }
        ctx.play(Sfx::UiSelect);
        self.msg = None;
        self.pending = Some(online::login_async(self.login.trim().to_string(), self.password.clone()));
    }
}

impl Scene for Login {
    fn name(&self) -> &'static str {
        "login"
    }
    fn mobile_ui(&self) -> bool {
        true
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        self.msg_t += ctx.dt;
        self.shake = (self.shake - ctx.dt * 3.0).max(0.0);
        if self.done.is_some() {
            return None;
        }
        // The first-run setup is silent until its end.
        if !self.onboarding {
            super::title::ensure_menu_music(ctx);
        }

        // Finished login request?
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok((token, user))) => {
                    self.pending = None;
                    self.password.clear();
                    ctx.settings.account_name = Some(user.username.clone());
                    ctx.settings.save();
                    ctx.account.logged_in(token, user);
                    ctx.play(Sfx::UiSelect);
                    if self.muted {
                        self.set_muted(ctx, false);
                    }
                    return self.leave(ctx, Done::LoggedIn);
                }
                Ok(Err(e)) => {
                    self.pending = None;
                    ctx.play(Sfx::UiError);
                    self.shake = 1.0;
                    match &e {
                        ApiError::InvalidCredentials => {
                            self.password.clear();
                            ctx.ui.focus = pid();
                            self.say(e.message(), CORAL, Retry::None);
                        }
                        ApiError::RateLimited => self.say(e.message(), AMBER, Retry::None),
                        e if e.is_unreachable() => self.say(e.message(), CORAL, Retry::Login),
                        e => self.say(e.message(), CORAL, Retry::None),
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.say(t!("menus.login.went_wrong"), CORAL, Retry::None);
                }
            }
        }
        if let Some(rx) = &self.ping {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    self.ping = None;
                    self.say(t!("menus.login.connected", host = api::host_label()), MINT, Retry::None);
                }
                Ok(Err(e)) => {
                    self.ping = None;
                    self.say(e.message(), CORAL, Retry::Ping);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.ping = None,
            }
        }

        // Keyboard: Tab / Shift+Tab switch fields, Enter logs in, Esc plays as a guest.
        if is_key_pressed(KeyCode::Escape) {
            if self.onboarding {
                ctx.play(Sfx::UiBack);
            }
            return self.leave(ctx, Done::Back);
        }
        if is_key_pressed(KeyCode::Tab) && !self.busy() {
            let back = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            let f = ctx.ui.focus;
            self.tab_to = Some(if f == uid() {
                pid()
            } else if f == pid() {
                uid()
            } else if back {
                pid()
            } else {
                uid()
            });
            ctx.play(Sfx::UiScroll);
        }
        let enter = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter);
        let mut click = self.click.take();
        // Enter submits next frame, after the fields took this frame's last keystrokes.
        if enter {
            self.click = Some(Click::LogIn);
        }
        // Cmd+M / Ctrl+M (never types into the fields).
        let cmd = is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper) || is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        if cmd && is_key_pressed(KeyCode::M) {
            click = Some(Click::Mute);
        }
        if click == Some(Click::Mute) {
            let m = !self.muted;
            self.set_muted(ctx, m);
            ctx.play(Sfx::UiToggle);
        }
        if click == Some(Click::LogIn) {
            self.submit(ctx);
        }
        match click {
            Some(Click::Register) => {
                let url = api::register_url();
                online::open_in_browser(url.clone());
                let shown = url.split("://").nth(1).unwrap_or(&url).to_string();
                self.say(t!("menus.login.opened", page = shown), ctx.stage.accent, Retry::None);
            }
            Some(Click::Forgot) => self.say(t!("menus.login.reset_soon"), ctx.stage.accent, Retry::None),
            Some(Click::Terms) => online::open_in_browser(api::site_url("/terms")),
            // Logging in is optional: play as a guest.
            Some(Click::Quit) => return self.leave(ctx, Done::Guest),
            Some(Click::Retry) => {
                let retry = self.msg.as_ref().map(|m| m.retry).unwrap_or(Retry::None);
                match retry {
                    Retry::Login => self.submit(ctx),
                    Retry::Ping if self.ping.is_none() => {
                        self.ping = Some(online::ping_async());
                        self.say(t!("menus.login.checking"), TEXT_DIM, Retry::None);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        if ctx.gfx.mobile_ui {
            return self.draw_mobile(ctx);
        }
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let acc2 = ctx.stage.accent2;
        let beat = ctx.beat();
        let intro = ease_out_expo(clamp01(self.t / 0.6));

        // Logo + headline (left).
        crate::logo::draw_logo(&ctx.gfx, 0, vec2(330.0 - (1.0 - intro) * 120.0, 168.0), 0.42, 1.0, ctx.time, beat.pulse, acc, acc2);
        super::screen_title(ctx, 120.0, 430.0, t!("menus.log_in"), t!("menus.login.sub"));
        {
            let g = &ctx.gfx;
            let lines = [t!("menus.login.intro1"), t!("menus.login.intro2")];
            for (i, l) in lines.iter().enumerate() {
                draw::text_t(g, F::UiSemi, l, 124.0, 540.0 + i as f32 * 30.0, 19.0, 0.02, TEXT_DIM, Align::Left);
            }
        }

        // Form card (right).
        let cw = 680.0;
        let cx = (vw - cw - 120.0).max(vw * 0.5 - 40.0) + (1.0 - intro) * 80.0 + (self.shake * 40.0).sin() * 10.0 * self.shake;
        let card = Rect::new(cx, 250.0, cw, 600.0);
        draw::chamfer(card, 24.0, alpha(hex(0x0d0a1e), 0.86 * intro));
        draw::chamfer_line(card, 24.0, 1.5, alpha(mix(LINE, acc, 0.55), intro));
        draw::poly(&[vec2(card.x, card.y + 24.0), vec2(card.x + 5.0, card.y + 29.0), vec2(card.x + 5.0, card.y + card.h - 5.0), vec2(card.x, card.y + card.h)], alpha(acc, intro));
        let px = card.x + 50.0;
        let pw = cw - 100.0;
        ui::header(&ctx.gfx, px, 300.0, pw, t!("menus.login.sign_in"), acc);

        let busy = self.busy();
        let user_r = Rect::new(px, 370.0, pw, 64.0);
        let pass_r = Rect::new(px, 490.0, pw, 64.0);
        ctx.ui.text_field_ex(
            &ctx.gfx,
            USER_KEY,
            user_r,
            t!("menus.login.user"),
            &mut self.login,
            &FieldOpts { max_chars: api::LOGIN_MAX, enabled: !busy, scene_keys: true, ..FieldOpts::default() },
        );
        ctx.ui.text_field_ex(
            &ctx.gfx,
            PASS_KEY,
            pass_r,
            t!("menus.login.password"),
            &mut self.password,
            &FieldOpts { masked: true, max_chars: api::PASSWORD_MAX, enabled: !busy, scene_keys: true, ..FieldOpts::default() },
        );
        if let Some(f) = self.tab_to.take() {
            ctx.ui.focus = f;
        }

        // "Forgot password?" link.
        {
            let g = &ctx.gfx;
            let label = t!("menus.login.forgot");
            let w = draw::measure(g, F::UiBold, label, 13.0, 0.18);
            let r = Rect::new(pass_r.x + pass_r.w - w - 4.0, pass_r.y + pass_r.h + 10.0, w + 8.0, 26.0);
            let over = ctx.ui.hover(r);
            if over {
                ctx.ui.hot = ui::id("login_forgot");
            }
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                ctx.ui.sounds.push(Sfx::UiToggle);
                self.click = Some(Click::Forgot);
            }
            let c = if over { TEXT } else { TEXT_DIM };
            draw::text_t(g, F::UiBold, label, r.x + 4.0, r.y + 13.0, 13.0, 0.18, c, Align::Left);
            if over {
                draw_line(r.x + 4.0, r.y + 23.0, r.x + 4.0 + w, r.y + 23.0, 1.0, c);
            }
        }

        // Status line (errors, hints, busy state).
        let msg_y = 618.0;
        if busy {
            let dots = ".".repeat(1 + (self.t * 3.0) as usize % 3);
            let host = api::host_label().to_uppercase();
            draw::text_t(&ctx.gfx, F::UiBold, &format!("{}{dots}", t!("menus.login.talking", host = host)), px, msg_y, 15.0, 0.26, acc, Align::Left);
            let c = vec2(px + pw - 12.0, msg_y);
            for i in 0..3 {
                let a = self.t * 6.0 - i as f32 * 0.5;
                draw::diamond(c + vec2(-i as f32 * 18.0, 0.0), 4.0 + 2.0 * (0.5 + 0.5 * a.sin()), alpha(acc, 0.4 + 0.6 * (0.5 + 0.5 * a.sin())));
            }
        } else if let Some(m) = &self.msg {
            let a = clamp01(self.msg_t / 0.15);
            let retry_w = if m.retry != Retry::None { 130.0 } else { 0.0 };
            let text = draw::fit(&ctx.gfx, F::UiBold, &m.text, 17.0, 0.01, pw - retry_w);
            draw::text_t(&ctx.gfx, F::UiBold, &text, px, msg_y, 17.0, 0.01, alpha(m.color, a), Align::Left);
            if m.retry != Retry::None && self.ping.is_none() {
                let r = Rect::new(px + pw - 120.0, msg_y - 18.0, 120.0, 36.0);
                if ctx.ui.chip(&ctx.gfx, "login_retry", r, t!("menus.retry"), false, acc) {
                    self.click = Some(Click::Retry);
                }
            }
        }

        // Buttons.
        let by = 660.0;
        let bh = 64.0;
        let label = if busy { t!("menus.login.logging_in") } else { t!("menus.log_in") };
        // Three buttons share the row: each as wide as its word needs (English keeps 250 / 190 /
        // the rest), squeezed evenly when the words run long.
        let need = |s: &str| draw::measure(&ctx.gfx, F::UiBold, s, bh * 0.4, 0.14) + bh * 0.28 + 40.0;
        let mut ws = [need(t!("menus.log_in")).max(need(t!("menus.login.logging_in"))), need(t!("menus.login.register")), need(t!("ui.login.guest"))];
        let sum: f32 = ws.iter().sum();
        if sum > pw - 40.0 {
            ws.iter_mut().for_each(|w| *w *= (pw - 40.0) / sum);
        } else {
            // Room to spare: the English proportions, the rest to the last button.
            ws[0] = ws[0].max(250.0).min(pw - 40.0 - ws[1] - ws[2]);
            ws[1] = ws[1].max(190.0).min(pw - 40.0 - ws[0] - ws[2]);
            ws[2] = pw - 40.0 - ws[0] - ws[1];
        }
        if ctx.ui.button_ex(&ctx.gfx, "login_go", Rect::new(px, by, ws[0], bh), label, true, !busy) {
            self.click = Some(Click::LogIn);
        }
        if ctx.ui.button(&ctx.gfx, "login_register", Rect::new(px + ws[0] + 20.0, by, ws[1], bh), t!("menus.login.register"), false) {
            self.click = Some(Click::Register);
        }
        if ctx.ui.button(&ctx.gfx, "login_quit", Rect::new(px + ws[0] + ws[1] + 40.0, by, ws[2], bh), t!("ui.login.guest"), false) {
            self.click = Some(Click::Quit);
        }
        {
            let g = &ctx.gfx;
            let host = api::host_label();
            let line = draw::fit(g, F::Ui, &t!("menus.login.no_account", host = host), 16.0, 0.02, pw);
            draw::text_t(g, F::Ui, &line, px, 776.0, 16.0, 0.02, TEXT_DIM, Align::Left);
            let line = draw::fit(g, F::Ui, t!("menus.login.password_note"), 14.0, 0.02, pw);
            draw::text_t(g, F::Ui, &line, px, 806.0, 14.0, 0.02, TEXT_FAINT, Align::Left);
        }
        // By logging in you agree to the terms (the word opens them in the browser).
        {
            let (lead, word, tail) = (t!("menus.login.terms_lead"), t!("menus.login.terms_word"), t!("menus.login.terms_tail"));
            let lw = draw::measure(&ctx.gfx, F::Ui, lead, 14.0, 0.02);
            let tw = draw::measure(&ctx.gfx, F::UiBold, word, 14.0, 0.02);
            let tr = Rect::new(px + lw - 4.0, 834.0 - 12.0, tw + 8.0, 24.0);
            let over = tr.contains(ctx.ui.mouse);
            if over {
                ctx.ui.hot = crate::ui::id("login_terms");
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    self.click = Some(Click::Terms);
                }
            }
            let g = &ctx.gfx;
            let acc = ctx.stage.accent;
            draw::text_t(g, F::Ui, lead, px, 834.0, 14.0, 0.02, TEXT_FAINT, Align::Left);
            let c = if over { WHITE } else { acc };
            draw::text_t(g, F::UiBold, word, px + lw, 834.0, 14.0, 0.02, c, Align::Left);
            draw_line(px + lw, 843.0, px + lw + tw, 843.0, 1.0, alpha(c, 0.8));
            draw::text_t(g, F::Ui, tail, px + lw + tw + 1.0, 834.0, 14.0, 0.02, TEXT_FAINT, Align::Left);
        }

        let mute_key = if cfg!(target_os = "macos") { "CMD M" } else { "CTRL M" };
        if self.onboarding {
            // No music in the setup; Esc goes back to its account step.
            hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &[("TAB", t!("menus.login.next_field")), ("ENTER", t!("menus.log_in")), ("ESC", t!("core.common.back"))]);
        } else {
            hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &[(mute_key, t!("menus.login.mute_music")), ("TAB", t!("menus.login.next_field")), ("ENTER", t!("menus.log_in")), ("ESC", t!("ui.login.guest"))]);
        }
        draw::text_t(&ctx.gfx, F::Ui, &format!("v{}  ·  {}", api::game_version(), api::CODENAME.to_uppercase()), vw - 40.0, 30.0, 14.0, 0.2, TEXT_FAINT, Align::Right);

        // Music on/off (top right): a speaker with waves, or crossed out.
        if !self.onboarding {
            let r = Rect::new(vw - 250.0, 56.0, 190.0, 44.0);
            let over = ctx.ui.hover(r);
            if over {
                ctx.ui.hot = ui::id("login_mute");
            }
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.click = Some(Click::Mute);
            }
            let g = &ctx.gfx;
            let h = ctx.ui.anim(ui::id("login_mute"), over, 14.0);
            let col = if self.muted { AMBER } else { mix(TEXT_DIM, TEXT, h) };
            draw::chamfer(r, 8.0, alpha(mix(BG1, acc, 0.12 * h), 0.85));
            draw::chamfer_line(r, 8.0, 1.2 + h, alpha(if self.muted { AMBER } else { mix(LINE, acc, h) }, 1.0));
            let c = vec2(r.x + 30.0, r.y + r.h / 2.0);
            draw::poly(&[c + vec2(-9.0, -5.0), c + vec2(-3.0, -5.0), c + vec2(4.0, -11.0), c + vec2(4.0, 11.0), c + vec2(-3.0, 5.0), c + vec2(-9.0, 5.0)], col);
            if self.muted {
                draw_line(c.x + 9.0, c.y - 6.0, c.x + 19.0, c.y + 6.0, 2.5, col);
                draw_line(c.x + 19.0, c.y - 6.0, c.x + 9.0, c.y + 6.0, 2.5, col);
            } else {
                let lvl = ctx.music.spectrum[2].min(1.0);
                draw::arc(c + vec2(4.0, 0.0), 8.0, 2.0, -0.8, 0.8, col, 10);
                draw::arc(c + vec2(4.0, 0.0), 14.0 + lvl * 2.0, 2.0, -0.8, 0.8, alpha(col, 0.7), 12);
            }
            let label = if self.muted { t!("menus.login.music_off") } else { t!("menus.login.music_on") };
            draw::text_t(g, F::UiBold, label, r.x + 58.0, r.y + r.h / 2.0, 15.0, 0.2, col, Align::Left);
        }
    }
}

// ---------------------------------------------------------------- phones

impl Login {
    /// Phones: logo, the two fields, LOG IN and REGISTER, big enough for thumbs. Upright in one
    /// column (the logo steps aside while the keyboard is up); sideways the logo and the words
    /// on the left, the form on the right.
    fn draw_mobile(&mut self, ctx: &mut Ctx) {
        use super::mui;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let port = vh > vw;
        let pad = mui::PAD;
        let (acc, acc2) = (ctx.stage.accent, ctx.stage.accent2);
        let beat = ctx.beat();
        let busy = self.busy();
        // Upright with the keyboard up the screen gets short: no logo then.
        let compact = port && vh < 1150.0;
        let (lx, lw, fx, fw) = if port { (pad, vw - 2.0 * pad, pad, vw - 2.0 * pad) } else { (pad * 1.5, vw * 0.42, vw * 0.47, vw * 0.53 - pad * 1.5) };
        let mut y = if port { 60.0 } else { 70.0 };
        if !compact {
            let c = if port { vec2(vw / 2.0, 170.0) } else { vec2(lx + lw / 2.0, 170.0) };
            crate::logo::draw_logo(&ctx.gfx, 0, c, 0.36, 1.0, ctx.time, beat.pulse, acc, acc2);
            y = if port { 330.0 } else { 330.0 };
        }
        let (tx, tw) = if port { (lx, lw) } else { (lx, lw) };
        draw::text_t(&ctx.gfx, F::Hero, t!("menus.log_in"), tx, y, 56.0, 0.02, WHITE, Align::Left);
        draw::text_t(&ctx.gfx, F::UiBold, t!("menus.login.sub"), tx + 2.0, y + 44.0, 18.0, 0.26, acc, Align::Left);
        if !compact {
            let words = format!("{} {}", t!("menus.login.intro1"), t!("menus.login.intro2"));
            for (i, l) in crate::ui::wrap_text(&ctx.gfx, F::Ui, &words, 22.0, 0.02, tw).iter().enumerate().take(3) {
                draw::text_t(&ctx.gfx, F::Ui, l, tx, y + 92.0 + i as f32 * 32.0, 22.0, 0.02, TEXT_DIM, Align::Left);
            }
        }
        let mut fy = if port { y + if compact { 90.0 } else { 200.0 } } else { 60.0 };

        // The fields.
        mui::caption(ctx, t!("menus.login.user"), fx + 4.0, fy);
        let user_r = Rect::new(fx, fy + 16.0, fw, 92.0);
        ctx.ui.text_field_ex(&ctx.gfx, USER_KEY, user_r, "", &mut self.login, &FieldOpts { max_chars: api::LOGIN_MAX, enabled: !busy, scene_keys: true, ..FieldOpts::default() });
        fy += 136.0;
        mui::caption(ctx, t!("menus.login.password"), fx + 4.0, fy);
        let pass_r = Rect::new(fx, fy + 16.0, fw, 92.0);
        ctx.ui.text_field_ex(&ctx.gfx, PASS_KEY, pass_r, "", &mut self.password, &FieldOpts { masked: true, max_chars: api::PASSWORD_MAX, enabled: !busy, scene_keys: true, ..FieldOpts::default() });
        if let Some(f) = self.tab_to.take() {
            ctx.ui.focus = f;
        }
        // Tapping outside the fields closes the keyboard.
        if ctx.ui.pressed && !user_r.contains(ctx.ui.mouse) && !pass_r.contains(ctx.ui.mouse) {
            ctx.ui.focus = 0;
        }
        fy += 124.0;
        let fr = Rect::new(fx + fw - 300.0, fy - 6.0, 300.0, 52.0);
        if mui::tap(ctx, "m_forgot", fr) {
            self.click = Some(Click::Forgot);
        }
        draw::text_t(&ctx.gfx, F::UiBold, t!("menus.login.forgot"), fr.x + fr.w, fr.center().y, 18.0, 0.2, TEXT_DIM, Align::Right);

        // Message (+ RETRY when it makes sense).
        if let Some(m) = &self.msg {
            let k = clamp01(self.msg_t / 0.25);
            let retry = m.retry != Retry::None;
            let mw = if retry { fw - 200.0 } else { fw };
            for (i, l) in crate::ui::wrap_text(&ctx.gfx, F::UiBold, &m.text, 20.0, 0.04, mw).iter().enumerate().take(2) {
                draw::text_t(&ctx.gfx, F::UiBold, l, fx, fy + 60.0 + i as f32 * 28.0, 20.0, 0.04, alpha(m.color, k), Align::Left);
            }
            if retry && mui::button(ctx, "m_retry", Rect::new(fx + fw - 180.0, fy + 40.0, 180.0, 72.0), t!("menus.retry"), false) {
                self.click = Some(Click::Retry);
            }
        }
        fy += if port { 130.0 } else { 100.0 };

        // LOG IN, REGISTER.
        let label = if busy { t!("menus.login.logging_in_dots") } else { t!("menus.log_in") };
        let (lh, rh) = if port { (120.0, 96.0) } else { (96.0, 80.0) };
        if mui::button(ctx, "m_login", Rect::new(fx, fy, fw, lh), label, true) && !busy {
            self.click = Some(Click::LogIn);
        }
        fy += lh + 16.0;
        if mui::button(ctx, "m_register", Rect::new(fx, fy, fw, rh), t!("menus.login.register_phone"), false) {
            self.click = Some(Click::Register);
        }
        fy += rh + 24.0;
        let tr = Rect::new(fx, fy - 10.0, fw, 50.0);
        if mui::tap(ctx, "m_terms", tr) {
            self.click = Some(Click::Terms);
        }
        mui::label(ctx, F::Ui, t!("menus.login.terms_phone"), fx + fw / 2.0, fy + 14.0, 18.0, fw, TEXT_FAINT, Align::Center);
    }
}
