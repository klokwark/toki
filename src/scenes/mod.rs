pub mod boot;
pub mod calibrate;
pub mod credits;
pub mod editor;
pub mod game;
pub mod gothic;
pub mod results;
pub mod select;
pub mod settings;
pub mod title;
pub mod visualizer;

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
    draw::text_t(g, F::UiBold, "NOW PLAYING", tx, y - 24.0, 12.0, 0.36, alpha(acc, 0.95), Align::Left);
    let t = draw::fit(g, F::HeroB, &ctx.music.title.to_uppercase(), 24.0, 0.0, 420.0);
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
            Some(_) => ("FAILED".to_string(), CORAL),
            None => (format!("{} {:>3.0}%", j.stage, j.progress * 100.0), ctx.stage.accent),
        };
        draw::text_t(g, F::UiBold, &label, x + w - 16.0, y + 20.0, 13.0, 0.2, col, Align::Right);
        let bar = Rect::new(x + 18.0, y + 42.0, w - 36.0, 6.0);
        draw_rectangle(bar.x, bar.y, bar.w, bar.h, alpha(WHITE, 0.08));
        draw_rectangle(bar.x, bar.y, bar.w * j.progress, bar.h, col);
        if let Some(e) = &j.error {
            let e = draw::fit(g, F::Ui, e, 13.0, 0.0, w - 36.0);
            draw::text_t(g, F::Ui, &e, x + 18.0, y + 56.0, 13.0, 0.0, TEXT_DIM, Align::Left);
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

pub fn letterbox_lines(g: &crate::gfx::Gfx, color: Color) {
    draw_rectangle(0.0, 0.0, g.vw, 3.0, alpha(color, 0.6));
    draw_rectangle(0.0, g.vh - 3.0, g.vw, 3.0, alpha(color, 0.6));
}

pub fn fmt_pct(v: f32) -> String {
    format!("{:.2}%", v * 100.0)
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

pub fn blink(t: f32, speed: f32) -> f32 {
    0.55 + 0.45 * (t * speed).sin()
}

pub fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t), lerp(a.w, b.w, t), lerp(a.h, b.h, t))
}
