//! Settings: audio, gameplay and video tabs with live-applied changes.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar};
use crate::util::*;
use macroquad::prelude::*;

const TABS: [&str; 4] = ["AUDIO", "GAMEPLAY", "VIDEO", "BACKDROP"];

pub struct SettingsScene {
    tab: usize,
    tab_anim: [f32; 4],
    t: f32,
    back: bool,
    calibrate: bool,
    pick_video: bool,
    video_msg: Option<String>,
}

impl SettingsScene {
    pub fn new(_ctx: &mut Ctx) -> SettingsScene {
        SettingsScene { tab: 0, tab_anim: [1.0, 0.0, 0.0, 0.0], t: 0.0, back: false, calibrate: false, pick_video: false, video_msg: None }
    }
}

impl Scene for SettingsScene {
    fn name(&self) -> &'static str {
        "settings"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.t += ctx.dt;
        super::title::ensure_menu_music(ctx);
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
        if std::mem::take(&mut self.back) {
            ctx.settings.save();
            return Some(Box::new(super::title::Title::with_selection(ctx, 3)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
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

        if ui::esc_back(&mut ctx.ui, &ctx.gfx, "BACK") {
            self.back = true;
        }
        hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &[("Q E", "TAB"), ("ESC", "SAVE & BACK")]);
    }
}
