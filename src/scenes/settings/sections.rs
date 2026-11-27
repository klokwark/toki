//! What's in each settings section: its subsections and rows, with the line under each row
//! that says what it does.

use super::list::{it, List};
use super::SettingsScene;
use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::icons::{self, Icon};
use crate::keybinds::{self, Action};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, RowCtl, RowText};
use crate::util::*;
use macroquad::prelude::*;

fn pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

fn times(v: f32) -> String {
    format!("{v:.2}x")
}

/// The IN THE BACKGROUND row's line for each choice (`settings::background_audio_names`).
fn background_desc(i: usize) -> String {
    match i {
        0 => t!("menus.settings.bg_keep_desc").into(),
        1 => t!("menus.settings.bg_muffle_desc").into(),
        2 => t!("menus.settings.bg_muffle_mute_desc", s = format!("{:.0}", crate::settings::BACKGROUND_MUTE_AFTER)),
        _ => t!("menus.settings.bg_mute_desc").into(),
    }
}

/// CONTROLS: each action's icon and line.
fn action_row(a: Action) -> (Icon, &'static str) {
    match a {
        Action::Left => (Icon::Left, t!("menus.settings.act_left")),
        Action::Right => (Icon::Right, t!("menus.settings.act_right")),
        Action::Smash => (Icon::Bolt, t!("menus.settings.act_smash")),
        Action::Dash => (Icon::Dash, t!("menus.settings.act_dash")),
        Action::Pause => (Icon::Pause, t!("menus.settings.act_pause")),
    }
}

impl SettingsScene {
    pub(super) fn audio(&mut self, ctx: &mut Ctx, l: &mut List, phone: bool) -> bool {
        let mut changed = false;
        l.sub(t!("menus.settings.sub_volume"));
        {
            let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
            changed |= l.slider(ui_, g, "master", &it(Icon::Speaker, t!("menus.settings.master"), t!("menus.settings.master_desc"), "sound loud quiet"), &mut s.master_volume, 0.0, 1.0, 0.05, &pct);
            changed |= l.slider(ui_, g, "music", &it(Icon::Music, t!("menus.settings.music"), t!("menus.settings.music_desc"), "volume"), &mut s.music_volume, 0.0, 1.0, 0.05, &pct);
            changed |= l.slider(ui_, g, "sfx", &it(Icon::Wave, t!("menus.settings.sfx"), t!("menus.settings.sfx_desc"), "sfx volume"), &mut s.sfx_volume, 0.0, 1.0, 0.05, &pct);
        }
        // Which speakers or headphones (desktop; phones play on what the system picks).
        if !phone {
            changed |= self.audio_output(ctx, l);
        }
        if crate::sfx::hit_sounds_available() {
            l.sub(t!("menus.settings.sub_hit_sounds"));
            let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
            changed |= l.toggle(ui_, g, "hits", &it(Icon::Drum, t!("menus.settings.hit_sounds"), t!("menus.settings.hit_sounds_desc"), "hitsounds"), &mut s.hit_sounds);
            let names: Vec<&str> = crate::sfx::HIT_PACKS.iter().map(|p| p.1).collect();
            let mut pi = crate::sfx::hit_pack_index(&s.hit_pack);
            if l.cycle(ui_, g, "hitpack", &it(Icon::Layers, t!("menus.settings.hit_pack"), t!("menus.settings.hit_pack_desc"), "hitsounds kit"), &names, &mut pi) {
                s.hit_pack = crate::sfx::HIT_PACKS[pi].0.to_string();
                ctx.sfx.set_hit_pack(&s.hit_pack);
                if self.preview_t <= 0.0 {
                    ctx.sfx.preview_pack(&ctx.audio, s.sfx_volume.max(0.3));
                    self.preview_t = 0.6;
                }
                changed = true;
            }
        }
        l.sub(t!("menus.settings.sub_timing"));
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        let offset = it(Icon::Clock, t!("menus.settings.offset"), t!("menus.settings.offset_desc"), "latency delay sync");
        changed |= l.slider(ui_, g, "offset", &offset, &mut s.audio_offset_ms, -200.0, 200.0, 1.0, &|v| format!("{v:+.0} ms"));
        let calib = it(Icon::Metronome, t!("menus.settings.calibrate"), t!("menus.settings.calibrate_desc"), "latency lag delay sync offset");
        if l.button(ui_, g, "calib", &calib, t!("menus.settings.calibrate_btn"), true, true) {
            self.calibrate = true;
        }
        // Offset from play data (see offset.rs).
        match super::super::offset::suggestion(s) {
            Some(m) => {
                let ms = format!("{:.0}", m.abs());
                let desc = if m > 0.0 { t!("menus.settings.fix_late", ms = ms) } else { t!("menus.settings.fix_early", ms = ms) };
                if l.button(ui_, g, "offset_apply", &it(Icon::Wand, t!("menus.settings.fix"), &desc, "suggestion"), &t!("menus.settings.fix_btn", ms = format!("{m:+.0}")), true, true) {
                    self.apply_offset = true;
                }
            }
            None => {
                l.text_row(ui_, g, &it(Icon::Wand, t!("menus.settings.fix"), t!("menus.settings.fix_desc"), "suggestion"), RowCtl::None);
            }
        }
        if !phone {
            l.sub(t!("menus.settings.sub_background"));
            let names = crate::settings::background_audio_names();
            let mut bi = (s.background_audio as usize).min(names.len() - 1);
            let desc = background_desc(bi);
            if l.cycle(ui_, g, "bgaudio", &it(Icon::Duplicate, t!("menus.settings.game_sound"), &desc, "alt tab focus minimize mute muffle"), &names, &mut bi) {
                s.background_audio = bi as u8;
                changed = true;
            }
        }
        changed
    }

    /// AUDIO → OUTPUT: the device (the same list as the first-run setup) and a test sound. The
    /// output moves right away; if the device won't open now it's used from the next start.
    fn audio_output(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        let mut changed = false;
        l.sub(t!("core.onboarding.audio.settings_sub"));
        let (list, default) = crate::audio::device_list(false).unwrap_or_default();
        let cur = ctx.settings.audio_device.clone();
        let default_label = match &default {
            Some(d) => format!("{}  ·  {d}", crate::i18n::upper(t!("core.onboarding.audio.default"))),
            None => crate::i18n::upper(t!("core.onboarding.audio.default")),
        };
        let mut names: Vec<String> = vec![default_label];
        names.extend(list.iter().cloned());
        // A saved device that isn't plugged in still shows (it comes back when it is).
        if !cur.is_empty() && !list.contains(&cur) {
            names.push(cur.clone());
        }
        let opts: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let mut idx = if cur.is_empty() { 0 } else { names.iter().skip(1).position(|n| *n == cur).map(|i| i + 1).unwrap_or(0) };
        let (ui_, g) = (&mut ctx.ui, &ctx.gfx);
        let row = it(Icon::Headphones, t!("core.onboarding.audio.settings_row"), t!("core.onboarding.audio.settings_desc"), "device speakers headphones output sound card");
        if l.cycle(ui_, g, "audio_device", &row, &opts, &mut idx) {
            let name = if idx == 0 { String::new() } else { names[idx].clone() };
            let shown = crate::i18n::upper(if idx == 0 { t!("core.onboarding.audio.default") } else { name.as_str() });
            ctx.settings.audio_device = name.clone();
            changed = true;
            match ctx.audio.set_device(&name) {
                Ok(()) => {
                    self.say(t!("core.onboarding.audio.switched", device = &shown), MINT);
                    self.sound_test.start();
                }
                Err(e) => {
                    elog!("[settings] output {shown}: {e}");
                    self.say(t!("core.onboarding.audio.restart", device = &shown), AMBER);
                }
            }
            // Plugged in something new? The next look at the list has it.
            crate::audio::device_list(true);
        }
        let (ui_, g) = (&mut ctx.ui, &ctx.gfx);
        let test = it(Icon::Speaker, t!("core.onboarding.audio.settings_test"), t!("core.onboarding.audio.settings_test_desc"), "left right stereo check");
        if l.button(ui_, g, "audio_test", &test, t!("core.onboarding.audio.test_btn"), false, true) {
            self.sound_test.start();
        }
        changed
    }

    pub(super) fn gameplay(&mut self, ctx: &mut Ctx, l: &mut List, phone: bool) -> bool {
        let mut changed = false;
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        l.sub(t!("menus.settings.sub_notes"));
        let speed = it(Icon::Speed, t!("menus.settings.note_speed"), t!("menus.settings.note_speed_desc"), "scroll approach");
        changed |= l.slider(ui_, g, "speed", &speed, &mut s.note_speed, 0.6, 1.8, 0.05, &times);
        l.sub(t!("menus.settings.sub_mouse"));
        let sens = it(Icon::Mouse, t!("menus.settings.sens"), t!("menus.settings.sens_desc"), "speed");
        changed |= l.slider(ui_, g, "sens", &sens, &mut s.mouse_sensitivity, 0.5, 2.0, 0.05, &times);
        l.sub(t!("menus.settings.sub_feedback"));
        let bar = it(Icon::Meter, t!("menus.settings.error_bar"), t!("menus.settings.error_bar_desc"), "timing accuracy");
        changed |= l.toggle(ui_, g, "errbar", &bar, &mut s.hit_error_bar);
        if !phone {
            l.sub(t!("menus.settings.sub_focus"));
            let keys = if cfg!(target_os = "macos") { "Cmd+Tab" } else { "Alt+Tab" };
            let desc = t!("menus.settings.blur_pause_desc", keys = keys);
            changed |= l.toggle(ui_, g, "blurpause", &it(Icon::Pause, t!("menus.settings.blur_pause"), &desc, "focus alt tab"), &mut s.pause_on_blur);
        }
        changed
    }

    pub(super) fn display(&mut self, ctx: &mut Ctx, l: &mut List, phone: bool) -> bool {
        let mut changed = false;
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        // The language: the system's, or one of ours (each named in itself).
        l.sub(t!("core.settings.language"));
        let names: Vec<&str> = std::iter::once(t!("core.settings.language_auto")).chain(crate::i18n::Lang::ALL.iter().map(|x| x.native())).collect();
        let mut li = crate::i18n::Lang::from_code(&s.language).and_then(|x| crate::i18n::Lang::ALL.iter().position(|y| *y == x)).map(|i| i + 1).unwrap_or(0);
        let lang = it(Icon::Text, t!("core.settings.language"), t!("core.settings.language_desc"), "language sprache язык langue idioma język dil 言語 english deutsch русский français español polski türkçe 日本語");
        if l.cycle(ui_, g, "lang", &lang, &names, &mut li) {
            s.language = if li == 0 { String::new() } else { crate::i18n::Lang::ALL[li - 1].code().to_string() };
            crate::i18n::apply(&s.language);
            changed = true;
        }
        if !phone {
            l.sub(t!("menus.settings.sub_window"));
            let key = if cfg!(target_os = "macos") { "Cmd+F" } else { "F11" };
            let desc = t!("menus.settings.window_mode_desc", key = key);
            let mut wm = s.fullscreen as usize;
            if l.cycle(ui_, g, "winmode", &it(Icon::Monitor, t!("menus.settings.window_mode"), &desc, "fullscreen windowed borderless"), &[t!("menus.settings.windowed"), t!("menus.settings.fullscreen")], &mut wm) {
                s.fullscreen = wm == 1;
                crate::window_mode::set_fullscreen(s.fullscreen);
                changed = true;
            }
        }
        l.sub(t!("menus.settings.sub_quality"));
        let caps = [720u32, 900, 1080, 1440];
        let mut ci = caps.iter().position(|c| *c == s.render_cap).unwrap_or(2);
        let res = it(Icon::Grid, t!("menus.settings.render"), t!("menus.settings.render_desc"), "resolution performance fps");
        if l.cycle(ui_, g, "cap", &res, &["720P", "900P", "1080P", "1440P"], &mut ci) {
            s.render_cap = caps[ci];
            changed = true;
        }
        changed |= l.toggle(ui_, g, "aa", &it(Icon::Shape, t!("menus.settings.aa"), t!("menus.settings.aa_desc"), "aa msaa fxaa"), &mut s.antialias);
        changed |= l.toggle(ui_, g, "fps", &it(Icon::Chart, t!("menus.settings.fps"), t!("menus.settings.fps_desc"), "performance"), &mut s.show_fps);
        changed
    }

    pub(super) fn effects(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        let mut changed = false;
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        l.sub(t!("menus.settings.sub_intensity"));
        let mut q = s.effects as usize;
        let quality = it(Icon::Particles, t!("menus.settings.fx_quality"), t!("menus.settings.fx_quality_desc"), "performance");
        if l.cycle(ui_, g, "fxq", &quality, &[t!("menus.settings.low"), t!("menus.settings.medium"), t!("menus.settings.high")], &mut q) {
            s.effects = q as u8;
            changed = true;
        }
        changed |= l.toggle(ui_, g, "bloom", &it(Icon::Sun, t!("menus.settings.bloom"), t!("menus.settings.bloom_desc"), "glow"), &mut s.bloom);
        changed |= l.toggle(ui_, g, "chroma", &it(Icon::Prism, t!("menus.settings.chroma"), t!("menus.settings.chroma_desc"), "chroma rgb"), &mut s.chromatic);
        l.sub(t!("menus.settings.sub_comfort"));
        changed |= l.slider(ui_, g, "shake", &it(Icon::Shake, t!("menus.settings.shake"), t!("menus.settings.shake_desc"), "camera"), &mut s.screen_shake, 0.0, 1.5, 0.05, &pct);
        let calm = it(Icon::Eye, t!("menus.settings.flashing"), t!("menus.settings.flashing_desc"), "photosensitivity epilepsy accessibility");
        changed |= l.toggle(ui_, g, "flashing", &calm, &mut s.reduce_flashing);
        changed
    }

    pub(super) fn backdrop(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        let mut changed = false;
        let acc = ctx.stage.accent;
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        l.sub(t!("menus.settings.sub_videos"));
        changed |= l.toggle(ui_, g, "videos", &it(Icon::Film, t!("menus.settings.videos"), t!("menus.settings.videos_desc"), "video"), &mut s.videos);
        changed |= l.slider(ui_, g, "vdim", &it(Icon::Moon, t!("menus.settings.video_dim"), t!("menus.settings.video_dim_desc"), "dim brightness"), &mut s.video_dim, 0.0, 0.9, 0.05, &pct);
        l.sub(t!("menus.settings.sub_default_video"));
        let name = s
            .video_bg
            .as_ref()
            .and_then(|p| std::path::Path::new(p).file_name().map(|f| crate::i18n::upper(&f.to_string_lossy())))
            .unwrap_or_else(|| t!("menus.settings.none").into());
        let row = it(Icon::Folder, &name, t!("menus.settings.default_video_desc"), "video mp4 file default");
        if let Some((r, lines)) = l.row(g, &row, RowCtl::Wide) {
            let lit = ui_.anim(ui::id("vrow"), ui_.hover(r), 14.0);
            ui_.row_text(g, r, &RowText { icon: Some(Icon::Folder), label: &name, desc: &lines, ctl: RowCtl::Wide }, lit);
            let ctl = ui::row_ctl(g, r, RowCtl::Wide);
            let (cy, bw) = (ctl.y + ctl.h / 2.0, ctl.w * 0.56);
            if ui_.button(g, "vpick", Rect::new(ctl.x, cy - 24.0, bw - 14.0, 48.0), t!("menus.settings.choose"), true) {
                self.pick_video = true;
            }
            if ui_.button(g, "vclear", Rect::new(ctl.x + bw, cy - 24.0, ctl.w - bw - 14.0, 48.0), t!("menus.select.hint_clear"), false) && s.video_bg.is_some() {
                s.video_bg = None;
                changed = true;
            }
        }
        if let Some(m) = &self.video_msg {
            l.note(g, m, "video", acc);
        }
        l.note(g, t!("menus.settings.video_note"), "video", TEXT_DIM);
        changed
    }

    /// CONTROLS: keyboard bindings and the controller.
    pub(super) fn controls(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        let acc = ctx.stage.accent;
        let mut changed = false;
        l.sub(t!("menus.settings.sub_keyboard"));
        for (a, id, label, _, _) in keybinds::ACTIONS.iter() {
            let (icon, desc) = action_row(*a);
            let label = *label;
            let Some((r, lines)) = l.row(&ctx.gfx, &it(icon, label, desc, "key bind rebind keyboard"), RowCtl::Wide) else { continue };
            let keys = keybinds::keys(&ctx.settings, *a);
            let lit = ctx.ui.anim(ui::id(id) ^ 0x6b, ctx.ui.hover(r) || self.capture.is_some_and(|c| c.0 == *a), 14.0);
            ctx.ui.row_text(&ctx.gfx, r, &RowText { icon: Some(icon), label, desc: &lines, ctl: RowCtl::Wide }, lit);
            let ctl = ui::row_ctl(&ctx.gfx, r, RowCtl::Wide);
            let mut sx = ctl.x;
            let slots = keys.len() + usize::from(keys.len() < keybinds::MAX_KEYS);
            for i in 0..slots {
                let capturing = self.capture == Some((*a, i));
                let text = if capturing {
                    t!("menus.settings.press_key")
                } else if i < keys.len() {
                    keybinds::label(keys[i])
                } else {
                    "+"
                };
                let w = (draw::measure(&ctx.gfx, F::UiBold, text, 15.0, 0.08) + 26.0).max(46.0);
                if sx + w > ctl.x + ctl.w + 4.0 {
                    break;
                }
                let pulse = if capturing { 0.6 + 0.4 * (self.t * 8.0).sin().abs() } else { 1.0 };
                let col = mix(BG0, acc, pulse);
                if ctx.ui.chip(&ctx.gfx, &format!("key_{id}_{i}"), Rect::new(sx, ctl.y + ctl.h / 2.0 - 18.0, w, 36.0), text, capturing, col) {
                    self.capture = Some((*a, i));
                    self.msg = None;
                }
                sx += w + 8.0;
            }
        }
        if l.button(&mut ctx.ui, &ctx.gfx, "keys_reset", &it(Icon::Undo, t!("menus.settings.reset_keys"), t!("menus.settings.reset_keys_desc"), "default bind"), t!("menus.settings.reset"), false, true) {
            ctx.settings.keys.clear();
            changed = true;
            self.say(t!("menus.settings.keys_were_reset"), MINT);
        }
        if self.capture.is_some() {
            l.note(&ctx.gfx, t!("menus.settings.keys_capture_note"), "key bind", acc);
        } else {
            l.note(&ctx.gfx, t!("menus.settings.keys_note"), "key bind", TEXT_DIM);
        }

        l.sub(t!("menus.settings.sub_controller"));
        let status = it(Icon::Gamepad, t!("menus.settings.controller"), t!("menus.settings.controller_desc"), "gamepad pad xbox playstation joystick");
        if let Some(r) = l.text_row(&mut ctx.ui, &ctx.gfx, &status, RowCtl::Small) {
            let g = &ctx.gfx;
            let ctl = ui::row_ctl(g, r, RowCtl::Small);
            let (text, col) = match crate::input::pad_name() {
                Some(n) => (n.to_uppercase(), MINT),
                None => (t!("menus.settings.not_connected").to_string(), TEXT_DIM),
            };
            let text = draw::fit(g, F::UiBold, &text, 16.0, 0.08, ctl.w);
            draw::text_t(g, F::UiBold, &text, ctl.x + ctl.w - 6.0, r.y + r.h / 2.0, 16.0, 0.08, col, Align::Right);
        }
        {
            let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
            changed |= l.slider(ui_, g, "pad_dz", &it(Icon::Ring, t!("menus.settings.dead_zone"), t!("menus.settings.dead_zone_desc"), "stick drift"), &mut s.pad_deadzone, 0.0, 0.3, 0.01, &pct);
            changed |= l.slider(ui_, g, "pad_reach", &it(Icon::Stretch, t!("menus.settings.reach"), t!("menus.settings.reach_desc"), "stick range"), &mut s.pad_reach, 0.6, 1.0, 0.02, &pct);
            let desc = if cfg!(target_os = "macos") { t!("menus.settings.rumble_mac") } else { t!("menus.settings.rumble_desc") };
            if l.toggle(ui_, g, "pad_rumble", &it(Icon::Vibrate, t!("menus.settings.rumble"), desc, "vibration force feedback"), &mut s.rumble) {
                changed = true;
                if s.rumble {
                    crate::input::rumble(0.6, 160);
                }
            }
            let tut = it(Icon::Test, t!("menus.settings.pad_tutorial"), t!("menus.settings.pad_tutorial_desc"), "learn help");
            if l.button(ui_, g, "pad_tut", &tut, t!("menus.settings.start"), false, true) {
                self.pad_tutorial = true;
            }
        }
        if changed {
            crate::input::configure(ctx.settings.pad_deadzone, ctx.settings.pad_reach);
            ctx.settings.save();
        }
        changed
    }

    /// CONTROLS on a phone: which half holds the paddle slider when the phone is sideways.
    pub(super) fn touch(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        use super::super::mui;
        let mut changed = false;
        l.sub(t!("menus.settings.sub_touch"));
        l.text_row(&mut ctx.ui, &ctx.gfx, &it(Icon::Paddle, t!("menus.settings.slider_side"), t!("menus.settings.slider_side_desc"), "touch thumb left right"), RowCtl::None);
        if let Some(r) = l.item(&ctx.gfx, 84.0, &["slider side left right half touch"]) {
            let sel = ctx.settings.slider_right as usize;
            if let Some(i) = mui::segmented(ctx, "m_side", r, &[t!("menus.settings.left_half"), t!("menus.settings.right_half")], sel) {
                ctx.settings.slider_right = i == 1;
                changed = true;
            }
        }
        let bounce = if ctx.settings.slider_right { t!("menus.settings.bounce_left") } else { t!("menus.settings.bounce_right") };
        l.note(&ctx.gfx, bounce, "touch", TEXT_DIM);
        l.note(&ctx.gfx, t!("menus.settings.touch_upright"), "touch", TEXT_DIM);
        l.note(&ctx.gfx, t!("menus.settings.touch_stick"), "touch", TEXT_DIM);
        changed
    }

    /// STYLE: paddle and trail styles, unlocked by S-ranks, with a live preview.
    pub(super) fn style(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        use crate::cosmetics::{self, PADDLES, TRAILS};
        let acc = ctx.stage.accent;
        let ranks = cosmetics::s_ranks(ctx);
        let have = cosmetics::unlocked(ctx);
        let k = ui::row_k(&ctx.gfx);
        let mut changed = false;
        let desc = if ctx.dev.unlock_styles {
            "All styles unlocked (dev console, until you quit)."
        } else {
            t!("menus.settings.s_ranks_desc")
        };
        if let Some(r) = l.text_row(&mut ctx.ui, &ctx.gfx, &it(Icon::Star, t!("menus.title.s_ranks"), desc, "unlock rank"), RowCtl::Small) {
            let ctl = ui::row_ctl(&ctx.gfx, r, RowCtl::Small);
            draw::text_t(&ctx.gfx, F::HeroB, &ranks.to_string(), ctl.x + ctl.w - 6.0, r.y + r.h / 2.0, 44.0 * k, 0.0, WHITE, Align::Right);
        }
        // A row of chips per list (two rows when they don't fit).
        let pick = |ctx: &mut Ctx, l: &mut List, list: &[cosmetics::Style], chosen: &str, key: &str, msg: &mut Option<(String, Color, f32)>| -> Option<String> {
            let active = cosmetics::active(list, chosen, have).id;
            let n = list.len();
            let per = if (l.w - 12.0 * (n as f32 - 1.0)) / n as f32 >= 150.0 * k { n } else { n.div_ceil(2) };
            let ch = 54.0 * k;
            let rows = n.div_ceil(per);
            let words = list.iter().map(|s| s.name).collect::<Vec<_>>().join(" ");
            let r = l.item(&ctx.gfx, rows as f32 * (ch + 10.0) - 10.0, &[key, "style skin unlock", words.as_str()])?;
            let w = ((r.w - 12.0 * (per as f32 - 1.0)) / per as f32).min(200.0 * k);
            let mut out = None;
            for (i, st) in list.iter().enumerate() {
                let cr = Rect::new(r.x + (i % per) as f32 * (w + 12.0), r.y + (i / per) as f32 * (ch + 10.0), w, ch);
                let open = st.need <= have;
                let label = if open { st.name.to_string() } else { format!("{} · {}", st.name, st.need) };
                if ctx.ui.chip(&ctx.gfx, &format!("{key}_{}", st.id), cr, &label, st.id == active, if open { acc } else { TEXT_FAINT }) {
                    if open {
                        out = Some(st.id.to_string());
                    } else {
                        ctx.play(Sfx::UiError);
                        *msg = Some((t!("menus.settings.style_locked", name = st.name, need = st.need, have = have), AMBER, 3.5));
                    }
                }
                if !open {
                    crate::icons::draw(crate::icons::Icon::Lock, vec2(cr.x + cr.w - 16.0, cr.y + 14.0), 16.0, alpha(TEXT_DIM, 0.8));
                }
            }
            out
        };
        l.sub(t!("menus.settings.sub_paddle"));
        let chosen = ctx.settings.paddle_style.clone();
        if let Some(id) = pick(ctx, l, &PADDLES, &chosen, "paddle", &mut self.msg) {
            ctx.settings.paddle_style = id;
            changed = true;
        }
        l.sub(t!("menus.settings.sub_trail"));
        let chosen = ctx.settings.trail_style.clone();
        if let Some(id) = pick(ctx, l, &TRAILS, &chosen, "trail", &mut self.msg) {
            ctx.settings.trail_style = id;
            changed = true;
        }
        // Preview: the paddle sweeping back and forth on a strip of stage.
        l.sub(t!("menus.settings.sub_preview"));
        if let Some(pr) = l.item(&ctx.gfx, 230.0 * k, &["preview paddle trail style"]) {
            let g = &ctx.gfx;
            draw::chamfer(pr, 14.0, alpha(BG0, 0.9));
            draw::chamfer_line(pr, 14.0, 1.0, alpha(LINE, 0.8));
            let line_y = pr.y + pr.h * 0.66;
            draw_line(pr.x + 20.0, line_y, pr.x + pr.w - 20.0, line_y, 1.5, alpha(acc, 0.35));
            let paddle = cosmetics::active(&PADDLES, &ctx.settings.paddle_style, have).id;
            let trail = cosmetics::active(&TRAILS, &ctx.settings.trail_style, have).id;
            let span = pr.w * 0.36;
            let pos = |t: f32| pr.x + pr.w / 2.0 + (t * 1.9).sin() * span;
            let t = self.t;
            let half = 70.0 * k;
            let thick = 16.0 * k;
            let look = cosmetics::look(paddle, acc, t, (t * 1.9).sin());
            let pts: Vec<(Vec2, f32, f32)> = (1..8)
                .map(|i| {
                    let tt = t - i as f32 / 60.0 * 2.0;
                    let v = ((tt * 1.9).cos() * 1.9 * span / 60.0).abs();
                    (vec2(pos(tt), line_y), half, (v / 6.0).min(0.45) * (1.0 - i as f32 / 7.0))
                })
                .collect();
            g.additive(true);
            cosmetics::draw_trail(g, trail, &pts, thick, look.glow, t);
            g.additive(false);
            cosmetics::draw_paddle(g, &look, vec2(pos(t), line_y), half, thick, 0.0);
        }
        if changed {
            ctx.settings.save();
        }
        changed
    }

    /// ACCOUNT: who is logged in, online / offline, log out, report a bug, Discord.
    pub(super) fn account(&mut self, ctx: &mut Ctx, l: &mut List) {
        use crate::online::Status;
        let k = ui::row_k(&ctx.gfx);
        let st = ctx.account.status;
        let name = match st {
            Status::Online => ctx.account.user.as_ref().map(|u| u.username.clone()),
            Status::Offline => ctx.settings.account_name.clone(),
            _ => None,
        };
        let host = crate::online::api::host_label();
        l.sub(t!("menus.settings.sub_player"));
        let shown = name.unwrap_or_else(|| t!("menus.select.drawer.logged_out").into());
        let line = match st {
            Status::Online => t!("menus.settings.acc_online", host = host),
            Status::Offline => t!("menus.settings.acc_offline", host = host),
            Status::LoggedOut => t!("menus.settings.acc_logged_out").to_string(),
            Status::Checking | Status::Idle => t!("menus.settings.acc_checking", host = host),
        };
        let lines = ui::row_lines(&ctx.gfx, l.w, &line, RowCtl::Small);
        if let Some(r) = l.item(&ctx.gfx, (64.0 + 22.0 * lines.len() as f32) * k + 14.0, &[&shown, &line, "player name profile login account online"]) {
            let g = &ctx.gfx;
            let (tx, _) = ui::row_text_col(g, r, RowCtl::Small);
            let ctl = ui::row_ctl(g, r, RowCtl::Small);
            icons::draw(Icon::User, vec2(r.x + 31.0 * k, r.y + 30.0 * k), 30.0 * k, ctx.stage.accent);
            let big = draw::fit(g, F::HeroB, &shown, 40.0 * k, 0.0, ctl.x - tx - 20.0);
            draw::text_t(g, F::HeroB, &big, tx, r.y + 30.0 * k, 40.0 * k, 0.0, WHITE, Align::Left);
            for (i, s) in lines.iter().enumerate() {
                draw::text_t(g, F::Ui, s, tx, r.y + (68.0 + 22.0 * i as f32) * k, 16.0 * k, 0.02, TEXT_DIM, Align::Left);
            }
            let (chip, col) = match st {
                Status::Online => (t!("menus.select.online"), MINT),
                Status::Offline => (t!("menus.title.offline"), AMBER),
                Status::Checking | Status::Idle => (t!("menus.settings.chip_checking"), TEXT_DIM),
                Status::LoggedOut => (t!("menus.settings.chip_logged_out"), CORAL),
            };
            let cw = draw::measure(g, F::UiBold, chip, 15.0 * k, 0.22) + 30.0 * k;
            let cr = Rect::new(ctl.x + ctl.w - cw - 6.0, r.y + 12.0 * k, cw, 36.0 * k);
            draw::chamfer(cr, 7.0, alpha(col, 0.16));
            draw::chamfer_line(cr, 7.0, 1.5, col);
            draw::text_t(g, F::UiBold, chip, cr.x + cw / 2.0, cr.y + cr.h / 2.0, 15.0 * k, 0.22, col, Align::Center);
        }
        if let Some(code) = ctx.account.user.as_ref().and_then(|u| u.friend_code.clone()) {
            if let Some(r) = l.text_row(&mut ctx.ui, &ctx.gfx, &it(Icon::Link, t!("menus.settings.friend_code"), t!("menus.settings.friend_code_desc"), "friends code"), RowCtl::Small) {
                let ctl = ui::row_ctl(&ctx.gfx, r, RowCtl::Small);
                draw::text_t(&ctx.gfx, F::Mono, &code, ctl.x + ctl.w - 6.0, r.y + r.h / 2.0, 24.0 * k, 0.0, TEXT, Align::Right);
            }
        }
        let checking = ctx.account.checking();
        let (ui_, g) = (&mut ctx.ui, &ctx.gfx);
        match st {
            Status::Online | Status::Offline => {
                if st == Status::Offline {
                    let label = if checking { t!("menus.checking") } else { t!("menus.reconnect") };
                    if l.button(ui_, g, "reconnect", &it(Icon::Loop, t!("menus.reconnect"), &t!("menus.settings.reconnect_desc", host = host), "online offline"), label, true, !checking) {
                        ctx.account.start_check();
                    }
                }
                let desc = t!("menus.settings.logout_desc", host = host);
                if l.button(ui_, g, "logout", &it(Icon::Logout, t!("menus.settings.log_out"), &desc, "sign out account"), t!("menus.settings.log_out"), false, true) {
                    self.logout = true;
                }
            }
            Status::LoggedOut => {
                if l.button(ui_, g, "relogin", &it(Icon::Unlock, t!("menus.log_in"), &t!("menus.settings.login_desc", host = host), "sign in account"), t!("menus.log_in"), true, true) {
                    self.login = true;
                }
            }
            _ => {}
        }
        // Something broken? Straight to the moderators.
        l.sub(t!("menus.settings.sub_broken"));
        let bug = it(Icon::Bug, t!("menus.settings.report_bug"), t!("menus.settings.report_bug_desc"), "help problem crash feedback");
        if l.button(ui_, g, "report_bug", &bug, t!("menus.report"), false, true) {
            self.open_report = true;
        }
        // Discord Rich Presence.
        l.sub("DISCORD");
        let discord = it(Icon::Chat, t!("menus.settings.discord"), t!("menus.settings.discord_desc"), "rich presence status");
        if l.toggle(ui_, g, "discord_presence", &discord, &mut ctx.settings.discord_presence) {
            ctx.settings.save();
        }
    }

    /// UPDATES: version, check now, auto-check, beta channel.
    pub(super) fn updates(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        use crate::update::State;
        let mut changed = false;
        let acc = ctx.stage.accent;
        let (status, scol) = match &ctx.updater.state {
            State::Idle => (t!("menus.settings.upd_idle").to_string(), TEXT_DIM),
            State::Checking => (t!("menus.settings.upd_checking").to_string(), TEXT_DIM),
            State::UpToDate => (t!("menus.settings.upd_latest").to_string(), MINT),
            State::Available(r) => (t!("menus.settings.upd_available", v = r.version), AMBER),
            State::Downloading(r) => {
                let f = ctx.updater.done.load(std::sync::atomic::Ordering::Relaxed) as f64 / r.asset.size.max(1) as f64;
                (t!("menus.settings.upd_downloading", v = r.version, pct = format!("{:.0}", f * 100.0)), acc)
            }
            State::Ready(r, _) => (t!("menus.settings.upd_installing", v = r.version), acc),
            State::Failed(e) => (e.clone(), CORAL),
        };
        let disabled = crate::update::disabled_reason();
        let status = match &disabled {
            Some(why) => (t!("menus.settings.upd_disabled", why = why), TEXT_DIM),
            None => (status, scol),
        };
        let version = format!("TOKI {}", crate::update::current_version());
        let busy = ctx.updater.busy();
        let available = matches!(ctx.updater.state, State::Available(_));
        let ver = it(Icon::Download, &version, &status.0, "version update check");
        if let Some((r, lines)) = l.row(&ctx.gfx, &ver, RowCtl::Wide) {
            let (ui_, g) = (&mut ctx.ui, &ctx.gfx);
            let k = ui::row_k(g);
            let (tx, tw) = ui::row_text_col(g, r, RowCtl::Wide);
            let ly = r.y + 25.0 * k;
            icons::draw(Icon::Download, vec2(r.x + 31.0 * k, ly), 26.0 * k, acc);
            let big = draw::fit(g, F::HeroB, &version, 30.0 * k, 0.0, tw);
            draw::text_t(g, F::HeroB, &big, tx, ly, 30.0 * k, 0.0, WHITE, Align::Left);
            for (i, s) in lines.iter().enumerate() {
                draw::text_t(g, F::UiSemi, s, tx, r.y + (50.0 + 22.0 * i as f32) * k, 16.0 * k, 0.02, status.1, Align::Left);
            }
            if disabled.is_none() {
                let ctl = ui::row_ctl(g, r, RowCtl::Wide);
                let b = Rect::new(ctl.x, ctl.y + ctl.h / 2.0 - 24.0 * k, ctl.w - 14.0 * k, 48.0 * k);
                if available {
                    if ui_.button(g, "upd_install", b, t!("menus.settings.update_now"), true) {
                        self.install_update = true;
                    }
                } else if ui_.button_ex(g, "upd_check", b, if busy { t!("menus.checking") } else { t!("menus.settings.check_now") }, true, !busy) {
                    self.check_updates = true;
                }
            }
        }
        if disabled.is_some() {
            return false;
        }
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        changed |= l.toggle(ui_, g, "upd_auto", &it(Icon::History, t!("menus.settings.auto_check"), t!("menus.settings.auto_check_desc"), "auto"), &mut s.update_auto_check);
        if crate::testbuild::ACTIVE {
            // Test builds stay on the pre-release channel: shown, not changeable.
            let row = it(Icon::Flask, t!("menus.settings.prerelease"), t!("menus.settings.prerelease_desc"), "beta channel");
            if let Some(r) = l.text_row(ui_, g, &row, RowCtl::Small) {
                let ctl = ui::row_ctl(g, r, RowCtl::Small);
                draw::text_t(g, F::UiBold, t!("menus.settings.locked_test"), ctl.x + ctl.w - 6.0, r.y + r.h / 2.0, 15.0, 0.16, AMBER, Align::Right);
            }
        } else {
            changed |= l.toggle(ui_, g, "upd_beta", &it(Icon::Flask, t!("menus.settings.beta"), t!("menus.settings.beta_desc"), "channel pre-release"), &mut s.update_beta);
        }
        l.note(g, t!("menus.settings.upd_note"), "update security", TEXT_DIM);
        if changed {
            ctx.settings.save();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_lines_cover_every_choice() {
        for i in 0..crate::settings::background_audio_names().len() {
            assert!(background_desc(i).ends_with('.'));
        }
        assert!(background_desc(2).contains("10 s"));
    }
}
