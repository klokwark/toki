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

/// The IN THE BACKGROUND row's line for each choice (`settings::BACKGROUND_AUDIO`).
fn background_desc(i: usize) -> String {
    match i {
        0 => "Sounds the same while you're in another window.".into(),
        1 => "Muffles the music while you're in another window.".into(),
        2 => format!("Muffles the music in the background; mutes it all after {:.0} s.", crate::settings::BACKGROUND_MUTE_AFTER),
        _ => "Silent while you're in another window.".into(),
    }
}

/// CONTROLS: each action's icon and line.
fn action_row(a: Action) -> (Icon, &'static str) {
    match a {
        Action::Left => (Icon::Left, "Slides the paddle left."),
        Action::Right => (Icon::Right, "Slides the paddle right."),
        Action::Smash => (Icon::Bolt, "Press it the moment a pink ball lands on the paddle."),
        Action::Dash => (Icon::Dash, "Hold it to move the paddle faster."),
        Action::Pause => (Icon::Pause, "Pauses the song. Esc always pauses too."),
    }
}

impl SettingsScene {
    pub(super) fn audio(&mut self, ctx: &mut Ctx, l: &mut List, phone: bool) -> bool {
        let mut changed = false;
        l.sub("VOLUME");
        {
            let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
            changed |= l.slider(ui_, g, "master", &it(Icon::Speaker, "MASTER VOLUME", "Everything Toki plays.", "sound loud quiet"), &mut s.master_volume, 0.0, 1.0, 0.05, &pct);
            changed |= l.slider(ui_, g, "music", &it(Icon::Music, "MUSIC", "Songs and the menu music.", "volume"), &mut s.music_volume, 0.0, 1.0, 0.05, &pct);
            changed |= l.slider(ui_, g, "sfx", &it(Icon::Wave, "SOUND EFFECTS", "Hit sounds, menu clicks and the rest.", "sfx volume"), &mut s.sfx_volume, 0.0, 1.0, 0.05, &pct);
        }
        if crate::sfx::hit_sounds_available() {
            l.sub("HIT SOUNDS");
            let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
            changed |= l.toggle(ui_, g, "hits", &it(Icon::Drum, "PLAY HIT SOUNDS", "A sound on every hit, on top of the music.", "hitsounds"), &mut s.hit_sounds);
            let names: Vec<&str> = crate::sfx::HIT_PACKS.iter().map(|p| p.1).collect();
            let mut pi = crate::sfx::hit_pack_index(&s.hit_pack);
            if l.cycle(ui_, g, "hitpack", &it(Icon::Layers, "HIT SOUND PACK", "What hits sound like. Changing it plays a sample.", "hitsounds kit"), &names, &mut pi) {
                s.hit_pack = crate::sfx::HIT_PACKS[pi].0.to_string();
                ctx.sfx.set_hit_pack(&s.hit_pack);
                if self.preview_t <= 0.0 {
                    ctx.sfx.preview_pack(&ctx.audio, s.sfx_volume.max(0.3));
                    self.preview_t = 0.6;
                }
                changed = true;
            }
        }
        l.sub("TIMING");
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        let offset = it(Icon::Clock, "AUDIO OFFSET", "Raise it if your hits tend to land late, lower it if early.", "latency delay sync");
        changed |= l.slider(ui_, g, "offset", &offset, &mut s.audio_offset_ms, -200.0, 200.0, 1.0, &|v| format!("{v:+.0} ms"));
        let calib = it(Icon::Metronome, "CALIBRATE LATENCY", "Tap along to a metronome; Toki measures your setup's delay.", "latency lag delay sync offset");
        if l.button(ui_, g, "calib", &calib, "CALIBRATE", true, true) {
            self.calibrate = true;
        }
        // Offset from play data (see offset.rs).
        match super::super::offset::suggestion(s) {
            Some(m) => {
                let side = if m > 0.0 { "late" } else { "early" };
                let desc = format!("Your smashes land {:.0} ms {side} on average.", m.abs());
                if l.button(ui_, g, "offset_apply", &it(Icon::Wand, "OFFSET FIX", &desc, "suggestion"), &format!("FIX ({m:+.0} MS)"), true, true) {
                    self.apply_offset = true;
                }
            }
            None => {
                l.text_row(ui_, g, &it(Icon::Wand, "OFFSET FIX", "Toki watches your timing and offers a fix here when it's off.", "suggestion"), RowCtl::None);
            }
        }
        if !phone {
            l.sub("WINDOW IN THE BACKGROUND");
            let mut bi = (s.background_audio as usize).min(crate::settings::BACKGROUND_AUDIO.len() - 1);
            let desc = background_desc(bi);
            if l.cycle(ui_, g, "bgaudio", &it(Icon::Duplicate, "GAME SOUND", &desc, "alt tab focus minimize mute muffle"), &crate::settings::BACKGROUND_AUDIO, &mut bi) {
                s.background_audio = bi as u8;
                changed = true;
            }
        }
        changed
    }

    pub(super) fn gameplay(&mut self, ctx: &mut Ctx, l: &mut List, phone: bool) -> bool {
        let mut changed = false;
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        l.sub("NOTES");
        let speed = it(Icon::Speed, "NOTE SPEED", "How fast the balls fly in. Faster leaves less time to react.", "scroll approach");
        changed |= l.slider(ui_, g, "speed", &speed, &mut s.note_speed, 0.6, 1.8, 0.05, &times);
        l.sub("MOUSE");
        let sens = it(Icon::Mouse, "MOUSE SENSITIVITY", "How far the paddle moves for the same mouse movement.", "speed");
        changed |= l.slider(ui_, g, "sens", &sens, &mut s.mouse_sensitivity, 0.5, 2.0, 0.05, &times);
        l.sub("FEEDBACK");
        let bar = it(Icon::Meter, "HIT ERROR BAR", "A meter above the life bar: how early or late each smash was.", "timing accuracy");
        changed |= l.toggle(ui_, g, "errbar", &bar, &mut s.hit_error_bar);
        if !phone {
            l.sub("WINDOW FOCUS");
            let keys = if cfg!(target_os = "macos") { "Cmd+Tab" } else { "Alt+Tab" };
            let desc = format!("Switching windows ({keys}) during a song pauses it.");
            changed |= l.toggle(ui_, g, "blurpause", &it(Icon::Pause, "PAUSE WHEN TABBED OUT", &desc, "focus alt tab"), &mut s.pause_on_blur);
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
            l.sub("WINDOW");
            let key = if cfg!(target_os = "macos") { "Cmd+F" } else { "F11" };
            let desc = format!("{key} switches any time; fullscreen fills the window's screen.");
            let mut wm = s.fullscreen as usize;
            if l.cycle(ui_, g, "winmode", &it(Icon::Monitor, "WINDOW MODE", &desc, "fullscreen windowed borderless"), &["WINDOWED", "FULLSCREEN"], &mut wm) {
                s.fullscreen = wm == 1;
                crate::window_mode::set_fullscreen(s.fullscreen);
                changed = true;
            }
        }
        l.sub("QUALITY");
        let caps = [720u32, 900, 1080, 1440];
        let mut ci = caps.iter().position(|c| *c == s.render_cap).unwrap_or(2);
        let res = it(Icon::Grid, "RENDER QUALITY", "Resolution of the stage. Lower runs faster; menus stay sharp.", "resolution performance fps");
        if l.cycle(ui_, g, "cap", &res, &["720P", "900P", "1080P", "1440P"], &mut ci) {
            s.render_cap = caps[ci];
            changed = true;
        }
        changed |= l.toggle(ui_, g, "aa", &it(Icon::Shape, "ANTI-ALIASING", "Smooths jagged edges.", "aa msaa fxaa"), &mut s.antialias);
        changed |= l.toggle(ui_, g, "fps", &it(Icon::Chart, "SHOW FPS", "A frame rate counter in the corner.", "performance"), &mut s.show_fps);
        changed
    }

    pub(super) fn effects(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        let mut changed = false;
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        l.sub("INTENSITY");
        let mut q = s.effects as usize;
        let quality = it(Icon::Particles, "EFFECTS QUALITY", "How many particles and screen effects. Lower runs faster.", "performance");
        if l.cycle(ui_, g, "fxq", &quality, &["LOW", "MEDIUM", "HIGH"], &mut q) {
            s.effects = q as u8;
            changed = true;
        }
        changed |= l.toggle(ui_, g, "bloom", &it(Icon::Sun, "BLOOM", "Glow around bright lights and balls.", "glow"), &mut s.bloom);
        changed |= l.toggle(ui_, g, "chroma", &it(Icon::Prism, "CHROMATIC ABERRATION", "Colour fringes that kick in on big hits.", "chroma rgb"), &mut s.chromatic);
        l.sub("COMFORT");
        changed |= l.slider(ui_, g, "shake", &it(Icon::Shake, "SCREEN SHAKE", "How hard the screen shakes on impacts.", "camera"), &mut s.screen_shake, 0.0, 1.5, 0.05, &pct);
        let calm = it(Icon::Eye, "REDUCE FLASHING", "Softer flashes, no strobes or white impact frames.", "photosensitivity epilepsy accessibility");
        changed |= l.toggle(ui_, g, "flashing", &calm, &mut s.reduce_flashing);
        changed
    }

    pub(super) fn backdrop(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        let mut changed = false;
        let acc = ctx.stage.accent;
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        l.sub("VIDEOS");
        changed |= l.toggle(ui_, g, "videos", &it(Icon::Film, "BACKGROUND VIDEOS", "Plays a song's video behind the stage.", "video"), &mut s.videos);
        changed |= l.slider(ui_, g, "vdim", &it(Icon::Moon, "VIDEO DIMMING", "Darkens videos so the balls stay easy to see.", "dim brightness"), &mut s.video_dim, 0.0, 0.9, 0.05, &pct);
        l.sub("DEFAULT VIDEO");
        let name = s
            .video_bg
            .as_ref()
            .and_then(|p| std::path::Path::new(p).file_name().map(|f| f.to_string_lossy().to_uppercase()))
            .unwrap_or_else(|| "NONE".into());
        let row = it(Icon::Folder, &name, "Plays behind songs that have no video of their own.", "video mp4 file default");
        if let Some((r, lines)) = l.row(g, &row, RowCtl::Wide) {
            let lit = ui_.anim(ui::id("vrow"), ui_.hover(r), 14.0);
            ui_.row_text(g, r, &RowText { icon: Some(Icon::Folder), label: &name, desc: &lines, ctl: RowCtl::Wide }, lit);
            let ctl = ui::row_ctl(g, r, RowCtl::Wide);
            let (cy, bw) = (ctl.y + ctl.h / 2.0, ctl.w * 0.56);
            if ui_.button(g, "vpick", Rect::new(ctl.x, cy - 24.0, bw - 14.0, 48.0), "CHOOSE…", true) {
                self.pick_video = true;
            }
            if ui_.button(g, "vclear", Rect::new(ctl.x + bw, cy - 24.0, ctl.w - bw - 14.0, 48.0), "CLEAR", false) && s.video_bg.is_some() {
                s.video_bg = None;
                changed = true;
            }
        }
        if let Some(m) = &self.video_msg {
            l.note(g, m, "video", acc);
        }
        l.note(g, "H.264 MP4 works best; 720p on older Macs. Per-song videos: Song Builder → SET VIDEO, or put video.mp4 in the song's folder.", "video", TEXT_DIM);
        changed
    }

    /// CONTROLS: keyboard bindings and the controller.
    pub(super) fn controls(&mut self, ctx: &mut Ctx, l: &mut List) -> bool {
        let acc = ctx.stage.accent;
        let mut changed = false;
        l.sub("KEYBOARD");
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
                    "PRESS A KEY"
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
        if l.button(&mut ctx.ui, &ctx.gfx, "keys_reset", &it(Icon::Undo, "RESET KEYS", "Every action back to its default keys.", "default bind"), "RESET", false, true) {
            ctx.settings.keys.clear();
            changed = true;
            self.say("KEYS RESET TO THE DEFAULTS", MINT);
        }
        if self.capture.is_some() {
            l.note(&ctx.gfx, "Press the new key · ESC cancels · BACKSPACE removes this key.", "key bind", acc);
        } else {
            l.note(&ctx.gfx, "Pick a key to change it; + adds another. Esc always pauses.", "key bind", TEXT_DIM);
        }

        l.sub("CONTROLLER");
        let status = it(Icon::Gamepad, "CONTROLLER", "Stick = paddle · A smashes · MENU pauses.", "gamepad pad xbox playstation joystick");
        if let Some(r) = l.text_row(&mut ctx.ui, &ctx.gfx, &status, RowCtl::Small) {
            let g = &ctx.gfx;
            let ctl = ui::row_ctl(g, r, RowCtl::Small);
            let (text, col) = match crate::input::pad_name() {
                Some(n) => (n.to_uppercase(), MINT),
                None => ("NOT CONNECTED".to_string(), TEXT_DIM),
            };
            let text = draw::fit(g, F::UiBold, &text, 16.0, 0.08, ctl.w);
            draw::text_t(g, F::UiBold, &text, ctl.x + ctl.w - 6.0, r.y + r.h / 2.0, 16.0, 0.08, col, Align::Right);
        }
        {
            let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
            changed |= l.slider(ui_, g, "pad_dz", &it(Icon::Ring, "DEAD ZONE", "How far the stick moves before the paddle does.", "stick drift"), &mut s.pad_deadzone, 0.0, 0.3, 0.01, &pct);
            changed |= l.slider(ui_, g, "pad_reach", &it(Icon::Stretch, "REACH", "How far you push the stick to reach the edge of the track.", "stick range"), &mut s.pad_reach, 0.6, 1.0, 0.02, &pct);
            let desc = if cfg!(target_os = "macos") { "Not on a Mac: macOS has no force feedback for controllers." } else { "The controller buzzes on hits and misses." };
            if l.toggle(ui_, g, "pad_rumble", &it(Icon::Vibrate, "RUMBLE", desc, "vibration force feedback"), &mut s.rumble) {
                changed = true;
                if s.rumble {
                    crate::input::rumble(0.6, 160);
                }
            }
            let tut = it(Icon::Test, "CONTROLLER TUTORIAL", "A short song that teaches the stick and buttons.", "learn help");
            if l.button(ui_, g, "pad_tut", &tut, "START", false, true) {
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
        l.sub("TOUCH");
        l.text_row(&mut ctx.ui, &ctx.gfx, &it(Icon::Paddle, "SLIDER SIDE", "Sideways: the half of the screen that holds the paddle slider.", "touch thumb left right"), RowCtl::None);
        if let Some(r) = l.item(&ctx.gfx, 84.0, &["slider side left right half touch"]) {
            let sel = ctx.settings.slider_right as usize;
            if let Some(i) = mui::segmented(ctx, "m_side", r, &["LEFT HALF", "RIGHT HALF"], sel) {
                ctx.settings.slider_right = i == 1;
                changed = true;
            }
        }
        let side = if ctx.settings.slider_right { "left" } else { "right" };
        l.note(&ctx.gfx, &format!("The BOUNCE button fills the {side} half: tap it to bounce and smash."), "touch", TEXT_DIM);
        l.note(&ctx.gfx, "Upright: the slider runs along the bottom; tap anywhere above it to smash.", "touch", TEXT_DIM);
        l.note(&ctx.gfx, "The slider works like a stick: where your thumb is, the paddle is.", "touch", TEXT_DIM);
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
            "Songs and difficulties you got an S or SS on. They unlock styles."
        };
        if let Some(r) = l.text_row(&mut ctx.ui, &ctx.gfx, &it(Icon::Star, "S-RANKS", desc, "unlock rank"), RowCtl::Small) {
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
                        *msg = Some((format!("{} UNLOCKS AT {} S-RANKS · YOU HAVE {have}", st.name, st.need), AMBER, 3.5));
                    }
                }
                if !open {
                    crate::icons::draw(crate::icons::Icon::Lock, vec2(cr.x + cr.w - 16.0, cr.y + 14.0), 16.0, alpha(TEXT_DIM, 0.8));
                }
            }
            out
        };
        l.sub("PADDLE");
        let chosen = ctx.settings.paddle_style.clone();
        if let Some(id) = pick(ctx, l, &PADDLES, &chosen, "paddle", &mut self.msg) {
            ctx.settings.paddle_style = id;
            changed = true;
        }
        l.sub("TRAIL");
        let chosen = ctx.settings.trail_style.clone();
        if let Some(id) = pick(ctx, l, &TRAILS, &chosen, "trail", &mut self.msg) {
            ctx.settings.trail_style = id;
            changed = true;
        }
        // Preview: the paddle sweeping back and forth on a strip of stage.
        l.sub("PREVIEW");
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
        l.sub("PLAYER");
        let shown = name.unwrap_or_else(|| "NOT LOGGED IN".into());
        let line = match st {
            Status::Online => format!("Connected to {host}. The same login works on the website."),
            Status::Offline => format!("Can't reach {host} right now: you're playing offline and online features are paused. Toki keeps trying."),
            Status::LoggedOut => "Log in for online scores, friends and playlists.".to_string(),
            Status::Checking | Status::Idle => format!("Checking {host}…"),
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
                Status::Online => ("ONLINE", MINT),
                Status::Offline => ("OFFLINE", AMBER),
                Status::Checking | Status::Idle => ("CHECKING", TEXT_DIM),
                Status::LoggedOut => ("LOGGED OUT", CORAL),
            };
            let cw = draw::measure(g, F::UiBold, chip, 15.0 * k, 0.22) + 30.0 * k;
            let cr = Rect::new(ctl.x + ctl.w - cw - 6.0, r.y + 12.0 * k, cw, 36.0 * k);
            draw::chamfer(cr, 7.0, alpha(col, 0.16));
            draw::chamfer_line(cr, 7.0, 1.5, col);
            draw::text_t(g, F::UiBold, chip, cr.x + cw / 2.0, cr.y + cr.h / 2.0, 15.0 * k, 0.22, col, Align::Center);
        }
        if let Some(code) = ctx.account.user.as_ref().and_then(|u| u.friend_code.clone()) {
            if let Some(r) = l.text_row(&mut ctx.ui, &ctx.gfx, &it(Icon::Link, "FRIEND CODE", "Friends can add you with it.", "friends code"), RowCtl::Small) {
                let ctl = ui::row_ctl(&ctx.gfx, r, RowCtl::Small);
                draw::text_t(&ctx.gfx, F::Mono, &code, ctl.x + ctl.w - 6.0, r.y + r.h / 2.0, 24.0 * k, 0.0, TEXT, Align::Right);
            }
        }
        let checking = ctx.account.checking();
        let (ui_, g) = (&mut ctx.ui, &ctx.gfx);
        match st {
            Status::Online | Status::Offline => {
                if st == Status::Offline {
                    let label = if checking { "CHECKING…" } else { "RECONNECT" };
                    if l.button(ui_, g, "reconnect", &it(Icon::Loop, "RECONNECT", &format!("Try {host} again now."), "online offline"), label, true, !checking) {
                        ctx.account.start_check();
                    }
                }
                let desc = format!("Ends this session on {host}. Scores and settings stay here.");
                if l.button(ui_, g, "logout", &it(Icon::Logout, "LOG OUT", &desc, "sign out account"), "LOG OUT", false, true) {
                    self.logout = true;
                }
            }
            Status::LoggedOut => {
                if l.button(ui_, g, "relogin", &it(Icon::Unlock, "LOG IN", &format!("With your {host} account."), "sign in account"), "LOG IN", true, true) {
                    self.login = true;
                }
            }
            _ => {}
        }
        // Something broken? Straight to the moderators.
        l.sub("SOMETHING BROKEN?");
        let bug = it(Icon::Bug, "REPORT A BUG", "Tell the team what went wrong; you choose if the log goes along.", "help problem crash feedback");
        if l.button(ui_, g, "report_bug", &bug, "REPORT", false, true) {
            self.open_report = true;
        }
        // Discord Rich Presence.
        l.sub("DISCORD");
        let discord = it(Icon::Chat, "SHOW ACTIVITY ON DISCORD", "Your profile shows what you're playing. Custom songs stay unnamed.", "rich presence status");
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
            State::Idle => ("Toki looks for updates at tokigame.com.".to_string(), TEXT_DIM),
            State::Checking => ("Checking…".to_string(), TEXT_DIM),
            State::UpToDate => ("You have the newest version.".to_string(), MINT),
            State::Available(r) => (format!("v{} is available.", r.version), AMBER),
            State::Downloading(r) => {
                let f = ctx.updater.done.load(std::sync::atomic::Ordering::Relaxed) as f64 / r.asset.size.max(1) as f64;
                (format!("Downloading v{} · {:.0}%", r.version, f * 100.0), acc)
            }
            State::Ready(r, _) => (format!("Installing v{}…", r.version), acc),
            State::Failed(e) => (e.clone(), CORAL),
        };
        let disabled = crate::update::disabled_reason();
        let status = match &disabled {
            Some(why) => (format!("{why}. This copy doesn't update itself."), TEXT_DIM),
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
                    if ui_.button(g, "upd_install", b, "UPDATE NOW", true) {
                        self.install_update = true;
                    }
                } else if ui_.button_ex(g, "upd_check", b, if busy { "CHECKING…" } else { "CHECK NOW" }, true, !busy) {
                    self.check_updates = true;
                }
            }
        }
        if disabled.is_some() {
            return false;
        }
        let (ui_, g, s) = (&mut ctx.ui, &ctx.gfx, &mut ctx.settings);
        changed |= l.toggle(ui_, g, "upd_auto", &it(Icon::History, "CHECK AUTOMATICALLY", "Looks for updates when Toki starts and every few hours.", "auto"), &mut s.update_auto_check);
        if crate::testbuild::ACTIVE {
            // Test builds stay on the pre-release channel: shown, not changeable.
            let row = it(Icon::Flask, "PRE-RELEASE UPDATES", "This test build only gets test builds.", "beta channel");
            if let Some(r) = l.text_row(ui_, g, &row, RowCtl::Small) {
                let ctl = ui::row_ctl(g, r, RowCtl::Small);
                draw::text_t(g, F::UiBold, "LOCKED · TEST BUILD", ctl.x + ctl.w - 6.0, r.y + r.h / 2.0, 15.0, 0.16, AMBER, Align::Right);
            }
        } else {
            changed |= l.toggle(ui_, g, "upd_beta", &it(Icon::Flask, "BETA UPDATES", "Also offers pre-releases. Betas may be unstable.", "channel pre-release"), &mut s.update_beta);
        }
        l.note(g, "Updates come from tokigame.com and are checked before installing (size and SHA-256 checksum).", "update security", TEXT_DIM);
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
        for i in 0..crate::settings::BACKGROUND_AUDIO.len() {
            assert!(background_desc(i).ends_with('.'));
        }
        assert!(background_desc(2).contains("10 s"));
    }
}
