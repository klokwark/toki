//! Title + mode select: tall slanted panels under stage spotlights.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

const MODES: [(&str, &str); 6] = [
    ("PLAY", "Pick a track and rally to the beat"),
    ("TUTORIAL", "Learn the moves on \"pretend\""),
    ("FRIENDS", "Friends, their scores, profiles"),
    ("BUILDER", "Import songs and craft your own charts"),
    ("SETTINGS", "Audio, latency, visuals, controls"),
    ("CREDITS", "The people and the music"),
];

pub struct Title {
    sel: usize,
    anim: [f32; 6],
    intro: f32,
    quit_confirm: bool,
    quit_t: f32,
    quit_now: bool,
    quit_cancel: bool,
    /// Set by the NEXT widget during draw, consumed next update.
    next_clicked: bool,
    /// First launch: "play the tutorial?" prompt.
    tut: Option<TutPrompt>,
    /// Short message under the panels (seconds left).
    flash: Option<(String, f32)>,
    /// Update banner click from the last draw.
    update_click: Option<u8>,
}

struct TutPrompt {
    t: f32,
    /// Said yes, the tutorial song is still downloading.
    waiting: bool,
    /// Clicked in draw, handled next update: Some(true) = yes.
    click: Option<bool>,
}

impl Title {
    pub fn new(ctx: &mut Ctx) -> Title {
        ensure_menu_music(ctx);
        // First launch: offer the tutorial once (players with scores have clearly played before).
        if ctx.settings.first_run && !ctx.scores.records.is_empty() {
            ctx.settings.first_run = false;
            ctx.settings.save();
        }
        let tut = (ctx.settings.first_run && !ctx.recording).then(|| TutPrompt { t: 0.0, waiting: false, click: None });
        Title { sel: 0, anim: [0.0; 6], intro: 0.0, quit_confirm: false, quit_t: 0.0, quit_now: false, quit_cancel: false, next_clicked: false, tut, flash: None, update_click: None }
    }
    pub fn with_selection(ctx: &mut Ctx, sel: usize) -> Title {
        let mut t = Title::new(ctx);
        t.sel = sel;
        t.anim[sel] = 1.0;
        t.intro = 1.0;
        t
    }
}

/// Keep something playing in menus: last played song, else the first song.
pub fn ensure_menu_music(ctx: &mut Ctx) {
    if ctx.lib.songs.is_empty() {
        return;
    }
    if ctx.music.song_id.is_some() {
        ctx.keep_music_alive(None);
        return;
    }
    let pick = ctx
        .settings
        .last_song
        .clone()
        .and_then(|id| ctx.lib.find(&id).cloned())
        .or_else(|| {
            let i = (ctx.time * 1000.0) as usize % ctx.lib.songs.len();
            ctx.lib.songs.get(i).cloned()
        });
    if let Some(e) = pick {
        ctx.preview(&e);
    }
}

fn panel_rects(ctx: &Ctx, anim: &[f32; 6]) -> [Rect; 6] {
    let g = &ctx.gfx;
    let base_w = 165.0;
    let extra = 220.0;
    let gap = 22.0;
    let total: f32 = anim.iter().map(|a| base_w + extra * a).sum::<f32>() + gap * 5.0;
    let mut x = g.vw / 2.0 - total / 2.0 + 60.0;
    let y = 330.0;
    let h = 520.0;
    let mut out = [Rect::new(0.0, 0.0, 0.0, 0.0); 6];
    for i in 0..6 {
        let w = base_w + extra * anim[i];
        out[i] = Rect::new(x, y, w, h);
        x += w + gap;
    }
    out
}

impl Scene for Title {
    fn name(&self) -> &'static str {
        "title"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.intro = (self.intro + ctx.dt * 1.4).min(1.0);
        ensure_menu_music(ctx);
        if let Some((_, t)) = &mut self.flash {
            *t -= ctx.dt;
            if *t <= 0.0 {
                self.flash = None;
            }
        }
        for i in 0..6 {
            self.anim[i] = damp(self.anim[i], if i == self.sel { 1.0 } else { 0.0 }, 12.0, ctx.dt);
        }
        if let Some(c) = self.update_click.take() {
            super::update_banner_click(ctx, c);
        }
        super::finish_update(ctx);
        if ctx.quit {
            return None;
        }
        // The prompt eats this frame's keys (Esc = "not now" must not also open QUIT GAME?).
        let had_prompt = self.tut.is_some();
        if let Some(next) = self.update_tutorial_prompt(ctx) {
            return Some(next);
        }
        if had_prompt {
            return None;
        }
        if self.quit_confirm {
            self.quit_t += ctx.dt;
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Y) || std::mem::take(&mut self.quit_now) {
                ctx.quit = true;
            }
            if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::N) || std::mem::take(&mut self.quit_cancel) {
                self.quit_confirm = false;
                ctx.play(Sfx::UiBack);
            }
            return None;
        }
        let mut choose = false;
        if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) {
            self.sel = (self.sel + 1) % 6;
            ctx.play(Sfx::UiScroll);
        }
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) {
            self.sel = (self.sel + 5) % 6;
            ctx.play(Sfx::UiScroll);
        }
        let rects = panel_rects(ctx, &self.anim);
        for (i, r) in rects.iter().enumerate() {
            let hit = Rect::new(r.x + 40.0, r.y, r.w, r.h);
            if hit.contains(ctx.ui.mouse) {
                if ctx.ui.mouse_moved && self.sel != i {
                    self.sel = i;
                    ctx.play(Sfx::UiHover);
                }
                if ctx.ui.pressed {
                    self.sel = i;
                    choose = true;
                    ctx.ui.consumed = true;
                }
            }
        }
        if is_key_pressed(KeyCode::Escape) {
            self.quit_confirm = true;
            self.quit_t = 0.0;
            ctx.play(Sfx::UiBack);
            return None;
        }
        let next = std::mem::take(&mut self.next_clicked);
        if next || is_key_pressed(KeyCode::Space) {
            choose = true;
        }
        if choose {
            return match self.sel {
                0 => Some(Box::new(super::select::Select::new(ctx)) as Box<dyn Scene>),
                1 => match start_tutorial(ctx) {
                    Some(l) => Some(l),
                    None => {
                        ctx.play(Sfx::UiError);
                        None
                    }
                },
                2 => Some(Box::new(super::friends::Friends::new(ctx))),
                3 => Some(Box::new(super::editor::EditorHub::new(ctx))),
                4 => Some(Box::new(super::settings::SettingsScene::new(ctx))),
                _ => Some(Box::new(super::credits::Credits::new(ctx))),
            };
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = super::menu_look(ctx, 0);
        ctx.stage.draw(&ctx.gfx, &look);
        let beat = ctx.beat();
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        let rects = panel_rects(ctx, &self.anim);
        let skew = 90.0;
        // Spotlights converging on the selected panel.
        let sr = rects[self.sel];
        let target = vec2(sr.x + sr.w / 2.0 + skew / 2.0, sr.y + sr.h * 0.75);
        g.additive(true);
        for (sx, al) in [(target.x - 520.0, 0.11f32), (target.x + 520.0, 0.11), (target.x, 0.07)] {
            let src = vec2(sx, -80.0);
            let dir = (target - src).normalize();
            let nrm = vec2(-dir.y, dir.x);
            let len = (target - src).length() + 260.0;
            let end = src + dir * len;
            for (k, wd) in [1.0f32, 1.8].iter().enumerate() {
                let c0 = alpha(brighten(acc, 0.5), al * (1.0 + beat.pulse * 0.6) / (k as f32 + 1.0));
                draw::quad(
                    [src - nrm * 14.0, src + nrm * 14.0, end + nrm * 170.0 * *wd, end - nrm * 170.0 * *wd],
                    [c0, c0, alpha(c0, 0.0), alpha(c0, 0.0)],
                );
            }
        }
        g.additive(false);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let beat = ctx.beat();
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        let acc2 = ctx.stage.accent2;
        let rects = panel_rects(ctx, &self.anim);
        let skew = 90.0;

        // Panels.
        let icons = ["play", "learn", "friends", "build", "gear", "star"];
        for i in 0..6 {
            let r = rects[i];
            let a = self.anim[i];
            let appear = ease_out_cubic(clamp01(self.intro * 2.2 - i as f32 * 0.18));
            let r = Rect::new(r.x, r.y + (1.0 - appear) * 80.0, r.w, r.h);
            let pts = draw::skew_pts(r, skew);
            if a > 0.02 {
                let top = alpha(mix(acc, WHITE, 0.08), 0.92 * a);
                let bot = alpha(mix(acc2, BG0, 0.35), 0.92 * a);
                draw::quad(pts, [top, top, bot, bot]);
                draw::hatch(Rect::new(r.x, r.y, r.w + skew, r.h), 14.0, 1.0, alpha(WHITE, 0.05 * a));
            }
            draw::quad(pts, [alpha(BG1, 0.55 * (1.0 - a)), alpha(BG1, 0.55 * (1.0 - a)), alpha(BG0, 0.7 * (1.0 - a)), alpha(BG0, 0.7 * (1.0 - a))]);
            draw::outline(&pts, 2.0, alpha(mix(LINE, WHITE, a), (0.6 + 0.4 * a) * appear), true);
            // Corner notch.
            draw::poly(&[pts[0], pts[0] + vec2(40.0, 0.0), pts[0] + vec2(-6.0, 22.0)], alpha(if a > 0.5 { WHITE } else { acc }, appear));

            let cx = r.x + r.w / 2.0 + skew * 0.45;
            let cy = r.y + r.h * 0.44;
            let icon_col = alpha(mix(TEXT_DIM, WHITE, a), appear);
            draw_icon(icons[i], vec2(cx, cy - 70.0), 44.0 + 20.0 * a, icon_col, acc);
            let label = MODES[i].0;
            let size = 32.0 + 30.0 * a;
            if a > 0.4 {
                draw::text_stroke(g, F::Hero, label, cx, cy + 40.0, size, 0.0, WHITE, alpha(scale_rgb(acc, 0.55), a), 3.0, Align::Center);
            } else {
                draw::text_t(g, F::Hero, label, cx, cy + 40.0, size, 0.0, alpha(mix(TEXT_DIM, WHITE, a), appear), Align::Center);
            }
            if a > 0.5 {
                let k = (a - 0.5) * 2.0;
                draw::text_t(g, F::UiSemi, MODES[i].1, cx - 20.0, cy + 100.0, 17.0, 0.02, alpha(WHITE, 0.85 * k), Align::Center);
                if i == 0 && ctx.lib.songs.is_empty() {
                    draw::text_t(g, F::UiBold, "NO SONGS YET - OPEN BUILDER", cx - 30.0, cy + 132.0, 14.0, 0.14, alpha(AMBER, k), Align::Center);
                }
            }
        }

        // Logo (variant picked in settings).
        let lk = ease_out_expo(self.intro);
        crate::logo::draw_logo(g, 0, vec2(330.0 - (1.0 - lk) * 120.0, 168.0), 0.42, 1.0, ctx.time, beat.pulse, acc, acc2);

        // Footer.
        super::now_playing(ctx, 40.0, ctx.gfx.vh - 92.0);
        account_line(ctx, 40.0, ctx.gfx.vh - 30.0);
        let g = &ctx.gfx;
        hint_bar(g, g.vw - 330.0, g.vh - 56.0, &[("← →", "SELECT"), ("ESC", "QUIT")]);
        super::import_status(ctx);
        draw::text_t(&ctx.gfx, F::Ui, &format!("v{}", crate::update::current_version()), ctx.gfx.vw - 40.0, 30.0, 14.0, 0.2, TEXT_FAINT, Align::Right);
        if self.tut.is_none() && !self.quit_confirm {
            let at = vec2(ctx.gfx.vw - 760.0, 52.0);
            if let Some(c) = super::update_banner(ctx, at, 700.0) {
                self.update_click = Some(c);
            }
        }
        if ui::next_button(&mut ctx.ui, &ctx.gfx, "NEXT", ctx.stage.accent) && !self.quit_confirm && self.tut.is_none() {
            self.next_clicked = true;
        }
        if let Some((m, t)) = &self.flash {
            let g = &ctx.gfx;
            draw::text_t(g, F::UiBold, m, g.vw / 2.0, 300.0, 15.0, 0.2, alpha(AMBER, clamp01(*t / 0.4)), Align::Center);
        }
        self.draw_tutorial_prompt(ctx);

        if self.quit_confirm {
            let g = &ctx.gfx;
            let (vw, vh) = (g.vw, g.vh);
            let k = ease_out_expo(clamp01(self.quit_t / 0.35));
            draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.78 * k));
            // Full-width slanted band.
            let cy = vh / 2.0 - 30.0;
            let band_h = 210.0;
            let off = (1.0 - k) * vw;
            draw::poly(
                &[vec2(-off, cy - band_h / 2.0 + 40.0), vec2(vw - off, cy - band_h / 2.0 - 40.0), vec2(vw - off, cy + band_h / 2.0 - 40.0), vec2(-off, cy + band_h / 2.0 + 40.0)],
                alpha(scale_rgb(acc, 0.85), 0.95),
            );
            draw::hatch(Rect::new(0.0, cy - 160.0, vw, 320.0), 16.0, 1.0, alpha(WHITE, 0.04 * k));
            draw::poly(
                &[vec2(off, cy + band_h / 2.0 + 50.0), vec2(vw + off, cy + band_h / 2.0 - 30.0), vec2(vw + off, cy + band_h / 2.0 - 22.0), vec2(off, cy + band_h / 2.0 + 58.0)],
                alpha(WHITE, 0.9 * k),
            );
            draw::text_stroke(g, F::Hero, "QUIT GAME?", vw / 2.0, cy - 6.0, 110.0, 0.0, WHITE, scale_rgb(acc, 0.35), 4.0, Align::Center);
            // Buttons.
            let labels = [("ENTER", "QUIT"), ("ESC", "STAY")];
            for (i, (key, label)) in labels.iter().enumerate() {
                let w = 300.0;
                let r = Rect::new(vw / 2.0 - w - 20.0 + i as f32 * (w + 40.0), cy + 170.0, w, 70.0);
                let over = r.contains(ctx.ui.mouse);
                let sel = over;
                if over && ctx.ui.pressed {
                    if i == 0 {
                        self.quit_now = true;
                    } else {
                        self.quit_cancel = true;
                    }
                }
                let fill = if i == 0 { if sel { CORAL } else { alpha(CORAL, 0.75) } } else if sel { alpha(WHITE, 0.95) } else { alpha(WHITE, 0.15) };
                draw::skew(r, 18.0, alpha(fill, k));
                let tc = if i == 0 || sel { if i == 0 { WHITE } else { BG0 } } else { WHITE };
                let kw = draw::keycap(g, r.x + 40.0, r.y + r.h / 2.0, key, 15.0, alpha(tc, k));
                draw::text_t(g, F::Hero, label, r.x + 60.0 + kw, r.y + r.h / 2.0, 34.0, 0.02, alpha(tc, k), Align::Left);
            }
        }
    }
}

/// The tutorial (loads "pretend" with its tutorial chart), or None if that song isn't here yet.
/// The tutorial in controller words (Settings → CONTROLS, or the prompt when a controller
/// connects). None while the tutorial song isn't downloaded.
pub fn start_pad_tutorial(ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
    let l = super::game::LoadThenPlay::pad_tutorial(ctx)?;
    ctx.audio.set_lowpass(350.0, 0.45);
    ctx.audio.set_music_gain(0.0, 0.6);
    Some(Box::new(l))
}

fn start_tutorial(ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
    let l = super::game::LoadThenPlay::tutorial(ctx)?;
    ctx.audio.set_lowpass(350.0, 0.45);
    ctx.audio.set_music_gain(0.0, 0.6);
    Some(Box::new(l))
}

/// Bottom-left "logged in as <name>" (+ an OFFLINE badge when tokigame.com can't be reached).
pub fn account_line(ctx: &Ctx, x: f32, y: f32) {
    use crate::online::Status;
    let g = &ctx.gfx;
    let (name, offline) = match ctx.account.status {
        Status::Online => (ctx.account.user.as_ref().map(|u| u.username.clone()), false),
        Status::Offline => (ctx.settings.account_name.clone(), true),
        _ => return,
    };
    let mut x = x;
    if let Some(n) = name {
        let lead = "logged in as";
        draw::text_t(g, F::UiSemi, lead, x, y, 14.0, 0.04, TEXT_DIM, Align::Left);
        x += draw::measure(g, F::UiSemi, lead, 14.0, 0.04) + 8.0;
        let n = draw::fit(g, F::UiBold, &n, 15.0, 0.04, 360.0);
        draw::text_t(g, F::UiBold, &n, x, y, 15.0, 0.04, TEXT, Align::Left);
        x += draw::measure(g, F::UiBold, &n, 15.0, 0.04) + 14.0;
    }
    if offline {
        let w = draw::measure(g, F::UiBold, "OFFLINE", 12.0, 0.2) + 20.0;
        let r = Rect::new(x, y - 12.0, w, 24.0);
        draw::chamfer(r, 5.0, alpha(AMBER, 0.16));
        draw::chamfer_line(r, 5.0, 1.2, AMBER);
        draw::text_t(g, F::UiBold, "OFFLINE", r.x + w / 2.0, y, 12.0, 0.2, AMBER, Align::Center);
    }
}

impl Title {
    fn update_tutorial_prompt(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let tut = self.tut.as_mut()?;
        tut.t += ctx.dt;
        let click = tut.click.take();
        if tut.waiting {
            // Said yes before the song finished downloading: start as soon as it's here.
            if let Some(s) = start_tutorial(ctx) {
                self.tut = None;
                return Some(s);
            }
            if is_key_pressed(KeyCode::Escape) || click == Some(false) || !ctx.lib.download.active() {
                if !ctx.lib.download.active() {
                    ctx.play(Sfx::UiError);
                    self.flash = Some(("THE TUTORIAL SONG COULDN'T BE DOWNLOADED - TRY TUTORIAL AGAIN LATER".into(), 5.0));
                }
                self.tut = None;
                self.sel = 1;
            }
            return None;
        }
        let yes = click == Some(true) || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Y);
        let no = click == Some(false) || is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::N);
        if !(yes || no) {
            return None;
        }
        ctx.settings.first_run = false;
        ctx.settings.save();
        if no {
            ctx.play(Sfx::UiBack);
            self.tut = None;
            self.sel = 1;
            return None;
        }
        if let Some(s) = start_tutorial(ctx) {
            self.tut = None;
            return Some(s);
        }
        if ctx.lib.download.active() {
            ctx.play(Sfx::UiSelect);
            tut.waiting = true;
            tut.t = 0.0;
        } else {
            ctx.play(Sfx::UiError);
            self.flash = Some(("THE TUTORIAL SONG ISN'T DOWNLOADED YET - TRY TUTORIAL AGAIN LATER".into(), 5.0));
            self.tut = None;
            self.sel = 1;
        }
        None
    }

    fn draw_tutorial_prompt(&mut self, ctx: &mut Ctx) {
        let Some(tut) = self.tut.as_mut() else { return };
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let k = ease_out_expo(clamp01(tut.t / 0.35));
        let g = &ctx.gfx;
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.8 * k));
        let cy = vh / 2.0 - 40.0;
        let band_h = 250.0;
        let off = (1.0 - k) * vw;
        draw::poly(
            &[vec2(-off, cy - band_h / 2.0 + 40.0), vec2(vw - off, cy - band_h / 2.0 - 40.0), vec2(vw - off, cy + band_h / 2.0 - 40.0), vec2(-off, cy + band_h / 2.0 + 40.0)],
            alpha(scale_rgb(acc, 0.85), 0.95),
        );
        draw::hatch(Rect::new(0.0, cy - 170.0, vw, 340.0), 16.0, 1.0, alpha(WHITE, 0.04 * k));
        if tut.waiting {
            draw::text_stroke(g, F::Hero, "GETTING THE TUTORIAL", vw / 2.0, cy - 30.0, 84.0, 0.0, WHITE, scale_rgb(acc, 0.35), 4.0, Align::Center);
            let dl = &ctx.lib.download;
            let bar = Rect::new(vw / 2.0 - 300.0, cy + 40.0, 600.0, 10.0);
            draw::skew(bar, 6.0, alpha(WHITE, 0.25));
            draw::skew(Rect::new(bar.x, bar.y, bar.w * dl.fraction(), bar.h), 6.0, WHITE);
            let line = format!("{}  ·  {}", dl.headline(), dl.bytes_line().to_uppercase());
            draw::text_t(g, F::UiBold, &line, vw / 2.0, cy + 78.0, 15.0, 0.16, alpha(WHITE, 0.9), Align::Center);
            draw::text_t(g, F::UiSemi, "It starts by itself as soon as the song is here.", vw / 2.0, cy + 108.0, 17.0, 0.02, alpha(WHITE, 0.8), Align::Center);
        } else {
            draw::text_stroke(g, F::Hero, "FIRST TIME HERE?", vw / 2.0, cy - 40.0, 96.0, 0.0, WHITE, scale_rgb(acc, 0.35), 4.0, Align::Center);
            draw::text_t(g, F::UiSemi, "Learn the moves in a short tutorial on \"pretend\" (under 2 minutes).", vw / 2.0, cy + 34.0, 21.0, 0.02, alpha(WHITE, 0.9), Align::Center);
            draw::text_t(g, F::UiSemi, "You can always find it again under TUTORIAL.", vw / 2.0, cy + 66.0, 17.0, 0.02, alpha(WHITE, 0.7), Align::Center);
        }
        let labels: &[(&str, &str, bool)] = if tut.waiting { &[("ESC", "CANCEL", false)] } else { &[("ENTER", "PLAY TUTORIAL", true), ("ESC", "NOT NOW", false)] };
        let w = 400.0;
        let total = labels.len() as f32 * w + (labels.len() as f32 - 1.0) * 40.0;
        for (i, (key, label, yes)) in labels.iter().enumerate() {
            let r = Rect::new(vw / 2.0 - total / 2.0 + i as f32 * (w + 40.0), cy + 180.0, w, 70.0);
            let over = r.contains(ctx.ui.mouse);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                tut.click = Some(*yes);
            }
            let fill = if *yes { if over { WHITE } else { alpha(WHITE, 0.9) } } else if over { alpha(WHITE, 0.3) } else { alpha(WHITE, 0.15) };
            draw::skew(r, 18.0, alpha(fill, k));
            let tc = if *yes { scale_rgb(acc, 0.45) } else { WHITE };
            let kw = draw::keycap(g, r.x + 40.0, r.y + r.h / 2.0, key, 15.0, alpha(tc, k));
            draw::text_t(g, F::Hero, label, r.x + 60.0 + kw, r.y + r.h / 2.0, 32.0, 0.02, alpha(tc, k), Align::Left);
        }
    }
}

/// Simple vector icons for the mode panels.
pub fn draw_icon(kind: &str, c: Vec2, s: f32, col: Color, acc: Color) {
    match kind {
        "play" => {
            draw::poly(&[c + vec2(-s * 0.35, -s * 0.45), c + vec2(s * 0.5, 0.0), c + vec2(-s * 0.35, s * 0.45)], col);
            draw::outline(&[c + vec2(-s * 0.55, -s * 0.62), c + vec2(s * 0.75, 0.0), c + vec2(-s * 0.55, s * 0.62)], 2.0, alpha(acc, col.a), true);
        }
        "build" => {
            for i in 0..5 {
                let hgt = [0.5, 0.9, 0.65, 1.0, 0.4][i] * s;
                let x = c.x - s * 0.6 + i as f32 * s * 0.3;
                draw_rectangle(x, c.y + s * 0.45 - hgt, s * 0.18, hgt, col);
            }
            draw::diamond(c + vec2(s * 0.55, -s * 0.5), s * 0.16, alpha(acc, col.a));
        }
        "learn" => {
            draw::ring(c, s * 0.5, 3.0, col, 40);
            draw::poly(&[c + vec2(-s * 0.12, -s * 0.22), c + vec2(s * 0.22, 0.0), c + vec2(-s * 0.12, s * 0.22)], col);
            draw::sparkle(c + vec2(s * 0.5, -s * 0.5), s * 0.2, 0.0, alpha(acc, col.a));
        }
        "friends" => {
            for (dx, r, a) in [(-s * 0.22, s * 0.2, 1.0f32), (s * 0.24, s * 0.16, 0.7)] {
                let hc = c + vec2(dx, -s * 0.22);
                draw::ring(hc, r, 3.0, alpha(col, col.a * a), 28);
                draw::arc(hc + vec2(0.0, r * 2.9), r * 1.7, 3.0, std::f32::consts::PI * 1.15, std::f32::consts::PI * 1.85, alpha(col, col.a * a), 20);
            }
            draw::sparkle(c + vec2(s * 0.55, -s * 0.55), s * 0.16, 0.0, alpha(acc, col.a));
        }
        "gear" => {
            let n = 8;
            let mut pts = Vec::new();
            for i in 0..n * 4 {
                let a = i as f32 / (n * 4) as f32 * std::f32::consts::TAU;
                let r = if (i / 2) % 2 == 0 { s * 0.55 } else { s * 0.42 };
                pts.push(c + vec2(a.cos(), a.sin()) * r);
            }
            draw::outline(&pts, 3.0, col, true);
            draw::ring(c, s * 0.18, 3.0, alpha(acc, col.a), 24);
        }
        _ => {
            draw::sparkle(c, s * 0.6, 0.0, col);
            draw::sparkle(c + vec2(s * 0.55, -s * 0.45), s * 0.22, 0.0, alpha(acc, col.a));
        }
    }
}
