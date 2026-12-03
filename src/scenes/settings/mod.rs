//! Settings, laid out like osu!'s: a rail of section icons on the far left (the section in view
//! is lit; a click scrolls there) and one long list with every section, its subsections and
//! rows, scrolling smoothly under a header with a search field. Rows say what they do in a line
//! under their name. Changes apply live.
//!
//! Every row works with the mouse, the keyboard (↑ ↓ move, ← → change, Enter, Q / E jump
//! between sections, typing or Ctrl+F searches) and a controller. Phones get one scrolling column
//! with the sections as chips above it (`draw_mobile`).

mod list;
mod sections;

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::gfx::icons::{self, Icon};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar_fit, FieldOpts};
use crate::util::*;
use list::List;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_down, is_key_pressed};
use crate::keybinds::{self, Action};

/// The sections, in list (and rail) order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sec {
    Audio,
    Gameplay,
    Display,
    Effects,
    Backdrop,
    Controls,
    Style,
    Account,
    Updates,
}

const SECS: [Sec; 9] = [Sec::Audio, Sec::Gameplay, Sec::Display, Sec::Effects, Sec::Backdrop, Sec::Controls, Sec::Style, Sec::Account, Sec::Updates];
const NSEC: usize = SECS.len();

impl Sec {
    fn name(self) -> &'static str {
        match self {
            Sec::Audio => t!("menus.settings.sec.audio"),
            Sec::Gameplay => t!("menus.settings.sec.gameplay"),
            Sec::Display => t!("menus.settings.sec.display"),
            Sec::Effects => t!("menus.settings.sec.effects"),
            Sec::Backdrop => t!("menus.settings.sec.backdrop"),
            Sec::Controls => t!("menus.settings.sec.controls"),
            Sec::Style => t!("menus.settings.sec.style"),
            Sec::Account => t!("menus.settings.sec.account"),
            Sec::Updates => t!("menus.settings.sec.updates"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Sec::Audio => Icon::Headphones,
            Sec::Gameplay => Icon::Paddle,
            Sec::Display => Icon::Monitor,
            Sec::Effects => Icon::Sparkle,
            Sec::Backdrop => Icon::Film,
            Sec::Controls => Icon::Gamepad,
            Sec::Style => Icon::Palette,
            Sec::Account => Icon::User,
            Sec::Updates => Icon::Download,
        }
    }

    /// Phones have no background videos and no self-updater.
    fn on_phone(self) -> bool {
        !matches!(self, Sec::Backdrop | Sec::Updates)
    }
}

/// Width of the icon rail.
const RAIL_W: f32 = 104.0;
/// Height of the panel's header (title and search); the list scrolls under it.
const HEAD_H: f32 = 156.0;
/// The panel's colour.
const PANEL: Color = hex(0x0d0a1e);
/// List scroll per mouse wheel notch.
const WHEEL: f32 = 110.0;
/// The search field's widget key.
const SEARCH: &str = "settings_search";

pub struct SettingsScene {
    t: f32,
    back: bool,
    calibrate: bool,
    pick_video: bool,
    video_msg: Option<String>,
    logout: bool,
    login: bool,
    check_updates: bool,
    install_update: bool,
    /// CONTROLS: waiting for a key for (action, slot); slot == number of keys adds one.
    capture: Option<(Action, usize)>,
    /// A short message at the bottom of the panel (text, colour, seconds left).
    msg: Option<(String, Color, f32)>,
    /// Hit-sound pack preview throttle.
    preview_t: f32,
    /// AUDIO → OUTPUT's test sound.
    sound_test: super::onboarding::SoundTest,
    pad_tutorial: bool,
    apply_offset: bool,
    /// Key capture ended this frame (its click must not also press BACK).
    capture_ended: bool,
    /// REPORT A BUG (ACCOUNT).
    report: Option<super::report::ReportDialog>,
    open_report: bool,
    /// Opened from the pause menu over a song: Esc closes it again instead of going to the
    /// title, and nothing here leaves the song (no menu music, no calibration, no restart).
    overlay: bool,
    /// The overlay was closed (ESC / BACK).
    pub closed: bool,
    /// The search (rows whose label, description or keywords have every word).
    query: String,
    /// The search the list was last laid out for.
    searched: String,
    /// The list's scroll (content y at the top of the view), easing toward `scroll_to`.
    scroll: f32,
    scroll_to: f32,
    /// Dragging the scrollbar: where on the thumb it was grabbed.
    bar_grab: Option<f32>,
    /// As last drawn: where each section starts (content y; None while the search hides it),
    /// the list's height, the view's rect, and each focusable widget's content y.
    sec_y: [Option<f32>; NSEC],
    content_h: f32,
    view: Rect,
    nav_y: Vec<f32>,
    /// The section in view (lit in the rail), and the one last picked in the rail or with Q / E
    /// (it stays lit at the bottom of the list, where a short section can't scroll to the top).
    cur: usize,
    picked: Option<usize>,
    /// The rail's highlight (y, easing toward the current section).
    rail_y: Option<f32>,
    /// Section to show once the list has been laid out (QA: TOKI_SETTINGS_TAB).
    jump: Option<usize>,
    /// Scroll the keyboard focus into view after the next draw.
    reveal: bool,
    /// Phones: the finger scroll, and the section chip just tapped (scroll easing there).
    m_scroll: super::mui::Scroll,
    m_target: Option<f32>,
}

impl SettingsScene {
    pub fn new(_ctx: &mut Ctx) -> SettingsScene {
        // QA: TOKI_SETTINGS_TAB=8 opens at UPDATES; TOKI_SETTINGS_SEARCH=… types a search.
        let jump = std::env::var("TOKI_SETTINGS_TAB").ok().and_then(|v| v.parse::<usize>().ok()).filter(|t| *t < NSEC);
        let query = std::env::var("TOKI_SETTINGS_SEARCH").unwrap_or_default();
        // AUDIO → OUTPUT lists the sound devices: look them up now (it can take a moment).
        crate::audio::device_list(false);
        SettingsScene {
            t: 0.0,
            back: false,
            calibrate: false,
            pick_video: false,
            video_msg: None,
            logout: false,
            login: false,
            check_updates: false,
            install_update: false,
            capture: None,
            msg: None,
            preview_t: 0.0,
            sound_test: Default::default(),
            pad_tutorial: false,
            apply_offset: false,
            capture_ended: false,
            report: None,
            open_report: false,
            overlay: false,
            closed: false,
            searched: query.clone(),
            query,
            scroll: 0.0,
            scroll_to: 0.0,
            bar_grab: None,
            sec_y: [None; NSEC],
            content_h: 0.0,
            view: Rect::new(0.0, 0.0, 0.0, 0.0),
            nav_y: Vec::new(),
            cur: jump.unwrap_or(0),
            picked: None,
            rail_y: None,
            jump,
            reveal: false,
            m_scroll: Default::default(),
            m_target: None,
        }
    }

    /// Settings over a paused song (see `overlay`).
    pub fn overlay(ctx: &mut Ctx) -> SettingsScene {
        let mut s = SettingsScene::new(ctx);
        s.jump = None;
        s.cur = 0;
        s.overlay = true;
        ctx.ui.knav_focus = None;
        s
    }

    /// The overlay can't leave the song for another screen: say where to find it instead.
    fn not_here(&mut self, flag: bool) -> bool {
        if flag && self.overlay {
            self.say(t!("menus.settings.not_here"), AMBER);
            return false;
        }
        flag
    }

    fn say(&mut self, m: impl Into<String>, c: Color) {
        self.msg = Some((m.into(), c, 3.5));
    }

    /// How far the list scrolls.
    fn max_scroll(&self) -> f32 {
        (self.content_h - self.view.h).max(0.0)
    }

    /// The sections the list shows right now (the search can hide some).
    fn shown(&self) -> Vec<usize> {
        (0..NSEC).filter(|i| self.sec_y[*i].is_some()).collect()
    }

    /// The section in view at scroll `s`: the last one whose header has passed the top part of
    /// the view, or the one just picked while the list sits where the pick put it.
    fn current(&self, s: f32) -> usize {
        let shown = self.shown();
        let Some(&first) = shown.first() else { return self.cur };
        let max = self.max_scroll();
        if let Some(p) = self.picked.filter(|p| self.sec_y[*p].is_some()) {
            let at = self.sec_y[p].unwrap_or(0.0).min(max);
            if (s - at).abs() < 2.0 {
                return p;
            }
        }
        if max > 0.0 && s >= max - 1.0 {
            return *shown.last().unwrap_or(&first);
        }
        let probe = s + (self.view.h * 0.3).min(220.0);
        shown.iter().rev().copied().find(|i| self.sec_y[*i].is_some_and(|y| y <= probe)).unwrap_or(first)
    }

    /// QA (TOKI_SETTINGS_TAB): where to scroll to show the section asked for, once the list
    /// has been laid out. Held for a moment: rows above can change height as the account check
    /// lands.
    fn take_jump(&mut self) -> Option<f32> {
        let i = self.jump?;
        if self.t > 0.5 {
            self.jump = None;
        }
        let y = self.sec_y[i]?;
        self.picked = Some(i);
        Some(y.min(self.max_scroll()))
    }

    /// Scroll to section `i` (and move the keyboard focus to its first row).
    fn go_to(&mut self, ctx: &mut Ctx, i: usize) {
        let Some(y) = self.sec_y[i] else { return };
        let to = y.min(self.max_scroll()).max(0.0);
        if ctx.gfx.mobile_ui {
            self.m_target = Some(to);
        } else {
            self.scroll_to = to;
        }
        self.picked = Some(i);
        self.cur = i;
        if ctx.ui.knav_focus.is_some() {
            if let Some(n) = self.nav_y.iter().position(|ny| *ny >= y - 1.0) {
                ctx.ui.knav_focus = Some(n);
            }
        }
    }

    /// Q / E: the previous / next section that's shown.
    fn step_section(&mut self, ctx: &mut Ctx, dir: isize) {
        let shown = self.shown();
        if shown.is_empty() {
            return;
        }
        let pos = shown.iter().position(|i| *i == self.cur).unwrap_or(0) as isize;
        let next = shown[(pos + dir).rem_euclid(shown.len() as isize) as usize];
        self.go_to(ctx, next);
        ctx.play(Sfx::UiToggle);
    }

    /// Where the list is scrolled to (or on its way to).
    fn at(&self, phone: bool) -> f32 {
        if phone {
            self.m_target.unwrap_or(self.m_scroll.y)
        } else {
            self.scroll_to
        }
    }

    /// The first focusable row in view (the keyboard starts there).
    fn first_in_view(&self, phone: bool) -> Option<usize> {
        let top = self.at(phone);
        self.nav_y.iter().position(|y| *y >= top - 1.0).or((!self.nav_y.is_empty()).then_some(0))
    }

    /// Where the list should scroll so the keyboard focus (content y `y`, `h` tall) is in view
    /// with its section or subsection header, or None when it already is.
    fn reveal_target(&self, y: f32, h: f32, at: f32, view_h: f32) -> Option<f32> {
        let sec_top = self.sec_y.iter().flatten().copied().filter(|s| *s <= y).fold(0.0, f32::max);
        let want_top = if y - sec_top < 240.0 { sec_top - 8.0 } else { y - 70.0 };
        if want_top < at {
            Some(want_top.max(0.0))
        } else if y + h + 80.0 > at + view_h {
            Some((y + h + 80.0 - view_h).min(self.max_scroll()))
        } else {
            None
        }
    }

    /// CONTROLS: the next key pressed goes into the slot being captured.
    fn update_capture(&mut self, ctx: &mut Ctx) {
        let Some((a, slot)) = self.capture else { return };
        // Keys meant for something else this frame (a prompt over Settings) aren't bound.
        if crate::input::blocked() {
            return;
        }
        // A controller can't type a key: B cancels.
        if crate::input::pad_pressed(KeyCode::Escape) {
            self.capture = None;
            ctx.play(Sfx::UiBack);
            return;
        }
        let Some(k) = macroquad::input::get_last_key_pressed() else {
            if ctx.ui.pressed || ctx.ui.rpressed {
                self.capture = None;
            }
            return;
        };
        let mut keys = keybinds::keys(&ctx.settings, a);
        match k {
            KeyCode::Escape => {
                self.capture = None;
                ctx.play(Sfx::UiBack);
            }
            KeyCode::Backspace | KeyCode::Delete => {
                if slot < keys.len() {
                    if keys.len() == 1 {
                        ctx.play(Sfx::UiError);
                        self.say(t!("menus.settings.keys_need_one"), AMBER);
                    } else {
                        keys.remove(slot);
                        keybinds::set_keys(&mut ctx.settings, a, &keys);
                        ctx.settings.save();
                        ctx.play(Sfx::UiBack);
                    }
                }
                self.capture = None;
            }
            k if !keybinds::bindable(k) => {
                ctx.play(Sfx::UiError);
                self.say(t!("menus.settings.key_unusable"), AMBER);
            }
            k => {
                // Taken by another action: it moves here (unless it's that action's only key).
                for (other, _, label, _, _) in keybinds::ACTIONS.iter() {
                    if *other == a {
                        continue;
                    }
                    let mut ok = keybinds::keys(&ctx.settings, *other);
                    if ok.contains(&k) {
                        if ok.len() == 1 {
                            ctx.play(Sfx::UiError);
                            self.say(t!("menus.settings.key_only_one", key = keybinds::label(k), action = label), AMBER);
                            self.capture = None;
                            return;
                        }
                        ok.retain(|x| *x != k);
                        keybinds::set_keys(&mut ctx.settings, *other, &ok);
                    }
                }
                let old = keys.get(slot).copied();
                keys.retain(|x| *x != k);
                match old.and_then(|o| keys.iter().position(|x| *x == o)) {
                    Some(i) => keys[i] = k,
                    None => keys.push(k),
                }
                keys.truncate(keybinds::MAX_KEYS);
                keybinds::set_keys(&mut ctx.settings, a, &keys);
                ctx.settings.save();
                ctx.play(Sfx::UiSelect);
                self.capture = None;
            }
        }
    }

    /// Keys while the search field has them: Esc clears it, Enter / ↓ go to the results.
    fn search_keys(&mut self, ctx: &mut Ctx) {
        if is_key_pressed(KeyCode::Escape) {
            if !self.query.is_empty() {
                self.query.clear();
                self.scroll_to = 0.0;
            }
            ctx.ui.focus = 0;
            ctx.play(Sfx::UiBack);
        } else if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::Tab) {
            ctx.ui.focus = 0;
            ctx.ui.knav_focus = self.first_in_view(false);
            self.reveal = true;
        } else if is_key_pressed(KeyCode::Up) {
            ctx.ui.focus = 0;
        }
        // A controller can't type: its shoulder buttons still jump.
        if crate::input::pad_pressed(KeyCode::E) {
            self.step_section(ctx, 1);
        }
        if crate::input::pad_pressed(KeyCode::Q) {
            self.step_section(ctx, -1);
        }
        // A click anywhere else leaves the field (the click still lands).
        if ctx.ui.pressed && !self.search_rect().contains(ctx.ui.mouse) {
            ctx.ui.focus = 0;
        }
    }

    /// Keys while the list has them. True when Settings should close.
    fn list_keys(&mut self, ctx: &mut Ctx) -> bool {
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        let cmd = ctrl || is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper);
        let alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
        let phone = ctx.gfx.mobile_ui;
        // Search: Ctrl+F or "/" (Cmd+F is fullscreen on a Mac), or just type a letter that isn't
        // a shortcut here.
        if !phone {
            if is_key_pressed(KeyCode::Slash) || (ctrl && is_key_pressed(KeyCode::F)) {
                ctx.ui.focus = ui::id(SEARCH);
                ctx.ui.chars.clear();
                return false;
            }
            // Shortcuts don't type (R reports a bug while ACCOUNT is in view).
            let on_account = SECS[self.cur] == Sec::Account;
            let hotkey = [KeyCode::Q, KeyCode::E, KeyCode::Tab].iter().any(|k| is_key_pressed(*k)) || (on_account && is_key_pressed(KeyCode::R));
            let typed: Vec<char> = ctx.ui.chars.iter().copied().filter(|c| c.is_alphanumeric()).collect();
            if !cmd && !alt && !typed.is_empty() && !hotkey {
                ctx.ui.focus = ui::id(SEARCH);
                self.query.extend(typed);
                ctx.ui.chars.clear();
                return false;
            }
            if is_key_pressed(KeyCode::Backspace) && !self.query.is_empty() {
                ctx.ui.focus = ui::id(SEARCH);
                return false;
            }
        }
        if is_key_pressed(KeyCode::Escape) {
            ctx.play(Sfx::UiBack);
            if !self.query.is_empty() {
                self.query.clear();
                self.scroll_to = 0.0;
                return false;
            }
            return true;
        }
        if is_key_pressed(KeyCode::E) || (is_key_pressed(KeyCode::Tab) && !is_key_down(KeyCode::LeftShift) && !is_key_down(KeyCode::RightShift)) {
            self.step_section(ctx, 1);
        } else if is_key_pressed(KeyCode::Q) || is_key_pressed(KeyCode::Tab) {
            self.step_section(ctx, -1);
        }
        // Rows: ↑ ↓ (keys, D-pad, stick) move, ← → change, Enter / Space / A press. The first
        // ↑ / ↓ picks the first row in view.
        let (mut up, mut down) = (is_key_pressed(KeyCode::Up), is_key_pressed(KeyCode::Down));
        if (up || down) && ctx.ui.knav_focus.is_none() {
            ctx.ui.knav_focus = self.first_in_view(phone);
            (up, down) = (false, false);
            self.reveal = true;
            ctx.play(Sfx::UiScroll);
        }
        let act = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Space);
        if ctx.ui.knav_update(up, down, is_key_pressed(KeyCode::Left), is_key_pressed(KeyCode::Right), act) {
            ctx.play(Sfx::UiScroll);
            self.reveal = true;
        }
        false
    }

    /// Where the search field is (desktop).
    fn search_rect(&self) -> Rect {
        let (cx, cw) = (self.view.x + 56.0, self.view.w - 112.0);
        let w = (cw - 430.0).clamp(240.0, 470.0);
        Rect::new(cx + cw - w, 50.0, w, 54.0)
    }
}

impl Scene for SettingsScene {
    fn mobile_ui(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "settings"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static FR: AtomicUsize = AtomicUsize::new(0);
            let f = FR.fetch_add(1, Ordering::Relaxed);
            crate::input::script_clear();
            if let Ok(m) = std::env::var("TMP_MOUSE") {
                let (x, y) = m.split_once(',').unwrap();
                ctx.ui.mouse = vec2(x.parse().unwrap(), y.parse().unwrap());
            }
            if let Ok(spec) = std::env::var("TMP_KEYS") {
                for part in spec.split(',') {
                    let (n, k) = part.split_once(':').unwrap();
                    if n.parse::<usize>().unwrap() == f {
                        use crate::input::script_press as sp;
                        match k {
                            "down" => sp(KeyCode::Down),
                            "up" => sp(KeyCode::Up),
                            "e" => sp(KeyCode::E),
                            "q" => sp(KeyCode::Q),
                            "enter" => sp(KeyCode::Enter),
                            "esc" => sp(KeyCode::Escape),
                            "right" => sp(KeyCode::Right),
                            "left" => sp(KeyCode::Left),
                            "click" => {
                                ctx.ui.pressed = true;
                                ctx.ui.down = true;
                            }
                            s => ctx.ui.chars.extend(s[1..].chars()),
                        }
                    }
                }
            }
        }
        self.t += ctx.dt;
        self.preview_t = (self.preview_t - ctx.dt).max(0.0);
        self.sound_test.tick(ctx);
        if let Some((_, _, t)) = &mut self.msg {
            *t -= ctx.dt;
            if *t <= 0.0 {
                self.msg = None;
            }
        }
        if !self.overlay {
            super::title::ensure_menu_music(ctx);
        }
        // The bug report dialog has the keyboard while it's open.
        if self.report.as_ref().is_some_and(|r| r.closed()) {
            self.report = None;
        }
        if let Some(r) = &mut self.report {
            r.update(ctx);
            return None;
        }
        let searching = ctx.ui.focus == ui::id(SEARCH);
        let report_key = (!searching && is_key_pressed(KeyCode::R)) || crate::input::pad_pressed(KeyCode::P);
        let on_account = SECS[self.cur] == Sec::Account;
        if std::mem::take(&mut self.open_report) || (on_account && report_key && !ctx.ui.typing() && self.capture.is_none()) {
            self.report = Some(super::report::ReportDialog::bug(ctx));
            ctx.play(Sfx::UiSelect);
            return None;
        }
        // Waiting for a key: it gets everything.
        self.capture_ended = false;
        if self.capture.is_some() {
            self.update_capture(ctx);
            self.capture_ended = self.capture.is_none();
            return None;
        }
        if searching {
            self.search_keys(ctx);
        } else if ctx.ui.typing() {
            // Some other text field has the keys: leave them alone.
        } else if self.list_keys(ctx) {
            self.back = true;
        }
        // Wheel and easing (desktop; phones scroll with the finger in draw_mobile).
        if !ctx.gfx.mobile_ui {
            if ctx.ui.wheel != 0.0 && self.view.contains(ctx.ui.mouse) {
                self.scroll_to = (self.scroll_to - ctx.ui.wheel * WHEEL).clamp(0.0, self.max_scroll());
                self.picked = None;
            }
            self.scroll = damp(self.scroll, self.scroll_to, 16.0, ctx.dt);
            if (self.scroll - self.scroll_to).abs() < 0.25 {
                self.scroll = self.scroll_to;
            }
        }
        if std::mem::take(&mut self.apply_offset) {
            if let Some(m) = super::offset::apply(ctx) {
                ctx.play(Sfx::UiSelect);
                self.say(t!("menus.settings.offset_moved", by = format!("{m:+.0}"), now = format!("{:+.0}", ctx.settings.audio_offset_ms)), MINT);
            }
        }
        let pad_tutorial = std::mem::take(&mut self.pad_tutorial);
        if self.not_here(pad_tutorial) {
            ctx.settings.save();
            if let Some(s) = super::title::start_pad_tutorial(ctx) {
                return Some(s);
            }
            self.say(t!("menus.settings.tut_not_yet"), AMBER);
        }
        if std::mem::take(&mut self.pick_video) {
            let picked = crate::mobile::pick_file(t!("menus.settings.video_pick_title"), t!("menus.settings.video_pick_filter"), &crate::video::EXTS);
            if let Some(p) = picked {
                match crate::video::probe(&p) {
                    Ok((w, h, d)) => {
                        ctx.settings.video_bg = Some(p.to_string_lossy().to_string());
                        ctx.settings.save();
                        self.video_msg = Some(t!("menus.settings.video_set", w = w, h = h, secs = format!("{d:.0}")));
                    }
                    Err(e) => self.video_msg = Some(t!("menus.settings.video_bad", why = crate::i18n::upper(&e))),
                }
            }
        }
        let calibrate = std::mem::take(&mut self.calibrate);
        if self.not_here(calibrate) {
            ctx.settings.save();
            return Some(Box::new(super::calibrate::Calibrate::new(ctx)));
        }
        if std::mem::take(&mut self.check_updates) {
            let now = ctx.time as f64;
            ctx.updater.check_now(&ctx.settings, true, now);
        }
        if std::mem::take(&mut self.install_update) {
            ctx.updater.start_download();
        }
        // Installing restarts Toki: not in the middle of a song.
        if !self.overlay {
            super::finish_update(ctx);
        }
        let logout = std::mem::take(&mut self.logout);
        if self.not_here(logout) {
            // POST /api/game/logout (errors ignored) + forget the saved token, then log in again.
            ctx.account.logout();
            ctx.settings.save();
            return Some(Box::new(super::login::Login::new(ctx)));
        }
        let login = std::mem::take(&mut self.login);
        if self.not_here(login) {
            ctx.settings.save();
            return Some(Box::new(super::login::Login::new(ctx)));
        }
        if std::mem::take(&mut self.back) {
            ctx.settings.save();
            if self.overlay {
                self.closed = true;
                ctx.ui.knav_focus = None;
                ctx.ui.focus = 0;
                return None;
            }
            return Some(Box::new(super::title::Title::with_selection(ctx, 4)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        if std::env::var("TMP_ICON_SHEET").is_ok() {
            draw_rectangle(0.0, 0.0, ctx.gfx.vw, ctx.gfx.vh, PANEL);
            let list = [Icon::Headphones, Icon::Music, Icon::Drum, Icon::Monitor, Icon::Sparkle, Icon::Film, Icon::Gamepad, Icon::User, Icon::Download, Icon::Mouse, Icon::Meter, Icon::Sun, Icon::Prism, Icon::Shake, Icon::Vibrate, Icon::Moon, Icon::Paddle, Icon::Bug, Icon::Chat, Icon::Flask, Icon::Logout, Icon::Dash, Icon::Palette, Icon::Speaker];
            for (i, ic) in list.iter().enumerate() {
                let x = 100.0 + (i % 8) as f32 * 220.0;
                let y = 120.0 + (i / 8) as f32 * 300.0;
                icons::draw(*ic, vec2(x, y), 120.0, TEXT);
                icons::draw(*ic, vec2(x, y + 110.0), 34.0, TEXT);
                icons::draw(*ic, vec2(x + 50.0, y + 110.0), 26.0, TEXT_DIM);
                draw::text_t(&ctx.gfx, F::Ui, &format!("{ic:?}"), x, y + 150.0, 18.0, 0.0, TEXT, Align::Center);
            }
            return;
        }
        if ctx.gfx.mobile_ui {
            return self.draw_mobile(ctx);
        }
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let real_mouse = ctx.ui.mouse;
        if self.report.is_some() {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        let mouse = ctx.ui.mouse;
        // Wide enough for one-line descriptions; the stage keeps the rest.
        let pw = (vw - RAIL_W - 340.0).clamp(760.0, 1120.0).min(vw - RAIL_W);
        let panel = Rect::new(RAIL_W, 0.0, pw, vh);
        self.view = Rect::new(panel.x, HEAD_H, panel.w, vh - HEAD_H);
        let (cx, cw) = (panel.x + 56.0, panel.w - 112.0);

        // The panel, with a soft shadow on the stage beside it.
        draw::grad_h(Rect::new(panel.x + panel.w, 0.0, 90.0, vh), alpha(BG0, 0.55), alpha(BG0, 0.0));
        draw_rectangle(panel.x, 0.0, panel.w, vh, alpha(PANEL, 0.97));
        draw_line(panel.x + panel.w, 0.0, panel.x + panel.w, vh, 1.0, alpha(LINE, 0.9));

        // The list. Rows only take the mouse inside the view (not through the header), unless
        // a slider is being dragged out of it.
        if !self.view.contains(mouse) && ctx.ui.active == 0 {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        // A new search starts at the top of its results.
        if self.query != self.searched {
            self.searched = self.query.clone();
            self.scroll_to = 0.0;
            self.picked = None;
        }
        let mut l = List::new(&ctx.gfx, cx, cw, self.view.y + 18.0 - self.scroll, &self.query, acc);
        let changed = self.draw_sections(ctx, &mut l, false);
        ctx.ui.mouse = mouse;
        if changed {
            ctx.apply_settings();
        }
        self.sec_y = l.sec_y;
        self.content_h = l.height() + 80.0;
        self.nav_y = ctx.ui.knav_rects.iter().map(|r| r.y - l.top).collect();
        self.scroll_to = self.scroll_to.clamp(0.0, self.max_scroll());
        if let Some(y) = self.take_jump() {
            self.scroll_to = y;
            self.scroll = y;
        }
        if std::mem::take(&mut self.reveal) {
            if let Some(r) = ctx.ui.knav_focus.and_then(|i| ctx.ui.knav_rects.get(i).copied()) {
                if let Some(to) = self.reveal_target(r.y - l.top, r.h, self.scroll_to, self.view.h) {
                    self.scroll_to = to;
                    self.picked = None;
                }
            }
        }
        self.cur = self.current(self.at(false));
        if l.shown == 0 {
            let g = &ctx.gfx;
            let y = self.view.y + 90.0;
            icons::draw(Icon::Search, vec2(cx + 28.0, y), 34.0, TEXT_DIM);
            draw::text_t(g, F::HeroB, t!("menus.settings.nothing_matches"), cx + 66.0, y, 34.0, 0.02, TEXT, Align::Left);
            let q = draw::fit(g, F::Ui, &t!("menus.settings.nothing_matches_sub", q = self.query.trim()), 17.0, 0.02, cw - 70.0);
            draw::text_t(g, F::Ui, &q, cx + 68.0, y + 42.0, 17.0, 0.02, TEXT_DIM, Align::Left);
        }

        // Header over the list: title and search; the list fades out under it and at the bottom.
        draw_rectangle(panel.x, 0.0, panel.w, HEAD_H, PANEL);
        draw::grad_v(Rect::new(panel.x, HEAD_H, panel.w, 34.0), PANEL, alpha(PANEL, 0.0));
        draw::grad_v(Rect::new(panel.x, vh - 56.0, panel.w, 56.0), alpha(PANEL, 0.0), PANEL);
        super::screen_title(ctx, cx, 72.0, t!("menus.title.settings"), if self.overlay { t!("menus.settings.sub_paused") } else { t!("menus.settings.sub") });
        self.draw_search(ctx);
        self.draw_scrollbar(ctx, panel);

        self.draw_rail(ctx, vh);
        if let Some((m, c, t)) = &self.msg {
            let g = &ctx.gfx;
            let a = clamp01(*t / 0.4);
            let w = draw::measure(g, F::UiBold, m, 16.0, 0.1) + 60.0;
            let r = Rect::new(cx + cw / 2.0 - w / 2.0, vh - 86.0, w, 46.0);
            draw::chamfer(r, 10.0, alpha(BG2, 0.96 * a));
            draw::chamfer_line(r, 10.0, 1.5, alpha(*c, 0.8 * a));
            draw::text_t(g, F::UiBold, m, r.x + w / 2.0, r.y + r.h / 2.0, 16.0, 0.1, alpha(*c, a), Align::Center);
        }

        ctx.ui.mouse = real_mouse;
        if let Some(r) = &mut self.report {
            return r.draw(ctx);
        }
        let report_key = if crate::prompts::active() { "P" } else { "R" };
        let hints: Vec<(&str, &str)> = if self.capture.is_some() {
            vec![("ESC", t!("menus.cancel")), ("BACKSPACE", t!("menus.settings.hint_remove_key"))]
        } else if ctx.ui.focus == ui::id(SEARCH) {
            vec![("↓", t!("menus.settings.hint_results")), ("ESC", t!("menus.select.hint_clear"))]
        } else if !self.query.is_empty() {
            vec![("← →", t!("menus.settings.hint_change")), ("↑ ↓", t!("menus.hint_navigate")), ("Q E", t!("menus.select.drawer.hint_section")), ("ESC", t!("menus.select.pl.clear_search"))]
        } else if SECS[self.cur] == Sec::Account {
            vec![("ENTER", t!("menus.settings.hint_select")), ("↑ ↓", t!("menus.hint_navigate")), ("Q E", t!("menus.select.drawer.hint_section")), (report_key, t!("menus.settings.report_bug")), ("ESC", t!("menus.settings.hint_save_back"))]
        } else {
            vec![("CTRL F", t!("menus.select.hint_search")), ("← →", t!("menus.settings.hint_change")), ("↑ ↓", t!("menus.hint_navigate")), ("Q E", t!("menus.select.drawer.hint_section")), ("ESC", t!("menus.settings.hint_save_back"))]
        };
        let right = panel.x + panel.w;
        hint_bar_fit(&ctx.gfx, vw - 48.0, vh - 46.0, vw - right - 96.0, &hints);
    }
}

impl SettingsScene {
    /// Every section in order (phones leave some out). True when a setting changed.
    fn draw_sections(&mut self, ctx: &mut Ctx, l: &mut List, phone: bool) -> bool {
        let mut changed = false;
        for s in SECS {
            if phone && !s.on_phone() {
                continue;
            }
            l.section(s);
            changed |= match s {
                Sec::Audio => self.audio(ctx, l, phone),
                Sec::Gameplay => self.gameplay(ctx, l, phone),
                Sec::Display => self.display(ctx, l, phone),
                Sec::Effects => self.effects(ctx, l),
                Sec::Backdrop => self.backdrop(ctx, l),
                Sec::Controls if phone => self.touch(ctx, l),
                Sec::Controls => self.controls(ctx, l),
                Sec::Style => self.style(ctx, l),
                Sec::Account => {
                    self.account(ctx, l);
                    false
                }
                Sec::Updates => self.updates(ctx, l),
            };
        }
        changed
    }

    /// The search field in the header, with a clear button while it has text.
    fn draw_search(&mut self, ctx: &mut Ctx) {
        let sr = self.search_rect();
        let focused = ctx.ui.focus == ui::id(SEARCH);
        let clear = Rect::new(sr.x + sr.w - 46.0, sr.y + 8.0, 38.0, 38.0);
        if !self.query.is_empty() {
            let over = clear.contains(ctx.ui.mouse);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.query.clear();
                self.scroll_to = 0.0;
                ctx.ui.sounds.push(Sfx::UiBack);
            }
        }
        let ph = if focused { "" } else { t!("menus.settings.search") };
        ctx.ui.text_field_ex(&ctx.gfx, SEARCH, sr, "", &mut self.query, &FieldOpts { max_chars: 40, placeholder: ph, scene_keys: true, ..FieldOpts::default() });
        let g = &ctx.gfx;
        if self.query.is_empty() {
            icons::draw(Icon::Search, vec2(sr.x + sr.w - 28.0, sr.y + sr.h / 2.0), 24.0, alpha(TEXT_DIM, 0.9));
            if !focused && !crate::prompts::active() {
                draw::text_t(g, F::UiBold, "CTRL+F", sr.x + sr.w - 52.0, sr.y + sr.h / 2.0, 13.0, 0.12, alpha(TEXT_DIM, 0.7), Align::Right);
            }
        } else {
            let over = clear.contains(ctx.ui.mouse);
            icons::draw(Icon::Close, clear.center(), 20.0, if over { TEXT } else { TEXT_DIM });
        }
    }

    /// A thin scrollbar on the panel's right edge (drag the thumb, or click the track to jump).
    fn draw_scrollbar(&mut self, ctx: &mut Ctx, panel: Rect) {
        let max = self.max_scroll();
        if max <= 0.0 {
            self.bar_grab = None;
            return;
        }
        let track = Rect::new(panel.x + panel.w - 18.0, self.view.y + 12.0, 6.0, self.view.h - 24.0);
        let th = (track.h * self.view.h / self.content_h).max(48.0);
        let ty = track.y + (track.h - th) * (self.scroll / max);
        let thumb = Rect::new(track.x, ty, track.w, th);
        let hit = Rect::new(track.x - 8.0, track.y, track.w + 16.0, track.h);
        let m = ctx.ui.mouse;
        if ctx.ui.pressed && !ctx.ui.consumed && hit.contains(m) {
            ctx.ui.consumed = true;
            self.bar_grab = Some(if thumb.contains(vec2(thumb.x, m.y)) { m.y - ty } else { th / 2.0 });
        }
        if !ctx.ui.down {
            self.bar_grab = None;
        }
        if let Some(gy) = self.bar_grab {
            let k = clamp01((m.y - gy - track.y) / (track.h - th).max(1.0));
            self.scroll_to = k * max;
            self.scroll = self.scroll_to;
            self.picked = None;
        }
        let lit = ctx.ui.anim(ui::id("settings_bar"), hit.contains(m) || self.bar_grab.is_some(), 12.0);
        draw::chamfer(track, 3.0, alpha(LINE, 0.35));
        draw::chamfer(thumb, 3.0, alpha(mix(TEXT_FAINT, ctx.stage.accent, lit), 0.6 + 0.4 * lit));
    }

    /// The icon rail: BACK on top, then one icon per section (the one in view lit, a label on
    /// hover; a click scrolls there).
    fn draw_rail(&mut self, ctx: &mut Ctx, vh: f32) {
        let acc = ctx.stage.accent;
        let m = ctx.ui.mouse;
        draw_rectangle(0.0, 0.0, RAIL_W, vh, alpha(BG0, 0.98));
        draw_line(RAIL_W, 0.0, RAIL_W, vh, 1.0, alpha(LINE, 0.9));

        // BACK (Esc is handled in update: it clears a search first).
        let br = Rect::new(10.0, 16.0, RAIL_W - 20.0, 88.0);
        let over = br.contains(m);
        if over {
            ctx.ui.hot = ui::id("settings_back");
        }
        let h = ctx.ui.anim(ui::id("settings_back"), over, 14.0);
        if over && ctx.ui.pressed && !ctx.ui.consumed && !self.capture_ended {
            ctx.ui.consumed = true;
            ctx.ui.sounds.push(Sfx::UiBack);
            self.back = true;
        }
        {
            let g = &ctx.gfx;
            if h > 0.01 {
                draw::chamfer(br, 10.0, alpha(BG2, 0.8 * h));
            }
            let c = mix(TEXT_DIM, TEXT, h);
            let cx = RAIL_W / 2.0;
            if crate::prompts::active() {
                crate::prompts::draw(g, crate::prompts::Glyph::B, cx - 14.0, br.y + 32.0, 16.0, 0.6 + 0.4 * h);
            } else {
                let kw = draw::keycap_width(g, "ESC", 15.0);
                draw::keycap(g, cx - kw / 2.0, br.y + 32.0, "ESC", 15.0, c);
            }
            let back = draw::fit(g, F::UiBold, t!("menus.back"), 15.0, 0.2, br.w - 8.0);
            draw::text_t(g, F::UiBold, &back, cx, br.y + 66.0, 15.0, 0.2, c, Align::Center);
            draw_line(22.0, 122.0, RAIL_W - 22.0, 122.0, 1.0, alpha(LINE, 0.9));
        }

        // Sections.
        let top = 138.0;
        let cell = ((vh - top - 24.0) / NSEC as f32).min(86.0);
        let want = top + self.cur as f32 * cell;
        let ry = match self.rail_y {
            Some(y) => damp(y, want, 16.0, ctx.dt),
            None => want,
        };
        self.rail_y = Some(ry);
        draw::chamfer(Rect::new(12.0, ry + 6.0, RAIL_W - 24.0, cell - 12.0), 12.0, alpha(acc, 0.16));
        draw::poly(&[vec2(0.0, ry + 14.0), vec2(4.0, ry + 18.0), vec2(4.0, ry + cell - 18.0), vec2(0.0, ry + cell - 14.0)], acc);
        let mut tip = None;
        for (i, s) in SECS.iter().enumerate() {
            let r = Rect::new(0.0, top + i as f32 * cell, RAIL_W, cell);
            let on = self.sec_y[i].is_some();
            let over = on && r.contains(m);
            let key = format!("settings_rail{i}");
            if over {
                ctx.ui.hot = ui::id(&key);
                tip = Some((s.name(), r.center().y));
            }
            let h = ctx.ui.anim(ui::id(&key), over, 14.0);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                ctx.ui.sounds.push(Sfx::UiToggle);
                self.go_to(ctx, i);
            }
            let lit = ctx.ui.anim(ui::id(&key) ^ 1, i == self.cur, 12.0);
            let col = if !on { alpha(TEXT_FAINT, 0.45) } else { mix(mix(TEXT_DIM, TEXT, h), mix(acc, WHITE, 0.25), lit) };
            icons::draw(s.icon(), r.center(), 34.0 + 3.0 * h, col);
        }
        if let Some((name, y)) = tip {
            let g = &ctx.gfx;
            let w = draw::measure(g, F::UiBold, name, 16.0, 0.2) + 36.0;
            let r = Rect::new(RAIL_W + 10.0, y - 21.0, w, 42.0);
            draw::poly(&[vec2(r.x - 8.0, y), vec2(r.x, y - 8.0), vec2(r.x, y + 8.0)], BG2);
            draw::chamfer(r, 8.0, BG2);
            draw::chamfer_line(r, 8.0, 1.0, alpha(acc, 0.7));
            draw::text_t(g, F::UiBold, name, r.x + w / 2.0, y, 16.0, 0.2, TEXT, Align::Center);
        }
    }
}

// ---------------------------------------------------------------- phones

impl SettingsScene {
    /// Phones: the back button and title on top, the sections as icon chips (upright: a row
    /// under the title; sideways: a column on the left), and every row in one scrolling column.
    fn draw_mobile(&mut self, ctx: &mut Ctx) {
        use super::mui;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let port = vh > vw;
        let pad = mui::PAD;
        let acc = ctx.stage.accent;
        let real = ctx.ui.mouse;
        if self.report.is_some() {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        let secs: Vec<usize> = (0..NSEC).filter(|i| SECS[*i].on_phone()).collect();
        let n = secs.len() as f32;
        let (chip, top, cx, cw) = if port {
            let c = ((vw - 2.0 * pad - (n - 1.0) * 8.0) / n).min(96.0);
            (c, 132.0 + c + 18.0, pad, vw - 2.0 * pad)
        } else {
            let c = ((vh - 128.0 - 16.0 - (n - 1.0) * 8.0) / n).min(84.0);
            (c, 124.0, pad + c + 24.0, vw - (pad + c + 24.0) - pad)
        };
        let area = Rect::new(cx, top, cw, vh - top);
        self.view = area;
        // A tapped chip eases the list there (a finger on the list stops it).
        if let Some(t) = self.m_target {
            if ctx.ui.down {
                self.m_target = None;
            } else {
                self.m_scroll.y = damp(self.m_scroll.y, t, 12.0, ctx.dt);
                if (self.m_scroll.y - t).abs() < 1.0 {
                    self.m_scroll.y = t;
                    self.m_target = None;
                }
            }
        }

        let mouse = ctx.ui.mouse;
        if !area.contains(mouse) && ctx.ui.active == 0 {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        let mut l = List::new(&ctx.gfx, cx, cw, area.y + 14.0 - self.m_scroll.y, "", acc);
        let changed = self.draw_sections(ctx, &mut l, true);
        ctx.ui.mouse = mouse;
        self.m_scroll.update(ctx, area, l.height() + 60.0);
        if changed {
            ctx.apply_settings();
        }
        self.sec_y = l.sec_y;
        self.content_h = l.height() + 60.0;
        self.nav_y = ctx.ui.knav_rects.iter().map(|r| r.y - l.top).collect();
        if let Some(y) = self.take_jump() {
            self.m_scroll.y = y;
        }
        if std::mem::take(&mut self.reveal) {
            if let Some(r) = ctx.ui.knav_focus.and_then(|i| ctx.ui.knav_rects.get(i).copied()) {
                self.m_target = self.reveal_target(r.y - l.top, r.h, self.m_scroll.y, area.h).or(self.m_target);
            }
        }
        self.cur = self.current(self.at(true));

        // Header: back + title, the section chips.
        mui::mask(ctx, Rect::new(0.0, 0.0, vw, top - 4.0));
        if !port {
            mui::mask(ctx, Rect::new(0.0, 0.0, cx - 8.0, vh));
        }
        if mui::top_bar(ctx, t!("menus.title.settings"), t!("menus.settings.sub")) && self.capture.is_none() {
            self.back = true;
        }
        for (k, &i) in secs.iter().enumerate() {
            let r = if port {
                Rect::new(pad + k as f32 * (chip + 8.0), 132.0, chip, chip)
            } else {
                Rect::new(pad, 128.0 + k as f32 * (chip + 8.0), chip, chip)
            };
            if mui::tap(ctx, &format!("m_sec{i}"), r) {
                ctx.ui.sounds.push(Sfx::UiToggle);
                self.go_to(ctx, i);
            }
            let on = self.cur == i;
            draw::chamfer(r, 14.0, if on { acc } else { alpha(BG1, 0.88) });
            if !on {
                draw::chamfer_line(r, 14.0, 1.5, alpha(LINE, 1.0));
            }
            icons::draw(SECS[i].icon(), r.center(), chip * 0.46, if on { BG0 } else { TEXT_DIM });
        }
        if let Some((m, c, t)) = &self.msg {
            mui::label(ctx, F::UiBold, m, vw / 2.0, vh - 30.0, 18.0, vw - 2.0 * pad, alpha(*c, clamp01(*t / 0.4)), Align::Center);
        }
        ctx.ui.mouse = real;
        if let Some(r) = &mut self.report {
            r.draw(ctx);
        }
    }
}
