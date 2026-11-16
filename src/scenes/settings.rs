//! Settings: audio, gameplay and video tabs with live-applied changes.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

const TABS: [&str; 6] = ["AUDIO", "GAMEPLAY", "VIDEO", "BACKDROP", "ACCOUNT", "UPDATES"];

pub struct SettingsScene {
    tab: usize,
    tab_anim: [f32; 6],
    t: f32,
    back: bool,
    calibrate: bool,
    pick_video: bool,
    video_msg: Option<String>,
    logout: bool,
    login: bool,
    check_updates: bool,
    install_update: bool,
    /// REPORT A BUG (ACCOUNT tab).
    report: Option<super::report::ReportDialog>,
    open_report: bool,
}

impl SettingsScene {
    pub fn new(_ctx: &mut Ctx) -> SettingsScene {
        // QA: TOKI_SETTINGS_TAB=5 opens UPDATES.
        let tab = std::env::var("TOKI_SETTINGS_TAB").ok().and_then(|v| v.parse::<usize>().ok()).filter(|t| *t < TABS.len()).unwrap_or(0);
        let mut tab_anim = [0.0; 6];
        tab_anim[tab] = 1.0;
        SettingsScene { tab, tab_anim, t: 0.0, back: false, calibrate: false, pick_video: false, video_msg: None, logout: false, login: false, check_updates: false, install_update: false, report: None, open_report: false }
    }
}

impl Scene for SettingsScene {
    fn name(&self) -> &'static str {
        "settings"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        super::title::ensure_menu_music(ctx);
        // The bug report dialog has the keyboard while it's open.
        if self.report.as_ref().is_some_and(|r| r.closed()) {
            self.report = None;
        }
        if let Some(r) = &mut self.report {
            r.update(ctx);
            return None;
        }
        let report_key = is_key_pressed(KeyCode::R) || crate::input::pad_pressed(KeyCode::P);
        if std::mem::take(&mut self.open_report) || (self.tab == 4 && report_key && !ctx.ui.typing()) {
            self.report = Some(super::report::ReportDialog::bug(ctx));
            ctx.play(Sfx::UiSelect);
            return None;
        }
        if !ctx.ui.typing() {
            if is_key_pressed(KeyCode::Tab) || is_key_pressed(KeyCode::E) {
                self.tab = (self.tab + 1) % TABS.len();
                ctx.play(Sfx::UiToggle);
            }
            if is_key_pressed(KeyCode::Q) {
                self.tab = (self.tab + TABS.len() - 1) % TABS.len();
                ctx.play(Sfx::UiToggle);
            }
        }
        if std::mem::take(&mut self.pick_video) {
            let picked = rfd::FileDialog::new().add_filter("Video (H.264 MP4)", &crate::video::EXTS).set_title("Choose a background video").pick_file();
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
        if std::mem::take(&mut self.calibrate) {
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
        super::finish_update(ctx);
        if std::mem::take(&mut self.logout) {
            // POST /api/game/logout (errors ignored) + forget the saved token, then log in again.
            ctx.account.logout();
            ctx.settings.save();
            return Some(Box::new(super::login::Login::new(ctx)));
        }
        if std::mem::take(&mut self.login) {
            ctx.settings.save();
            return Some(Box::new(super::login::Login::new(ctx)));
        }
        if std::mem::take(&mut self.back) {
            ctx.settings.save();
            return Some(Box::new(super::title::Title::with_selection(ctx, 4)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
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
            let r = Rect::new(120.0, 290.0 + i as f32 * 96.0, 380.0, 76.0);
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
            draw::text_t(g, F::Hero, name, r.x + 30.0 + a * 16.0, r.y + r.h / 2.0, 40.0, 0.02, mix(if over { TEXT } else { TEXT_DIM }, WHITE, a), Align::Left);
        }

        // Panel.
        let px = 600.0;
        let pw = (vw - px - 120.0).min(1000.0);
        let mut y = 290.0;
        let row_h = 64.0;
        let gap = 16.0;
        {
            let g = &ctx.gfx;
            draw::chamfer(Rect::new(px - 30.0, y - 30.0, pw + 60.0, 640.0), 24.0, alpha(hex(0x0d0a1e), 0.82));
        }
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
                changed |= ui_.toggle(g, "hits", row(&mut y), "HIT SOUNDS", &mut s.hit_sounds);
                changed |= ui_.slider(g, "offset", row(&mut y), "AUDIO OFFSET", &mut s.audio_offset_ms, -200.0, 200.0, 1.0, &|v| format!("{:+.0} ms", v));
                let r = row(&mut y);
                if ui_.button(g, "calib", Rect::new(r.x, r.y + 4.0, 420.0, r.h - 8.0), "CALIBRATE LATENCY", true) {
                    self.calibrate = true;
                }
                draw::text_t(g, F::Ui, "Tap along to a metronome; Toki measures your setup's delay.", r.x + 450.0, r.y + r.h / 2.0, 16.0, 0.02, TEXT_DIM, Align::Left);
            }
            1 => {
                let s = &mut ctx.settings;
                let ui_ = &mut ctx.ui;
                let g = &ctx.gfx;
                changed |= ui_.slider(g, "speed", row(&mut y), "NOTE SPEED", &mut s.note_speed, 0.6, 1.8, 0.05, &|v| format!("{:.2}x", v));
                changed |= ui_.slider(g, "sens", row(&mut y), "MOUSE SENSITIVITY", &mut s.mouse_sensitivity, 0.5, 2.0, 0.05, &|v| format!("{:.2}x", v));
                changed |= ui_.slider(g, "shake", row(&mut y), "SCREEN SHAKE", &mut s.screen_shake, 0.0, 1.5, 0.05, &pct);
                let r = row(&mut y);
                draw::text_t(g, F::Ui, "Keyboard: ← → / A D to move, SHIFT to dash, SPACE / J / K / click to smash.", r.x + 4.0, r.y + r.h / 2.0, 16.0, 0.02, TEXT_DIM, Align::Left);
            }
            3 => {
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
            4 => self.draw_account(ctx, px, pw, y),
            5 => changed |= self.draw_updates(ctx, px, pw, y),
            _ => {
                let s = &mut ctx.settings;
                let ui_ = &mut ctx.ui;
                let g = &ctx.gfx;
                let mut fs = s.fullscreen;
                if ui_.toggle(g, "fullscreen", row(&mut y), "FULLSCREEN", &mut fs) {
                    s.fullscreen = fs;
                    set_fullscreen(fs);
                    changed = true;
                }
                changed |= ui_.toggle(g, "bloom", row(&mut y), "BLOOM", &mut s.bloom);
                let mut q = s.effects as usize;
                if ui_.cycle(g, "fxq", row(&mut y), "EFFECTS QUALITY", &["LOW", "MEDIUM", "HIGH"], &mut q) {
                    s.effects = q as u8;
                    changed = true;
                }
                let caps = [720u32, 900, 1080, 1440];
                let mut ci = caps.iter().position(|c| *c == s.render_cap).unwrap_or(2);
                if ui_.cycle(g, "cap", row(&mut y), "RENDER QUALITY", &["720P", "900P", "1080P", "1440P"], &mut ci) {
                    s.render_cap = caps[ci];
                    changed = true;
                }
                changed |= ui_.toggle(g, "aa", row(&mut y), "ANTI-ALIASING", &mut s.antialias);
                changed |= ui_.toggle(g, "chroma", row(&mut y), "CHROMATIC ABERRATION", &mut s.chromatic);
                changed |= ui_.toggle(g, "fps", row(&mut y), "SHOW FPS", &mut s.show_fps);
            }
        }
        if changed {
            ctx.apply_settings();
        }

        ctx.ui.mouse = real_mouse;
        if let Some(r) = &mut self.report {
            return r.draw(ctx);
        }
        if ui::esc_back(&mut ctx.ui, &ctx.gfx, "BACK") {
            self.back = true;
        }
        if self.tab == 4 {
            let key = if crate::prompts::active() { "P" } else { "R" };
            hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &[("Q E", "TAB"), (key, "REPORT A BUG"), ("ESC", "SAVE & BACK")]);
        } else {
            hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &[("Q E", "TAB"), ("ESC", "SAVE & BACK")]);
        }
    }
}

impl SettingsScene {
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
        changed |= ctx.ui.toggle(&ctx.gfx, "upd_beta", Rect::new(px, ry, pw, 64.0), "BETA UPDATES", &mut s.update_beta);
        ry += 92.0;
        let g = &ctx.gfx;
        let lines = [
            "Updates come from tokigame.com and are checked before installing",
            "(size and SHA-256 checksum). Betas may be unstable.",
        ];
        for (i, l) in lines.iter().enumerate() {
            draw::text_t(g, F::Ui, l, px + 4.0, ry + i as f32 * 24.0, 15.0, 0.02, TEXT_DIM, Align::Left);
        }
        if changed {
            ctx.settings.save();
        }
        changed
    }
}
