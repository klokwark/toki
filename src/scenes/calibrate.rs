//! Latency calibration: tap along to a metronome running on the music clock.

use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::audio::{synth_click, MusicOpts, SoundBuffer};
use crate::gfx::draw::{self, Align, F};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

const BPM: f64 = 100.0;
const BEATS: usize = 32;

pub struct Calibrate {
    /// Inside the first-run setup (scenes/onboarding.rs): APPLY or BACK (there: SKIP) set
    /// `done` instead of opening Settings.
    pub onboarding: bool,
    pub done: bool,
    taps: Vec<f32>,
    beat_len: f64,
    applied: Option<f32>,
    back: bool,
    apply: bool,
    flash: f32,
}

fn click_track(rate: u32) -> SoundBuffer {
    let beat = 60.0 / BPM;
    let n = (beat * BEATS as f64 * rate as f64) as usize;
    let mut samples = vec![0.0f32; n * 2];
    let hi = synth_click(1980.0, 0.09, rate);
    let lo = synth_click(1320.0, 0.07, rate);
    for b in 0..BEATS {
        let src = if b % 4 == 0 { &hi } else { &lo };
        let start = (b as f64 * beat * rate as f64) as usize;
        for (i, s) in src.samples.iter().enumerate() {
            if let Some(d) = samples.get_mut(start * 2 + i) {
                *d += s * 0.9;
            }
        }
    }
    SoundBuffer { samples, rate }
}

impl Calibrate {
    pub fn new(ctx: &mut Ctx) -> Calibrate {
        ctx.stop_preview(0.2);
        let buf = Arc::new(click_track(ctx.audio.out_rate));
        let len = buf.duration();
        ctx.audio.play_music(buf, 0.0, MusicOpts { volume: 1.0, fade_in: 0.0, loop_region: Some((0.0, len)), rate: 1.0, seamless: true });
        ctx.audio.set_lowpass(22000.0, 0.0);
        ctx.forget_preview();
        Calibrate { onboarding: false, done: false, taps: Vec::new(), beat_len: 60.0 / BPM, applied: None, back: false, apply: false, flash: 0.0 }
    }

    /// The calibration inside the first-run setup.
    pub fn for_onboarding(ctx: &mut Ctx) -> Calibrate {
        let mut c = Calibrate::new(ctx);
        c.onboarding = true;
        c
    }

    /// The offset APPLY set, if it was pressed.
    pub fn applied(&self) -> Option<f32> {
        self.applied
    }

    fn estimate(&self) -> Option<f32> {
        if self.taps.len() < 6 {
            return None;
        }
        let mut v = self.taps.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let cut = v.len() / 5;
        let core = &v[cut..v.len() - cut];
        Some(core.iter().sum::<f32>() / core.len() as f32)
    }
}

impl Scene for Calibrate {
    fn name(&self) -> &'static str {
        "calibrate"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.flash = (self.flash - ctx.dt * 4.0).max(0.0);
        if self.done {
            return None;
        }
        // Phones: a finger anywhere above the buttons (the raw touch, not the delayed menu tap).
        let touch = crate::mobile::active() && macroquad::input::is_mouse_button_pressed(MouseButton::Left) && ctx.gfx.mouse().y < ctx.gfx.vh * 0.75;
        let tap = is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::J) || is_key_pressed(KeyCode::K) || touch;
        if tap {
            if let Some(t) = ctx.audio.music_time() {
                // Loop wraps every BEATS beats; fold to the nearest beat.
                let ph = (t / self.beat_len).rem_euclid(1.0);
                let d = if ph > 0.5 { ph - 1.0 } else { ph } * self.beat_len;
                if d.abs() < 0.25 {
                    self.taps.push((d * 1000.0) as f32);
                    if self.taps.len() > 24 {
                        self.taps.remove(0);
                    }
                    self.flash = 1.0;
                }
            }
        }
        if (is_key_pressed(KeyCode::Enter) || std::mem::take(&mut self.apply)) && self.estimate().is_some() {
            let e = self.estimate().unwrap().round();
            ctx.settings.audio_offset_ms = e.clamp(-200.0, 200.0);
            ctx.settings.save();
            self.applied = Some(e);
            ctx.play(Sfx::UiSelect);
            // The setup carries on with the new offset.
            if self.onboarding {
                ctx.audio.stop_music(0.2);
                self.done = true;
                return None;
            }
        }
        if is_key_pressed(KeyCode::R) {
            self.taps.clear();
        }
        if std::mem::take(&mut self.back) {
            ctx.audio.stop_music(0.2);
            if self.onboarding {
                self.done = true;
                return None;
            }
            return Some(Box::new(super::settings::SettingsScene::new(ctx)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let how = if crate::mobile::active() { t!("core.calibrate.how_touch") } else { t!("core.calibrate.how") };
        super::screen_title(ctx, 120.0, 150.0, t!("core.calibrate.title"), how);
        let g = &ctx.gfx;
        // Beat ring (drawn with the CURRENT offset applied, so you can check visual sync too).
        let t = ctx.audio.music_time().unwrap_or(0.0) - ctx.settings.audio_offset_ms as f64 / 1000.0;
        let ph = (t / self.beat_len).rem_euclid(1.0) as f32;
        let beat_i = (t / self.beat_len).floor() as i64;
        let pulse = (-ph * 6.0).exp();
        let c = vec2(vw * 0.5, vh * 0.47);
        let downbeat = beat_i.rem_euclid(4) == 0;
        g.additive(true);
        draw::glow_raw(g, c, 260.0 + 60.0 * pulse, alpha(acc, 0.2 + 0.4 * pulse));
        g.additive(false);
        draw::ring(c, 150.0 + 18.0 * pulse, 6.0 + 6.0 * pulse, alpha(if downbeat { WHITE } else { acc }, 0.5 + 0.5 * pulse), 96);
        draw::disc(c, 40.0 + 30.0 * pulse + 20.0 * self.flash, alpha(WHITE, 0.25 + 0.6 * pulse), 48);
        for k in 0..4 {
            let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::FRAC_PI_2;
            let on = beat_i.rem_euclid(4) == k as i64;
            draw::diamond(c + vec2(a.cos(), a.sin()) * 210.0, if on { 16.0 } else { 9.0 }, if on { acc } else { alpha(TEXT_DIM, 0.6) });
        }
        // Tap spread: -150 .. +150 ms.
        let bar = Rect::new(vw * 0.5 - 450.0, vh * 0.78, 900.0, 46.0);
        draw::chamfer(bar, 10.0, alpha(hex(0x0d0a1e), 0.86));
        draw_line(bar.x + bar.w / 2.0, bar.y - 8.0, bar.x + bar.w / 2.0, bar.y + bar.h + 8.0, 2.0, alpha(WHITE, 0.6));
        for (i, ms) in self.taps.iter().enumerate() {
            let x = bar.x + bar.w / 2.0 + (ms / 150.0).clamp(-1.0, 1.0) * bar.w / 2.0;
            let age = (self.taps.len() - i) as f32 / self.taps.len() as f32;
            draw_rectangle(x - 2.0, bar.y + 6.0, 4.0, bar.h - 12.0, alpha(acc, 1.0 - age * 0.7));
        }
        draw::text_t(g, F::UiBold, t!("core.calibrate.early"), bar.x, bar.y - 18.0, 13.0, 0.3, TEXT_DIM, Align::Left);
        draw::text_t(g, F::UiBold, t!("core.calibrate.late"), bar.x + bar.w, bar.y - 18.0, 13.0, 0.3, TEXT_DIM, Align::Right);
        let msg = match self.estimate() {
            Some(e) => tn!("core.calibrate.measured", self.taps.len(), ms = format!("{e:+.0}")),
            None => t!("core.calibrate.keep_tapping", n = self.taps.len()),
        };
        let msg = draw::fit(g, F::Hero, &msg, 30.0, 0.02, vw - 120.0);
        draw::text_t(g, F::Hero, &msg, vw * 0.5, bar.y + 90.0, 30.0, 0.02, WHITE, Align::Center);
        let cur = t!("core.calibrate.current", ms = format!("{:+.0}", ctx.settings.audio_offset_ms));
        draw::text_t(g, F::UiBold, &cur, vw * 0.5, bar.y + 128.0, 15.0, 0.3, if self.applied.is_some() { acc } else { TEXT_DIM }, Align::Center);

        let back = if self.onboarding { t!("core.onboarding.timing.skip_short") } else { t!("core.common.back") };
        if ui::esc_back(&mut ctx.ui, &ctx.gfx, back) {
            self.back = true;
        }
        if self.estimate().is_some() && ui::next_button(&mut ctx.ui, &ctx.gfx, t!("core.calibrate.apply"), acc) {
            self.apply = true;
        }
        hint_bar(&ctx.gfx, vw - 300.0, vh - 56.0, &[("SPACE", t!("core.calibrate.tap")), ("R", t!("core.calibrate.reset"))]);
    }
}
