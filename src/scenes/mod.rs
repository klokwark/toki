pub mod boot;
pub mod builder_loading;
pub mod intro;
pub mod calibrate;
pub mod credits;
pub mod datalevel;
pub mod editor;
pub mod friends;
pub mod offset;
pub mod onboarding;
pub mod playerload;
pub mod playmenu;
pub mod pad_prompt;
pub mod report;
pub mod game;
pub mod gothic;
pub mod home;
pub mod splitgl;
pub mod splitscreen;
pub mod definite;
pub mod defgl;
pub mod login;
pub mod results;
pub mod mui;
pub mod select;
pub mod settings;
pub mod shell;
pub mod studio;
pub mod style;
pub mod title;
pub mod visualizer;
pub mod world;

use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::stage::StageLook;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

/// Stage look driven by the current menu music.
pub fn menu_look(ctx: &Ctx, beams: usize) -> StageLook {
    let b = ctx.beat();
    StageLook { beat: b.pulse, energy: b.energy, lights: 1.0, beams, ..Default::default() }
}

/// Bottom-left "NOW PLAYING" widget with a live mini spectrum.
pub fn now_playing(ctx: &mut Ctx, x: f32, y: f32) {
    if ctx.music.song_id.is_none() {
        return;
    }
    let id = ctx.music.song_id.clone().unwrap();
    let cover = ctx.lib.find(&id).cloned().and_then(|e| ctx.cover(&e));
    let g = &ctx.gfx;
    let acc = ctx.stage.accent;
    let cs = 74.0;
    let tx = x + cs + 18.0;
    if let Some(c) = cover {
        draw_rectangle(x - 3.0, y - cs / 2.0 - 3.0, cs + 6.0, cs + 6.0, alpha(WHITE, 0.85));
        draw_texture_ex(&c, x, y - cs / 2.0, WHITE, DrawTextureParams { dest_size: Some(vec2(cs, cs)), ..Default::default() });
    }
    draw::text_t(g, F::UiBold, t!("core.now_playing"), tx, y - 24.0, 12.0, 0.36, alpha(acc, 0.95), Align::Left);
    let t = draw::fit(g, F::HeroB, &crate::i18n::upper(&ctx.music.title), 24.0, 0.0, 420.0);
    draw::text_t(g, F::HeroB, &t, tx, y + 2.0, 24.0, 0.0, TEXT, Align::Left);
    draw::text_t(g, F::UiSemi, &ctx.music.artist, tx, y + 27.0, 15.0, 0.04, TEXT_DIM, Align::Left);
    // Mini spectrum, right of the text block.
    let sx = tx + draw::measure(g, F::HeroB, &t, 24.0, 0.0).max(180.0) + 24.0;
    for i in 0..16 {
        let v = ctx.music.spectrum[i * 2 + 1];
        let hgt = 3.0 + v * 30.0;
        draw_rectangle(sx + i as f32 * 6.0, y + 16.0 - hgt, 3.5, hgt, alpha(mix(acc, WHITE, 0.3), 0.45 + v * 0.55));
    }
}

/// Top-right import progress card.
pub fn import_status(ctx: &Ctx) {
    let jobs: Vec<_> = ctx.lib.jobs.iter().collect();
    if jobs.is_empty() {
        return;
    }
    let g = &ctx.gfx;
    let w = 420.0;
    let x = g.vw - w - 40.0;
    let mut y = 40.0;
    for j in jobs.iter().take(4) {
        let r = Rect::new(x, y, w, 64.0);
        draw::chamfer(r, 10.0, alpha(BG1, 0.92));
        draw::chamfer_line(r, 10.0, 1.0, alpha(ctx.stage.accent, 0.6));
        let name = draw::fit(g, F::UiBold, &j.name, 17.0, 0.0, w - 150.0);
        draw::text_t(g, F::UiBold, &name, x + 18.0, y + 20.0, 17.0, 0.0, TEXT, Align::Left);
        let (label, col) = match &j.error {
            Some(_) => (t!("core.import.failed").to_string(), CORAL),
            None => (format!("{} {:>3.0}%", j.stage, j.progress * 100.0), ctx.stage.accent),
        };
        draw::text_t(g, F::UiBold, &label, x + w - 16.0, y + 20.0, 13.0, 0.2, col, Align::Right);
        let bar = Rect::new(x + 18.0, y + 42.0, w - 36.0, 6.0);
        draw_rectangle(bar.x, bar.y, bar.w, bar.h, alpha(WHITE, 0.08));
        draw_rectangle(bar.x, bar.y, bar.w * j.progress, bar.h, col);
        if let Some(e) = &j.error {
            let e = draw::fit(g, F::Ui, e, 13.0, 0.0, w - 36.0);
            draw::text_t(g, F::Ui, &e, x + 18.0, y + 56.0, 13.0, 0.0, TEXT_DIM, Align::Left);
        } else if !j.detail.is_empty() {
            let d = draw::fit(g, F::Ui, &j.detail, 13.0, 0.0, w - 36.0);
            draw::text_t(g, F::Ui, &d, x + 18.0, y + 57.0, 13.0, 0.0, TEXT_DIM, Align::Left);
        }
        y += 74.0;
    }
}

/// Big screen title like "SONG SELECT" with a slanted accent bar.
pub fn screen_title(ctx: &Ctx, x: f32, y: f32, title: &str, sub: &str) {
    let g = &ctx.gfx;
    let acc = ctx.stage.accent;
    draw::text_fancy(g, F::Hero, title, x, y, 64.0, 0.0, WHITE, mix(acc, WHITE, 0.35), alpha(mix(BG0, acc, 0.4), 0.9), 0.0, Align::Left);
    let w = draw::measure(g, F::Hero, title, 64.0, 0.0);
    draw::skew(Rect::new(x + w + 18.0, y - 6.0, 46.0, 12.0), 8.0, acc);
    if !sub.is_empty() {
        draw::text_t(g, F::UiBold, sub, x + 4.0, y + 46.0, 16.0, 0.34, alpha(acc, 0.9), Align::Left);
    }
}

pub fn grade_color(grade: &str) -> Color {
    match grade {
        "SS" | "S" => AMBER,
        "A" => MINT,
        "B" => CYAN,
        "C" => IRIS,
        "D" => FUCHSIA,
        _ => CORAL,
    }
}

/// A verified update is ready: install it (macOS swaps the app bundle, Windows swaps the exe),
/// restart and quit — or say why this copy can't be replaced.
pub fn finish_update(ctx: &mut Ctx) {
    use crate::update::{install, Installed, State};
    if !matches!(ctx.updater.state, State::Ready(..)) {
        return;
    }
    let State::Ready(rel, path) = std::mem::replace(&mut ctx.updater.state, State::Idle) else { return };
    match install(&path, &rel) {
        Ok(Installed::Restarting) => {
            eprintln!("[update] installed v{}, restarting", rel.version);
            ctx.settings.save();
            ctx.quit = true;
        }
        Ok(Installed::Message(m)) => ctx.updater.state = State::Failed(m),
        Err(e) => ctx.updater.state = State::Failed(t!("core.update.failed", error = e)),
    }
}

/// Update banner (title screen, song select — never in a song):
/// "update vX.Y.Z available — UPDATE / LATER / SKIP THIS VERSION", notes in an expandable panel.
/// `at`: top-left corner. Returns the button clicked (0 update, 1 later, 2 skip, 3 dismiss, 4 notes).
pub fn update_banner(ctx: &mut Ctx, at: Vec2, w: f32) -> Option<u8> {
    use crate::update::State;
    let acc = ctx.stage.accent;
    let (title, notes, progress, error) = match &ctx.updater.state {
        State::Available(r) if !ctx.updater.later => (t!("core.update.available", version = r.version), r.notes.clone(), None, None),
        State::Downloading(r) => {
            let k = ctx.updater.done.load(std::sync::atomic::Ordering::Relaxed) as f64 / r.asset.size.max(1) as f64;
            (t!("core.update.downloading", version = r.version), String::new(), Some(k.clamp(0.0, 1.0) as f32), None)
        }
        State::Ready(r, _) => (t!("core.update.installing", version = r.version), String::new(), Some(1.0), None),
        State::Failed(e) if !ctx.updater.later => (t!("core.update.title").to_string(), String::new(), None, Some(e.clone())),
        _ => return None,
    };
    let g = &ctx.gfx;
    let r = Rect::new(at.x, at.y, w, 150.0);
    // 0.4.1: a dark slanted plate with a solid line in amber (coral on an error).
    let lc = if error.is_some() { CORAL } else { AMBER };
    let pts = shell::slant(r, 22.0);
    draw::poly(&pts.map(|p| p + vec2(6.0, 12.0)), alpha(BLACK, 0.3));
    draw::poly(&pts, shell::PLATE);
    draw::poly(&[vec2(r.x + 10.0, r.y + r.h + 4.0), vec2(r.x + r.w - 36.0, r.y + r.h + 4.0), vec2(r.x + r.w - 38.0, r.y + r.h + 8.0), vec2(r.x + 8.0, r.y + r.h + 8.0)], lc);
    let title = draw::fit(g, F::Hero, &title, 28.0, 0.02, w - 56.0);
    draw::text_t(g, F::Light, &title, r.x + 32.0, r.y + 34.0, 32.0, 0.0, WHITE, Align::Left);
    let mut clicked = None;
    if let Some(e) = &error {
        let e = draw::fit(g, F::UiSemi, e, 16.0, 0.0, w - 220.0);
        draw::text_t(g, F::UiSemi, &e, r.x + 28.0, r.y + 76.0, 16.0, 0.0, CORAL, Align::Left);
        if ctx.ui.chip(&ctx.gfx, "upd_ok", Rect::new(r.x + w - 170.0, r.y + 96.0, 140.0, 38.0), t!("core.common.ok"), false, acc) {
            clicked = Some(3);
        }
        return clicked;
    }
    if let Some(k) = progress {
        let bar = Rect::new(r.x + 28.0, r.y + 80.0, w - 60.0, 8.0);
        draw_rectangle(bar.x, bar.y + bar.h / 2.0 - 2.0, bar.w, 4.0, alpha(WHITE, 0.12));
        draw_rectangle(bar.x, bar.y + bar.h / 2.0 - 2.0, bar.w * k, 4.0, AMBER);
        draw::text_t(g, F::UiBold, &t!("core.update.checked", pct = format!("{:.0}", k * 100.0)), r.x + 28.0, r.y + 114.0, 13.0, 0.2, TEXT_DIM, Align::Left);
        return None;
    }
    let line = notes.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or(t!("core.update.ready_line"));
    let line = draw::fit(g, F::Ui, line.trim_start_matches(['-', '*', ' ']), 16.0, 0.0, w - 60.0);
    draw::text_t(g, F::Ui, &line, r.x + 28.0, r.y + 70.0, 16.0, 0.0, TEXT_DIM, Align::Left);
    let by = r.y + 96.0;
    // The buttons as wide as their words (German and Russian run long).
    let chip_w = |s: &str, min: f32| (draw::measure(&ctx.gfx, F::UiBold, s, 36.0 * 0.42, 0.08) + 36.0).max(min);
    let (update, later, skip, notes_l) = (t!("core.update.update"), t!("core.update.later"), t!("core.update.skip"), t!("core.update.notes"));
    let open = ctx.updater.notes_open;
    let bw = (draw::measure(&ctx.gfx, F::UiBold, update, 40.0 * 0.4, 0.14) + 56.0).max(190.0);
    let (lw, sw, nw) = (chip_w(later, 130.0), chip_w(skip, 170.0), chip_w(notes_l, 82.0));
    // Squeeze the gaps on a narrow banner.
    let gap = ((w - 56.0 - bw - lw - sw - nw) / 3.0).clamp(8.0, 22.0);
    let mut x = r.x + 28.0;
    if ctx.ui.button(&ctx.gfx, "upd_go", Rect::new(x, by, bw, 40.0), update, true) {
        clicked = Some(0);
    }
    x += bw + gap;
    if ctx.ui.chip(&ctx.gfx, "upd_later", Rect::new(x, by + 2.0, lw, 36.0), later, false, acc) {
        clicked = Some(1);
    }
    x += lw + gap;
    if ctx.ui.chip(&ctx.gfx, "upd_skip", Rect::new(x, by + 2.0, sw, 36.0), skip, false, acc) {
        clicked = Some(2);
    }
    x += sw + gap;
    if ctx.ui.chip(&ctx.gfx, "upd_notes", Rect::new(x, by + 2.0, nw, 36.0), if open { "▲" } else { notes_l }, open, acc) {
        clicked = Some(4);
    }
    if open {
        let lines: Vec<&str> = notes.lines().map(str::trim).filter(|l| !l.is_empty()).take(14).collect();
        let lines = if lines.is_empty() { vec![t!("core.update.no_notes")] } else { lines };
        let g = &ctx.gfx;
        let nr = Rect::new(r.x, r.y + r.h + 8.0, w, 24.0 + lines.len() as f32 * 26.0);
        draw::poly(&shell::slant(nr, 16.0), shell::PLATE);
        draw::outline(&shell::slant(nr, 16.0), 1.0, alpha(AMBER, 0.5), true);
        for (i, l) in lines.iter().enumerate() {
            let t = draw::fit(g, F::Ui, l, 16.0, 0.0, w - 56.0);
            draw::text_t(g, F::Ui, &t, nr.x + 28.0, nr.y + 24.0 + i as f32 * 26.0, 16.0, 0.0, TEXT, Align::Left);
        }
    }
    clicked
}

/// Act on a banner click (from a scene's update).
pub fn update_banner_click(ctx: &mut Ctx, c: u8) {
    use crate::update::State;
    match c {
        0 => ctx.updater.start_download(),
        1 => ctx.updater.later = true,
        4 => ctx.updater.notes_open = !ctx.updater.notes_open,
        2 => {
            if let State::Available(r) = &ctx.updater.state {
                ctx.settings.update_skip = Some(r.version.to_string());
                ctx.settings.save();
            }
            ctx.updater.state = State::Idle;
        }
        _ => ctx.updater.state = State::Idle,
    }
}

/// Toasts from the online features (friend requests, failed playlist edits, …), top right.
pub fn draw_toasts(ctx: &Ctx) {
    let g = &ctx.gfx;
    let toasts = &ctx.online.toasts;
    if toasts.is_empty() {
        return;
    }
    let w = 520.0f32.min(g.vw * 0.4);
    let x = g.vw - w - 36.0 - ctx.online.toast_inset;
    let mut y = 108.0;
    for t in toasts.iter().rev() {
        let left = crate::online::hub::TOAST_SECS - t.t;
        let k = ease_out_cubic(clamp01(t.t / 0.22)) * clamp01(left / 0.35);
        // Long messages (translations run longer) take a second line.
        let mut lines = crate::ui::wrap_text(g, F::UiSemi, &t.text, 17.0, 0.02, w - 40.0);
        if lines.len() > 2 {
            let rest = lines[1..].join(" ");
            lines.truncate(1);
            lines.push(draw::fit(g, F::UiSemi, &rest, 17.0, 0.02, w - 40.0));
        }
        let h = if lines.len() > 1 { 80.0 } else { 58.0 };
        // 0.4.1: a dark slanted plate that snaps in from the right, a diamond and a solid line
        // in the toast's colour.
        let e = ease_out_back(clamp01(t.t / 0.32));
        let r = Rect::new(x + (1.0 - e) * 80.0, y, w, h);
        let c = if t.good { MINT } else { CORAL };
        let pts = shell::slant(r, 16.0);
        draw::poly(&pts.map(|p| p + vec2(5.0, 10.0)), alpha(BLACK, 0.3 * k));
        draw::poly(&pts, alpha(shell::PLATE, shell::PLATE.a * k));
        draw::poly(&[vec2(r.x + 8.0, r.y + r.h + 3.0), vec2(r.x + r.w - 26.0, r.y + r.h + 3.0), vec2(r.x + r.w - 28.0, r.y + r.h + 7.0), vec2(r.x + 6.0, r.y + r.h + 7.0)], alpha(c, k));
        draw::diamond(vec2(r.x + 30.0, r.y + r.h / 2.0), 6.0, alpha(c, k));
        let y0 = r.y + r.h / 2.0 - (lines.len() as f32 - 1.0) * 11.0;
        for (i, l) in lines.iter().enumerate() {
            draw::text_t(g, F::UiSemi, l, r.x + 48.0, y0 + i as f32 * 22.0, 17.0, 0.02, alpha(TEXT, k), Align::Left);
        }
        y += h + 8.0;
    }
}
