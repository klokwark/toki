//! Settings: audio, gameplay, display, effects, backdrop, controls, style, account and updates,
//! with live-applied changes. Every
//! row works with the mouse, the keyboard (↑ ↓ move, ← → change, Enter) and a controller.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;
use crate::keybinds::{self, Action};

const TABS: [&str; 9] = ["AUDIO", "GAMEPLAY", "DISPLAY", "EFFECTS", "BACKDROP", "CONTROLS", "STYLE", "ACCOUNT", "UPDATES"];
const NTABS: usize = TABS.len();
const TAB_DISPLAY: usize = 2;
const TAB_EFFECTS: usize = 3;
const TAB_BACKDROP: usize = 4;
const TAB_CONTROLS: usize = 5;
const TAB_STYLE: usize = 6;
const TAB_ACCOUNT: usize = 7;
const TAB_UPDATES: usize = 8;

pub struct SettingsScene {
    tab: usize,
    tab_anim: [f32; NTABS],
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
    /// A short message under the tab (text, colour, seconds left).
    msg: Option<(String, Color, f32)>,
    /// Hit-sound pack preview throttle.
    preview_t: f32,
    /// Phones: the rows' scroll.
    m_scroll: super::mui::Scroll,
    pad_tutorial: bool,
    apply_offset: bool,
    /// Key capture ended this frame (its Esc must not also leave Settings).
    capture_ended: bool,
    /// REPORT A BUG (ACCOUNT tab).
    report: Option<super::report::ReportDialog>,
    open_report: bool,
    /// Opened from the pause menu over a song: Esc closes it again instead of going to the
    /// title, and nothing here leaves the song (no menu music, no calibration, no restart).
    overlay: bool,
    /// The overlay was closed (ESC / BACK).
    pub closed: bool,
}

impl SettingsScene {
    pub fn new(_ctx: &mut Ctx) -> SettingsScene {
        // QA: TOKI_SETTINGS_TAB=8 opens UPDATES.
        let tab = std::env::var("TOKI_SETTINGS_TAB").ok().and_then(|v| v.parse::<usize>().ok()).filter(|t| *t < TABS.len()).unwrap_or(0);
        let mut tab_anim = [0.0; NTABS];
        tab_anim[tab] = 1.0;
        SettingsScene {
            tab,
            tab_anim,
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
            m_scroll: Default::default(),
            pad_tutorial: false,
            apply_offset: false,
            capture_ended: false,
            report: None,
            open_report: false,
            overlay: false,
            closed: false,
        }
    }

    /// Settings over a paused song (see `overlay`).
    pub fn overlay(ctx: &mut Ctx) -> SettingsScene {
        let mut s = SettingsScene::new(ctx);
        s.tab = 0;
        s.tab_anim = [0.0; NTABS];
        s.tab_anim[0] = 1.0;
        s.overlay = true;
        ctx.ui.knav_focus = None;
        s
    }

    /// The overlay can't leave the song for another screen: say where to find it instead.
    fn not_here(&mut self, flag: bool) -> bool {
        if flag && self.overlay {
            self.say("AVAILABLE FROM SETTINGS IN THE MAIN MENU", AMBER);
            return false;
        }
        flag
    }

    fn say(&mut self, m: impl Into<String>, c: Color) {
        self.msg = Some((m.into(), c, 3.5));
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
                        self.say("EVERY ACTION NEEDS AT LEAST ONE KEY", AMBER);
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
                self.say("THAT KEY CAN'T BE USED · PICK ANOTHER", AMBER);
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
                            self.say(format!("{} IS THE ONLY KEY FOR {label}", keybinds::label(k)), AMBER);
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
}

impl Scene for SettingsScene {
    fn mobile_ui(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "settings"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        self.preview_t = (self.preview_t - ctx.dt).max(0.0);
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
        let report_key = is_key_pressed(KeyCode::R) || crate::input::pad_pressed(KeyCode::P);
        if std::mem::take(&mut self.open_report) || (self.tab == TAB_ACCOUNT && report_key && !ctx.ui.typing() && self.capture.is_none()) {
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
        if !ctx.ui.typing() {
            let before = self.tab;
            if is_key_pressed(KeyCode::Tab) || is_key_pressed(KeyCode::E) {
                self.tab = (self.tab + 1) % TABS.len();
                ctx.play(Sfx::UiToggle);
            }
            if is_key_pressed(KeyCode::Q) {
                self.tab = (self.tab + TABS.len() - 1) % TABS.len();
                ctx.play(Sfx::UiToggle);
            }
            if self.tab != before && ctx.ui.knav_focus.is_some() {
                ctx.ui.knav_focus = Some(0);
            }
            // Rows: ↑ ↓ (keys, D-pad, stick) move, ← → change, Enter / Space / A press.
            let act = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Space);
            if ctx.ui.knav_update(is_key_pressed(KeyCode::Up), is_key_pressed(KeyCode::Down), is_key_pressed(KeyCode::Left), is_key_pressed(KeyCode::Right), act) {
                ctx.play(Sfx::UiScroll);
            }
        }
        if std::mem::take(&mut self.apply_offset) {
            if let Some(m) = super::offset::apply(ctx) {
                ctx.play(Sfx::UiSelect);
                self.say(format!("AUDIO OFFSET MOVED BY {m:+.0} MS · NOW {:+.0} MS", ctx.settings.audio_offset_ms), MINT);
            }
        }
        let pad_tutorial = std::mem::take(&mut self.pad_tutorial);
        if self.not_here(pad_tutorial) {
            ctx.settings.save();
            if let Some(s) = super::title::start_pad_tutorial(ctx) {
                return Some(s);
            }
            self.say("THE TUTORIAL SONG ISN'T DOWNLOADED YET · TRY AGAIN IN A MOMENT", AMBER);
        }
        if std::mem::take(&mut self.pick_video) {
            let picked = crate::mobile::pick_file("Choose a background video", "Video (H.264 MP4)", &crate::video::EXTS);
            if let Some(p) = picked {
                match crate::video::probe(&p) {
                    Ok((w, h, d)) => {
                        ctx.settings.video_bg = Some(p.to_string_lossy().to_string());
                        ctx.settings.save();
                        self.video_msg = Some(format!("SET: {w}×{h}, {:.0} S (LOOPS WITH THE SONG)", d));
                    }
                    Err(e) => self.video_msg = Some(format!("CAN'T PLAY THAT FILE: {}", e.to_uppercase())),
                }
            }
        }
        for i in 0..TABS.len() {
            self.tab_anim[i] = damp(self.tab_anim[i], if i == self.tab { 1.0 } else { 0.0 }, 14.0, ctx.dt);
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
                return None;
            }
            return Some(Box::new(super::title::Title::with_selection(ctx, 4)));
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
        super::screen_title(ctx, 120.0, 150.0, "SETTINGS", "TUNE YOUR SET");

        // Tabs (left column).
        for (i, name) in TABS.iter().enumerate() {
            let a = self.tab_anim[i];
            let r = Rect::new(120.0, 280.0 + i as f32 * 82.0, 380.0, 66.0);
            let over = r.contains(ctx.ui.mouse);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                if self.tab != i {
                    self.tab = i;
                    ctx.ui.sounds.push(Sfx::UiToggle);
                }
            }
            let g = &ctx.gfx;
            if a > 0.02 {
                draw::skew_grad(Rect::new(r.x, r.y, r.w * a, r.h), 16.0, alpha(acc, 0.9 * a), alpha(acc, 0.05));
            }
            draw::text_t(g, F::Hero, name, r.x + 30.0 + a * 16.0, r.y + r.h / 2.0, 34.0, 0.02, mix(if over { TEXT } else { TEXT_DIM }, WHITE, a), Align::Left);
        }

        // Panel.
        let px = 600.0;
        let pw = (vw - px - 120.0).min(1000.0);
        let y = 290.0;
        let row_h = 62.0;
        let gap = 14.0;
        draw::chamfer(Rect::new(px - 30.0, y - 30.0, pw + 60.0, 700.0), 24.0, alpha(hex(0x0d0a1e), 0.82));
        let (changed, _) = self.draw_tab(ctx, px, pw, y, row_h, gap);
        if changed {
            ctx.apply_settings();
        }
        if let Some((m, c, t)) = &self.msg {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, m, px + 4.0, 290.0 + 700.0 - 54.0, 16.0, 0.1, alpha(*c, clamp01(*t / 0.4)), Align::Left);
        }

        ctx.ui.mouse = real_mouse;
        if let Some(r) = &mut self.report {
            return r.draw(ctx);
        }
        if self.capture.is_none() && !self.capture_ended && ui::esc_back(&mut ctx.ui, &ctx.gfx, "BACK") {
            self.back = true;
        }
        let report_key = if crate::prompts::active() { "P" } else { "R" };
        let hints: &[(&str, &str)] = if self.capture.is_some() {
            &[("ESC", "CANCEL"), ("BACKSPACE", "REMOVE KEY")]
        } else if self.tab == TAB_ACCOUNT {
            &[("Q E", "TAB"), ("↑ ↓", "MOVE"), ("ENTER", "SELECT"), (report_key, "REPORT A BUG"), ("ESC", "SAVE & BACK")]
        } else {
            &[("Q E", "TAB"), ("↑ ↓", "MOVE"), ("← →", "CHANGE"), ("ENTER", "SELECT"), ("ESC", "SAVE & BACK")]
        };
        hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, hints);
    }
}

impl SettingsScene {
    /// The current tab's rows from `y` down, `pw` wide (desktop panel or the phone column).
    /// Returns (something changed, where the rows end).
    fn draw_tab(&mut self, ctx: &mut Ctx, px: f32, pw: f32, mut y: f32, row_h: f32, gap: f32) -> (bool, f32) {
        let acc = ctx.stage.accent;
        let phone = crate::mobile::active();
        let mut changed = false;
        let row = |y: &mut f32| {
            let r = Rect::new(px, *y, pw, row_h);
            *y += row_h + gap;
            r
        };
        let pct = |v: f32| format!("{:.0}%", v * 100.0);
        match self.tab {
            0 => {
                let s = &mut ctx.settings;
                let ui_ = &mut ctx.ui;
                let g = &ctx.gfx;
                changed |= ui_.slider(g, "master", row(&mut y), "MASTER VOLUME", &mut s.master_volume, 0.0, 1.0, 0.05, &pct);
                changed |= ui_.slider(g, "music", row(&mut y), "MUSIC", &mut s.music_volume, 0.0, 1.0, 0.05, &pct);
                changed |= ui_.slider(g, "sfx", row(&mut y), "EFFECTS", &mut s.sfx_volume, 0.0, 1.0, 0.05, &pct);
                if crate::sfx::hit_sounds_available() {
                    changed |= ui_.toggle(g, "hits", row(&mut y), "HIT SOUNDS", &mut s.hit_sounds);
                }
                let names: Vec<&str> = crate::sfx::HIT_PACKS.iter().map(|p| p.1).collect();
                let mut pi = crate::sfx::hit_pack_index(&s.hit_pack);
                if crate::sfx::hit_sounds_available() && ui_.cycle(g, "hitpack", row(&mut y), "HIT SOUND PACK", &names, &mut pi) {
                    s.hit_pack = crate::sfx::HIT_PACKS[pi].0.to_string();
                    ctx.sfx.set_hit_pack(&s.hit_pack);
                    if self.preview_t <= 0.0 {
                        ctx.sfx.preview_pack(&ctx.audio, s.sfx_volume.max(0.3));
                        self.preview_t = 0.6;
                    }
                    changed = true;
                }
                // Window in the background: keep playing, muffle, muffle then mute, or mute.
                let mut bi = (s.background_audio as usize).min(crate::settings::BACKGROUND_AUDIO.len() - 1);
                if !phone && ui_.cycle(g, "bgaudio", row(&mut y), "IN THE BACKGROUND", &crate::settings::BACKGROUND_AUDIO, &mut bi) {
                    s.background_audio = bi as u8;
                    changed = true;
                }
                changed |= ui_.slider(g, "offset", row(&mut y), "AUDIO OFFSET", &mut s.audio_offset_ms, -200.0, 200.0, 1.0, &|v| format!("{:+.0} ms", v));
                let r = row(&mut y);
                if ui_.button(g, "calib", Rect::new(r.x, r.y + 4.0, if phone { pw } else { 420.0 }, r.h - 8.0), "CALIBRATE LATENCY", true) {
                    self.calibrate = true;
                }
                if !phone {
                    draw::text_t(g, F::Ui, "Tap along to a metronome; Toki measures your setup's delay.", r.x + 450.0, r.y + r.h / 2.0, 16.0, 0.02, TEXT_DIM, Align::Left);
                }
            }
            1 => {
                let s = &mut ctx.settings;
                let ui_ = &mut ctx.ui;
                let g = &ctx.gfx;
                changed |= ui_.slider(g, "speed", row(&mut y), "NOTE SPEED", &mut s.note_speed, 0.6, 1.8, 0.05, &|v| format!("{:.2}x", v));
                changed |= ui_.slider(g, "sens", row(&mut y), "MOUSE SENSITIVITY", &mut s.mouse_sensitivity, 0.5, 2.0, 0.05, &|v| format!("{:.2}x", v));
                changed |= ui_.toggle(g, "errbar", row(&mut y), "HIT ERROR BAR", &mut s.hit_error_bar);
                if !phone {
                    changed |= ui_.toggle(g, "blurpause", row(&mut y), "PAUSE WHEN TABBED OUT", &mut s.pause_on_blur);
                }
                // Offset from play data (see offset.rs).
                let r = row(&mut y);
                draw::text_t(g, F::UiBold, "TIMING", r.x + 4.0, r.y + 14.0, 15.0, 0.3, TEXT_DIM, Align::Left);
                match super::offset::suggestion(s) {
                    Some(m) => {
                        let side = if m > 0.0 { "late" } else { "early" };
                        draw::text_t(g, F::UiSemi, &format!("Your smashes land {:.0} ms {side} on average.", m.abs()), r.x + 4.0, r.y + 44.0, 18.0, 0.02, AMBER, Align::Left);
                        if ui_.button(g, "offset_apply", Rect::new(r.x + pw - 330.0, r.y + 4.0, 330.0, r.h - 8.0), &format!("FIX OFFSET ({:+.0} MS)", m), true) {
                            self.apply_offset = true;
                        }
                    }
                    None => {
                        draw::text_t(g, F::Ui, "Toki watches your smash timing and offers an offset fix here when it's off.", r.x + 4.0, r.y + 44.0, 16.0, 0.02, TEXT_DIM, Align::Left);
                    }
                }
                let r = row(&mut y);
                draw::text_t(g, F::Ui, "Keys and the controller: CONTROLS tab.", r.x + 4.0, r.y + r.h / 2.0, 16.0, 0.02, TEXT_DIM, Align::Left);
            }
            TAB_BACKDROP => {
                let s = &mut ctx.settings;
                let ui_ = &mut ctx.ui;
                let g = &ctx.gfx;
                changed |= ui_.toggle(g, "videos", row(&mut y), "BACKGROUND VIDEOS", &mut s.videos);
                changed |= ui_.slider(g, "vdim", row(&mut y), "VIDEO DIMMING", &mut s.video_dim, 0.0, 0.9, 0.05, &pct);
                let r = row(&mut y);
                let name = s
                    .video_bg
                    .as_ref()
                    .and_then(|p| std::path::Path::new(p).file_name().map(|f| f.to_string_lossy().to_uppercase()))
                    .unwrap_or_else(|| "NONE".into());
                draw::text_t(g, F::UiBold, "DEFAULT VIDEO", r.x + 4.0, r.y + 18.0, 15.0, 0.3, TEXT_DIM, Align::Left);
                let shown = draw::fit(g, F::HeroB, &name, 26.0, 0.0, pw - 520.0);
                draw::text_t(g, F::HeroB, &shown, r.x + 4.0, r.y + 48.0, 26.0, 0.0, WHITE, Align::Left);
                if ui_.button(g, "vpick", Rect::new(r.x + pw - 470.0, r.y + 4.0, 260.0, r.h - 8.0), "CHOOSE…", true) {
                    self.pick_video = true;
                }
                if ui_.button(g, "vclear", Rect::new(r.x + pw - 196.0, r.y + 4.0, 196.0, r.h - 8.0), "CLEAR", false) && s.video_bg.is_some() {
                    s.video_bg = None;
                    changed = true;
                }
                let tips = [
                    "Plays behind the stage in songs without their own video.",
                    "Per-song videos: Song Builder → SET VIDEO, or put video.mp4 in the song's folder.",
                    "H.264 MP4 works best; 720p is the sweet spot on older Macs.",
                ];
                for (i, t) in tips.iter().enumerate() {
                    draw::text_t(g, F::Ui, t, px + 4.0, y + 20.0 + i as f32 * 28.0, 16.0, 0.02, TEXT_DIM, Align::Left);
                }
                if let Some(m) = &self.video_msg {
                    draw::text_t(g, F::UiBold, m, px + 4.0, y + 120.0, 16.0, 0.1, acc, Align::Left);
                }
            }
            TAB_CONTROLS if phone => {
                let (c, end) = self.draw_touch_controls(ctx, px, pw, y);
                changed |= c;
                y = end;
            }
            TAB_CONTROLS => changed |= self.draw_controls(ctx, px, pw, y),
            TAB_STYLE => changed |= self.draw_style(ctx, px, pw, y),
            TAB_ACCOUNT => self.draw_account(ctx, px, pw, y),
            TAB_UPDATES => changed |= self.draw_updates(ctx, px, pw, y),
            TAB_DISPLAY => {
                let s = &mut ctx.settings;
                let ui_ = &mut ctx.ui;
                let g = &ctx.gfx;
                if !phone {
                    let mut wm = s.fullscreen as usize;
                    if ui_.cycle(g, "winmode", row(&mut y), "WINDOW", &["WINDOWED", "FULLSCREEN"], &mut wm) {
                        s.fullscreen = wm == 1;
                        crate::window_mode::set_fullscreen(s.fullscreen);
                        changed = true;
                    }
                }
                changed |= render_rows(ui_, g, s, &mut y, &row);
                if !phone {
                    let r = row(&mut y);
                    let key = if cfg!(target_os = "macos") { "Cmd+F" } else { "F11" };
                    draw::text_t(g, F::Ui, &format!("{key} switches fullscreen any time. Fullscreen covers the screen the window is on."), r.x + 4.0, r.y + r.h / 2.0, 16.0, 0.02, TEXT_DIM, Align::Left);
                }
            }
            TAB_EFFECTS => {
                let s = &mut ctx.settings;
                let ui_ = &mut ctx.ui;
                let g = &ctx.gfx;
                let mut q = s.effects as usize;
                if ui_.cycle(g, "fxq", row(&mut y), "EFFECTS QUALITY", &["LOW", "MEDIUM", "HIGH"], &mut q) {
                    s.effects = q as u8;
                    changed = true;
                }
                changed |= ui_.toggle(g, "bloom", row(&mut y), "BLOOM", &mut s.bloom);
                changed |= ui_.toggle(g, "chroma", row(&mut y), "CHROMATIC ABERRATION", &mut s.chromatic);
                changed |= ui_.slider(g, "shake", row(&mut y), "SCREEN SHAKE", &mut s.screen_shake, 0.0, 1.5, 0.05, &pct);
                changed |= ui_.toggle(g, "flashing", row(&mut y), "REDUCE FLASHING", &mut s.reduce_flashing);
                // Phones have no DISPLAY tab: its rows live here.
                if phone {
                    changed |= render_rows(ui_, g, s, &mut y, &row);
                }
            }
            _ => {}
        }
        (changed, y)
    }

    /// CONTROLS tab: keyboard bindings (left) and the controller (right).
    fn draw_controls(&mut self, ctx: &mut Ctx, px: f32, pw: f32, y: f32) -> bool {
        let acc = ctx.stage.accent;
        let mut changed = false;
        let lw = (pw * 0.56).round();
        let rx = px + lw + 40.0;
        let rw = pw - lw - 40.0;
        {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, "KEYBOARD", px + 4.0, y, 15.0, 0.3, TEXT_DIM, Align::Left);
            draw::text_t(g, F::UiBold, "CONTROLLER", rx + 4.0, y, 15.0, 0.3, TEXT_DIM, Align::Left);
        }
        let mut ky = y + 24.0;
        for (a, id, label, _, _) in keybinds::ACTIONS.iter() {
            let keys = keybinds::keys(&ctx.settings, *a);
            let r = Rect::new(px, ky, lw, 58.0);
            {
                let g = &ctx.gfx;
                draw::chamfer(r, 8.0, alpha(BG1, 0.85));
                draw::chamfer_line(r, 8.0, 1.0, alpha(LINE, 0.9));
                draw::text_t(g, F::UiSemi, label, r.x + 20.0, r.y + r.h / 2.0, 18.0, 0.1, TEXT, Align::Left);
            }
            let mut sx = r.x + 186.0;
            let slots = keys.len() + usize::from(keys.len() < keybinds::MAX_KEYS);
            for i in 0..slots {
                let capturing = self.capture == Some((*a, i));
                let text = if capturing {
                    "PRESS A KEY"
                } else if i < keys.len() {
                    keybinds::label(keys[i])
                } else {
                    "+"
                };
                let w = (draw::measure(&ctx.gfx, F::UiBold, text, 15.0, 0.08) + 26.0).max(46.0);
                if sx + w > r.x + r.w - 10.0 {
                    break;
                }
                let pulse = if capturing { 0.6 + 0.4 * (self.t * 8.0).sin().abs() } else { 1.0 };
                let col = mix(BG0, acc, pulse);
                if ctx.ui.chip(&ctx.gfx, &format!("key_{id}_{i}"), Rect::new(sx, r.y + 11.0, w, 36.0), text, capturing, col) {
                    self.capture = Some((*a, i));
                    self.msg = None;
                }
                sx += w + 8.0;
            }
            ky += 66.0;
        }
        if ctx.ui.button(&ctx.gfx, "keys_reset", Rect::new(px, ky + 4.0, 230.0, 52.0), "RESET KEYS", false) {
            ctx.settings.keys.clear();
            changed = true;
            self.say("KEYS RESET TO THE DEFAULTS", MINT);
        }
        {
            let g = &ctx.gfx;
            let tip = if self.capture.is_some() { "Press the new key · ESC cancels · BACKSPACE removes this key" } else { "Pick a key to change it. Esc always pauses." };
            let tip = draw::fit(g, F::Ui, tip, 15.0, 0.02, lw - 4.0);
            draw::text_t(g, F::Ui, &tip, px + 4.0, ky + 84.0, 15.0, 0.02, if self.capture.is_some() { acc } else { TEXT_DIM }, Align::Left);
        }

        // Controller.
        let name = crate::input::pad_name();
        {
            let g = &ctx.gfx;
            match &name {
                Some(n) => {
                    let n = draw::fit(g, F::UiBold, &n.to_uppercase(), 17.0, 0.06, rw - 8.0);
                    draw::text_t(g, F::UiBold, &n, rx + 4.0, y + 36.0, 17.0, 0.06, MINT, Align::Left);
                }
                None => draw::text_t(g, F::UiSemi, "No controller connected", rx + 4.0, y + 36.0, 17.0, 0.04, TEXT_DIM, Align::Left),
            }
        }
        let mut cy = y + 70.0;
        let crow = |cy: &mut f32| {
            let r = Rect::new(rx, *cy, rw, 58.0);
            *cy += 70.0;
            r
        };
        let pct = |v: f32| format!("{:.0}%", v * 100.0);
        {
            let s = &mut ctx.settings;
            let ui_ = &mut ctx.ui;
            let g = &ctx.gfx;
            changed |= ui_.slider(g, "pad_dz", crow(&mut cy), "DEAD ZONE", &mut s.pad_deadzone, 0.0, 0.3, 0.01, &pct);
            changed |= ui_.slider(g, "pad_reach", crow(&mut cy), "REACH", &mut s.pad_reach, 0.6, 1.0, 0.02, &pct);
            let label = if cfg!(target_os = "macos") { "RUMBLE (NOT ON MAC)" } else { "RUMBLE" };
            if ui_.toggle(g, "pad_rumble", crow(&mut cy), label, &mut s.rumble) {
                changed = true;
                if s.rumble {
                    crate::input::rumble(0.6, 160);
                }
            }
        }
        if ctx.ui.button(&ctx.gfx, "pad_tut", Rect::new(rx, cy + 2.0, rw, 54.0), "CONTROLLER TUTORIAL", false) {
            self.pad_tutorial = true;
        }
        let g = &ctx.gfx;
        let lines = ["REACH: how far you push the stick", "to reach the edge of the track.", "Stick = paddle · A smashes · MENU pauses"];
        for (i, l) in lines.iter().enumerate() {
            draw::text_t(g, F::Ui, l, rx + 4.0, cy + 90.0 + i as f32 * 24.0, 15.0, 0.02, TEXT_DIM, Align::Left);
        }
        if changed {
            crate::input::configure(ctx.settings.pad_deadzone, ctx.settings.pad_reach);
            ctx.settings.save();
        }
        changed
    }

    /// STYLE tab: paddle and trail styles, unlocked by S-ranks, with a live preview.
    fn draw_style(&mut self, ctx: &mut Ctx, px: f32, pw: f32, y: f32) -> bool {
        use crate::cosmetics::{self, PADDLES, TRAILS};
        let acc = ctx.stage.accent;
        let ranks = cosmetics::s_ranks(ctx);
        let have = cosmetics::unlocked(ctx);
        let mut changed = false;
        {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, "S-RANKS", px + 4.0, y, 15.0, 0.3, TEXT_DIM, Align::Left);
            draw::text_t(g, F::HeroB, &ranks.to_string(), px + 2.0, y + 44.0, 48.0, 0.0, WHITE, Align::Left);
            let nx = px + 20.0 + draw::measure(g, F::HeroB, &ranks.to_string(), 48.0, 0.0);
            if ctx.dev.unlock_styles {
                draw::text_t(g, F::UiBold, "ALL STYLES UNLOCKED (DEV CONSOLE · UNTIL YOU QUIT)", nx + 16.0, y + 46.0, 15.0, 0.1, MINT, Align::Left);
            } else {
                draw::text_t(g, F::Ui, "An S or SS on a song and difficulty counts once. More S-ranks, more styles.", nx + 16.0, y + 46.0, 16.0, 0.02, TEXT_DIM, Align::Left);
            }
        }
        let pick = |ctx: &mut Ctx, list: &[cosmetics::Style], chosen: &str, key: &str, ry: f32, msg: &mut Option<(String, Color, f32)>| -> Option<String> {
            let active = cosmetics::active(list, chosen, have).id;
            let w = ((pw - 12.0 * (list.len() as f32 - 1.0)) / list.len() as f32).min(180.0);
            let mut out = None;
            for (i, st) in list.iter().enumerate() {
                let r = Rect::new(px + i as f32 * (w + 12.0), ry, w, 54.0);
                let open = st.need <= have;
                let label = if open { st.name.to_string() } else { format!("{} · {}", st.name, st.need) };
                if ctx.ui.chip(&ctx.gfx, &format!("{key}_{}", st.id), r, &label, st.id == active, if open { acc } else { TEXT_FAINT }) {
                    if open {
                        out = Some(st.id.to_string());
                    } else {
                        ctx.play(Sfx::UiError);
                        *msg = Some((format!("{} UNLOCKS AT {} S-RANKS · YOU HAVE {have}", st.name, st.need), AMBER, 3.5));
                    }
                }
                if !open {
                    crate::icons::draw(crate::icons::Icon::Lock, vec2(r.x + r.w - 16.0, r.y + 14.0), 16.0, alpha(TEXT_DIM, 0.8));
                }
            }
            out
        };
        draw::text_t(&ctx.gfx, F::UiBold, "PADDLE", px + 4.0, y + 100.0, 15.0, 0.3, TEXT_DIM, Align::Left);
        let chosen = ctx.settings.paddle_style.clone();
        if let Some(id) = pick(ctx, &PADDLES, &chosen, "paddle", y + 118.0, &mut self.msg) {
            ctx.settings.paddle_style = id;
            changed = true;
        }
        draw::text_t(&ctx.gfx, F::UiBold, "TRAIL", px + 4.0, y + 206.0, 15.0, 0.3, TEXT_DIM, Align::Left);
        let chosen = ctx.settings.trail_style.clone();
        if let Some(id) = pick(ctx, &TRAILS, &chosen, "trail", y + 224.0, &mut self.msg) {
            ctx.settings.trail_style = id;
            changed = true;
        }
        // Preview: the paddle sweeping back and forth on a strip of stage.
        let pr = Rect::new(px, y + 312.0, pw, 300.0);
        let g = &ctx.gfx;
        draw::chamfer(pr, 14.0, alpha(hex(0x07060f), 0.9));
        draw::chamfer_line(pr, 14.0, 1.0, alpha(LINE, 0.8));
        let line_y = pr.y + pr.h * 0.7;
        draw_line(pr.x + 20.0, line_y, pr.x + pr.w - 20.0, line_y, 1.5, alpha(acc, 0.35));
        let paddle = cosmetics::active(&PADDLES, &ctx.settings.paddle_style, have).id;
        let trail = cosmetics::active(&TRAILS, &ctx.settings.trail_style, have).id;
        let span = pr.w * 0.36;
        let pos = |t: f32| pr.x + pr.w / 2.0 + (t * 1.9).sin() * span;
        let t = self.t;
        let half = 70.0;
        let thick = 16.0;
        let l = cosmetics::look(paddle, acc, t, (t * 1.9).sin());
        let pts: Vec<(Vec2, f32, f32)> = (1..8)
            .map(|i| {
                let tt = t - i as f32 / 60.0 * 2.0;
                let v = ((tt * 1.9).cos() * 1.9 * span / 60.0).abs();
                (vec2(pos(tt), line_y), half, (v / 6.0).min(0.45) * (1.0 - i as f32 / 7.0))
            })
            .collect();
        g.additive(true);
        cosmetics::draw_trail(g, trail, &pts, thick, l.glow, t);
        g.additive(false);
        cosmetics::draw_paddle(g, &l, vec2(pos(t), line_y), half, thick, 0.0);
        draw::text_t(g, F::UiBold, "PREVIEW", pr.x + 20.0, pr.y + 26.0, 13.0, 0.3, TEXT_FAINT, Align::Left);
        if changed {
            ctx.settings.save();
        }
        changed
    }

    /// ACCOUNT tab: who is logged in, online / offline, LOG OUT.
    fn draw_account(&mut self, ctx: &mut Ctx, px: f32, pw: f32, y: f32) {
        use crate::online::Status;
        let acc = ctx.stage.accent;
        let st = ctx.account.status;
        let name = match st {
            Status::Online => ctx.account.user.as_ref().map(|u| u.username.clone()),
            Status::Offline => ctx.settings.account_name.clone(),
            _ => None,
        };
        let g = &ctx.gfx;
        draw::text_t(g, F::UiBold, "PLAYER", px + 4.0, y + 14.0, 15.0, 0.3, TEXT_DIM, Align::Left);
        let shown = name.clone().unwrap_or_else(|| "NOT LOGGED IN".into());
        let shown = draw::fit(g, F::HeroB, &shown, 52.0, 0.0, pw - 260.0);
        draw::text_t(g, F::HeroB, &shown, px + 2.0, y + 62.0, 52.0, 0.0, WHITE, Align::Left);
        let (chip, col) = match st {
            Status::Online => ("ONLINE", MINT),
            Status::Offline => ("OFFLINE", AMBER),
            Status::Checking | Status::Idle => ("CHECKING", TEXT_DIM),
            Status::LoggedOut => ("LOGGED OUT", CORAL),
        };
        let cw = draw::measure(g, F::UiBold, chip, 15.0, 0.22) + 30.0;
        let cr = Rect::new(px + pw - cw, y + 30.0, cw, 36.0);
        draw::chamfer(cr, 7.0, alpha(col, 0.16));
        draw::chamfer_line(cr, 7.0, 1.5, col);
        draw::text_t(g, F::UiBold, chip, cr.x + cw / 2.0, cr.y + 18.0, 15.0, 0.22, col, Align::Center);

        let mut ly = y + 120.0;
        if let Some(code) = ctx.account.user.as_ref().and_then(|u| u.friend_code.clone()) {
            draw::text_t(g, F::UiBold, "FRIEND CODE", px + 4.0, ly, 15.0, 0.3, TEXT_DIM, Align::Left);
            draw::text_t(g, F::Mono, &code, px + 190.0, ly, 22.0, 0.0, TEXT, Align::Left);
            ly += 44.0;
        }
        let host = crate::online::api::host_label();
        match st {
            Status::Online => {
                draw::text_t(g, F::Ui, &format!("Connected to {host}. The same login works on the website."), px + 4.0, ly, 16.0, 0.02, TEXT_DIM, Align::Left);
            }
            Status::Offline => {
                draw::text_t(g, F::Ui, &format!("Can't reach {host} right now - you're playing offline; online features are paused."), px + 4.0, ly, 16.0, 0.02, TEXT_DIM, Align::Left);
                draw::text_t(g, F::Ui, "Toki keeps trying in the background.", px + 4.0, ly + 26.0, 16.0, 0.02, TEXT_DIM, Align::Left);
            }
            _ => {}
        }
        let by = y + 250.0;
        let checking = ctx.account.checking();
        match st {
            Status::Online | Status::Offline => {
                if ctx.ui.button(&ctx.gfx, "logout", Rect::new(px, by, 300.0, 64.0), "LOG OUT", false) {
                    self.logout = true;
                }
                if st == Status::Offline {
                    let label = if checking { "CHECKING…" } else { "RECONNECT" };
                    if ctx.ui.button_ex(&ctx.gfx, "reconnect", Rect::new(px + 320.0, by, 300.0, 64.0), label, true, !checking) {
                        ctx.account.start_check();
                    }
                }
                let g = &ctx.gfx;
                draw::text_t(g, F::Ui, &format!("Logging out ends this session on {host}. Scores and settings stay on this computer."), px + 4.0, by + 100.0, 15.0, 0.02, TEXT_FAINT, Align::Left);
            }
            Status::LoggedOut => {
                if ctx.ui.button(&ctx.gfx, "relogin", Rect::new(px, by, 300.0, 64.0), "LOG IN", true) {
                    self.login = true;
                }
            }
            _ => {}
        }
        // Something broken? Straight to the moderators.
        let ry = y + 420.0;
        ui::header(&ctx.gfx, px, ry, pw, "SOMETHING BROKEN?", acc);
        if ctx.ui.button(&ctx.gfx, "report_bug", Rect::new(px, ry + 34.0, 300.0, 64.0), "REPORT A BUG", false) {
            self.open_report = true;
        }
        draw::text_t(&ctx.gfx, F::Ui, "Tell the tokigame.com team what went wrong. You choose if the game log goes with it.", px + 330.0, ry + 66.0, 16.0, 0.02, TEXT_DIM, Align::Left);
        // Discord Rich Presence.
        let dy = ry + 136.0;
        ui::header(&ctx.gfx, px, dy, pw, "DISCORD", acc);
        if ctx.ui.toggle(&ctx.gfx, "discord_presence", Rect::new(px, dy + 34.0, pw, 64.0), "SHOW ACTIVITY ON DISCORD", &mut ctx.settings.discord_presence) {
            ctx.settings.save();
        }
        draw::text_t(&ctx.gfx, F::Ui, "Your Discord profile shows the song you're playing and how it went. Custom songs stay unnamed.", px + 4.0, dy + 122.0, 16.0, 0.02, TEXT_DIM, Align::Left);
    }
}

impl SettingsScene {
    /// UPDATES tab: version, check now, auto-check, beta channel.
    fn draw_updates(&mut self, ctx: &mut Ctx, px: f32, pw: f32, y: f32) -> bool {
        use crate::update::State;
        let mut changed = false;
        let acc = ctx.stage.accent;
        {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, "VERSION", px + 4.0, y + 14.0, 15.0, 0.3, TEXT_DIM, Align::Left);
            draw::text_t(g, F::HeroB, &format!("TOKI {}", crate::update::current_version()), px + 2.0, y + 56.0, 44.0, 0.0, WHITE, Align::Left);
        }
        let status = match &ctx.updater.state {
            State::Idle => (String::new(), TEXT_DIM),
            State::Checking => ("checking…".to_string(), TEXT_DIM),
            State::UpToDate => ("you have the newest version".to_string(), MINT),
            State::Available(r) => (format!("v{} is available", r.version), AMBER),
            State::Downloading(r) => {
                let k = ctx.updater.done.load(std::sync::atomic::Ordering::Relaxed) as f64 / r.asset.size.max(1) as f64;
                (format!("downloading v{} · {:.0}%", r.version, k * 100.0), acc)
            }
            State::Ready(r, _) => (format!("installing v{}…", r.version), acc),
            State::Failed(e) => (e.clone(), CORAL),
        };
        let g = &ctx.gfx;
        let st = draw::fit(g, F::UiBold, &status.0, 16.0, 0.04, pw - 4.0);
        draw::text_t(g, F::UiBold, &st, px + 4.0, y + 100.0, 16.0, 0.04, status.1, Align::Left);
        let mut ry = y + 130.0;
        if let Some(why) = crate::update::disabled_reason() {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, &why.to_uppercase(), px + 4.0, y + 100.0, 16.0, 0.1, TEXT_DIM, Align::Left);
            draw::text_t(g, F::Ui, "This copy doesn't update itself.", px + 4.0, ry + 10.0, 15.0, 0.02, TEXT_DIM, Align::Left);
            return false;
        }
        let busy = ctx.updater.busy();
        let available = matches!(ctx.updater.state, State::Available(_));
        if available {
            if ctx.ui.button(&ctx.gfx, "upd_install", Rect::new(px, ry, 340.0, 60.0), "UPDATE NOW", true) {
                self.install_update = true;
            }
        } else if ctx.ui.button_ex(&ctx.gfx, "upd_check", Rect::new(px, ry, 340.0, 60.0), if busy { "CHECKING…" } else { "CHECK FOR UPDATES" }, true, !busy) {
            self.check_updates = true;
        }
        ry += 90.0;
        let s = &mut ctx.settings;
        changed |= ctx.ui.toggle(&ctx.gfx, "upd_auto", Rect::new(px, ry, pw, 64.0), "CHECK AUTOMATICALLY", &mut s.update_auto_check);
        ry += 80.0;
        if crate::testbuild::ACTIVE {
            // Test builds stay on the pre-release channel: shown, not changeable.
            let g = &ctx.gfx;
            let r = Rect::new(px, ry, pw, 64.0);
            draw::chamfer(r, 12.0, alpha(BG2, 0.6));
            draw::text_t(g, F::UiBold, "PRE-RELEASE UPDATES", r.x + 24.0, r.y + r.h / 2.0, 18.0, 0.12, TEXT, Align::Left);
            draw::text_t(g, F::UiBold, "LOCKED  ·  TEST BUILD", r.x + r.w - 24.0, r.y + r.h / 2.0, 15.0, 0.16, AMBER, Align::Right);
        } else {
            changed |= ctx.ui.toggle(&ctx.gfx, "upd_beta", Rect::new(px, ry, pw, 64.0), "BETA UPDATES", &mut s.update_beta);
        }
        ry += 92.0;
        let g = &ctx.gfx;
        let lines = if crate::testbuild::ACTIVE {
            ["Updates come from tokigame.com and are checked before installing", "(size and SHA-256 checksum). This test build only gets test builds."]
        } else {
            ["Updates come from tokigame.com and are checked before installing", "(size and SHA-256 checksum). Betas may be unstable."]
        };
        for (i, l) in lines.iter().enumerate() {
            draw::text_t(g, F::Ui, l, px + 4.0, ry + i as f32 * 24.0, 15.0, 0.02, TEXT_DIM, Align::Left);
        }
        if changed {
            ctx.settings.save();
        }
        changed
    }
}

/// DISPLAY's quality rows (phones show them under EFFECTS).
fn render_rows(ui_: &mut ui::Ui, g: &crate::gfx::Gfx, s: &mut crate::settings::Settings, y: &mut f32, row: &dyn Fn(&mut f32) -> Rect) -> bool {
    let mut changed = false;
    let caps = [720u32, 900, 1080, 1440];
    let mut ci = caps.iter().position(|c| *c == s.render_cap).unwrap_or(2);
    if ui_.cycle(g, "cap", row(y), "RENDER QUALITY", &["720P", "900P", "1080P", "1440P"], &mut ci) {
        s.render_cap = caps[ci];
        changed = true;
    }
    changed |= ui_.toggle(g, "aa", row(y), "ANTI-ALIASING", &mut s.antialias);
    changed |= ui_.toggle(g, "fps", row(y), "SHOW FPS", &mut s.show_fps);
    changed
}

// ---------------------------------------------------------------- phones

/// Tabs on a phone: no DISPLAY (no window; its rows are under EFFECTS), no BACKDROP (no
/// background videos) and no UPDATES (no self-updater); CONTROLS is the touch controls.
const PHONE_TABS: [usize; 6] = [0, 1, TAB_EFFECTS, TAB_CONTROLS, TAB_STYLE, TAB_ACCOUNT];

impl SettingsScene {
    /// Phones: tabs as big chips (upright: a 3 × 2 grid under the title; sideways: a column on
    /// the left) and the rows in one scrolling column.
    fn draw_mobile(&mut self, ctx: &mut Ctx) {
        use super::mui;
        if !PHONE_TABS.contains(&self.tab) {
            self.tab = 0;
        }
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let port = vh > vw;
        let pad = mui::PAD;
        let acc = ctx.stage.accent;
        let real = ctx.ui.mouse;
        if self.report.is_some() {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        let (tab_w, tab_h) = if port { ((vw - 2.0 * pad - 20.0) / 3.0, 70.0) } else { (300.0, 78.0) };
        let top = if port { 132.0 + 2.0 * (tab_h + 10.0) + 14.0 } else { 132.0 };
        let (cx, cw) = if port { (pad, vw - 2.0 * pad) } else { (pad + tab_w + 28.0, vw - (pad + tab_w + 28.0) - pad) };
        let area = Rect::new(cx, top, cw, vh - top - 20.0);

        // Rows (scroll under the header).
        let y0 = area.y + 12.0 - self.m_scroll.y;
        let (changed, end) = self.draw_tab(ctx, cx, cw, y0, 84.0, 16.0);
        self.m_scroll.update(ctx, area, end - y0 + 60.0);
        if changed {
            ctx.apply_settings();
        }

        // Header: back + title, the tabs.
        mui::mask(ctx, Rect::new(0.0, 0.0, vw, top - 4.0));
        if !port {
            mui::mask(ctx, Rect::new(0.0, 0.0, cx - 8.0, vh));
        }
        if mui::top_bar(ctx, "SETTINGS", "TUNE YOUR SET") && self.capture.is_none() {
            self.back = true;
        }
        for (k, &t) in PHONE_TABS.iter().enumerate() {
            let r = if port {
                Rect::new(pad + (k % 3) as f32 * (tab_w + 10.0), 132.0 + (k / 3) as f32 * (tab_h + 10.0), tab_w, tab_h)
            } else {
                Rect::new(pad, 132.0 + k as f32 * (tab_h + 10.0), tab_w, tab_h)
            };
            if mui::tap(ctx, &format!("m_tab{t}"), r) && self.tab != t {
                self.tab = t;
                self.m_scroll = Default::default();
                ctx.ui.sounds.push(Sfx::UiToggle);
            }
            let on = self.tab == t;
            let name = if t == TAB_CONTROLS { "CONTROLS" } else { TABS[t] };
            draw::chamfer(r, 14.0, if on { acc } else { alpha(BG1, 0.88) });
            if !on {
                draw::chamfer_line(r, 14.0, 1.5, alpha(LINE, 1.0));
            }
            mui::label(ctx, F::Hero, name, r.center().x, r.center().y + 2.0, 26.0, r.w - 16.0, if on { BG0 } else { TEXT_DIM }, Align::Center);
        }
        if let Some((m, c, t)) = &self.msg {
            mui::label(ctx, F::UiBold, m, vw / 2.0, vh - 30.0, 18.0, vw - 2.0 * pad, alpha(*c, clamp01(*t / 0.4)), Align::Center);
        }
        ctx.ui.mouse = real;
        if let Some(r) = &mut self.report {
            r.draw(ctx);
        }
    }

    /// CONTROLS on a phone: which half holds the paddle slider when the phone is sideways.
    fn draw_touch_controls(&mut self, ctx: &mut Ctx, px: f32, pw: f32, mut y: f32) -> (bool, f32) {
        use super::mui;
        let mut changed = false;
        mui::caption(ctx, "SIDEWAYS: SLIDER ON THE", px + 4.0, y + 14.0);
        y += 34.0;
        let sel = ctx.settings.slider_right as usize;
        if let Some(i) = mui::segmented(ctx, "m_side", Rect::new(px, y, pw, 84.0), &["LEFT HALF", "RIGHT HALF"], sel) {
            ctx.settings.slider_right = i == 1;
            changed = true;
        }
        y += 104.0;
        let side = if ctx.settings.slider_right { "left" } else { "right" };
        let lines = [
            format!("The BOUNCE button fills the {side} half: tap it to bounce and smash."),
            "Upright: the slider runs along the bottom, tap anywhere above it to smash.".to_string(),
            "The slider works like a stick: where your thumb is, the paddle is.".to_string(),
        ];
        for l in &lines {
            for w in crate::ui::wrap_text(&ctx.gfx, F::Ui, l, 22.0, 0.02, pw - 8.0) {
                draw::text_t(&ctx.gfx, F::Ui, &w, px + 4.0, y, 22.0, 0.02, TEXT_DIM, Align::Left);
                y += 32.0;
            }
            y += 10.0;
        }
        changed |= ctx.ui.slider(&ctx.gfx, "m_shake", Rect::new(px, y, pw, 84.0), "SCREEN SHAKE", &mut ctx.settings.screen_shake, 0.0, 1.5, 0.05, &|v| format!("{:.0}%", v * 100.0));
        y += 100.0;
        (changed, y)
    }
}
