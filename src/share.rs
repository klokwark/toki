//! Shareable result card: one press on the results screen (C, or X on a controller) saves a
//! 1600×900 PNG of the run in the game's own look, ready to post on TikTok, Discord or X.
//!
//! The card is drawn with the game's drawing code into an offscreen target at twice its size
//! (whatever the window size), read back, then box-filtered down, PNG-encoded and written on a
//! worker thread into Pictures/Toki (the data folder's `cards` when there is no Pictures folder
//! or it can't be written). OPEN FOLDER then shows the file in Finder / Explorer.

use std::path::{Path, PathBuf};

use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::{make_rt, rt_cam, Gfx};
use crate::online::net::{self, Job};
use crate::online::types::{thousands, ScoreResult};
use crate::scenes::game::{Judge, ResultData};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::util::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_down, is_key_pressed};

/// Card size in pixels (and in the virtual units it is laid out in).
pub const W: f32 = 1600.0;
pub const H: f32 = 900.0;
/// Supersampling: drawn at this multiple of the card size, averaged down on save.
const SS: usize = 2;
/// The upload may still be on its way when the card is asked for (or the cover still
/// loading): wait this long for the worldwide rank before drawing the card without it.
const RANK_WAIT: f32 = 4.0;

const PANEL: Color = hex(0x0d0a1e);

fn judge_color(j: Judge) -> Color {
    match j {
        Judge::Perfect => hex(0xff8fe6),
        Judge::Great => hex(0x5ab8ff),
        Judge::Good => hex(0x7ee36a),
        Judge::Miss => hex(0xff4d6a),
    }
}

// ====================================================================== what the card shows

/// Everything on a card, gathered when it is drawn.
pub struct Card {
    title: String,
    artist: String,
    id: String,
    /// "EXPERT" … or "TUTORIAL".
    diff: String,
    diff_color: Color,
    accent: Color,
    cover: Option<Texture2D>,
    score: u64,
    accuracy: f32,
    grade: String,
    failed: bool,
    /// How far into the song the run got (0..1), for failed runs.
    reached: f32,
    summary: &'static str,
    counts: [u32; 4],
    max_combo: u32,
    mods: Vec<String>,
    new_best: bool,
    auto: bool,
    rank: Option<u64>,
    prev_rank: Option<u64>,
    player: Option<String>,
    avatar: Option<Texture2D>,
    timeline: Vec<(f32, Judge)>,
    when: Stamp,
}

/// The ribbon over the grade (same wording as the results screen).
fn summary(failed: bool, full_combo: bool, counts: [u32; 4], tutorial: bool) -> &'static str {
    if failed {
        t!("core.card.failed")
    } else if full_combo && counts[1] == 0 && counts[2] == 0 {
        t!("core.card.all_perfect")
    } else if full_combo {
        t!("core.card.full_combo")
    } else if tutorial {
        t!("core.card.tutorial_clear")
    } else {
        t!("core.card.track_clear")
    }
}

/// Mod tags, as the game's HUD shows them (practice runs are no-fail: PRACTICE says it).
fn mod_tags(m: &crate::scenes::game::Mods) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if m.practice > 0 {
        v.push(if m.practice == 100 { t!("core.card.mod_practice").into() } else { t!("core.card.mod_practice_pct", p = m.practice) });
    }
    if m.auto {
        v.push(t!("core.card.mod_auto").into());
    }
    if m.no_fail && m.practice == 0 {
        v.push(t!("core.card.mod_no_fail").into());
    }
    if m.mirror {
        v.push(t!("core.card.mod_mirror").into());
    }
    v
}

/// The name shown on the card: tokigame.com display name, username, or the one remembered
/// for offline play.
fn player_name(user: Option<&crate::online::api::User>, remembered: Option<&str>) -> Option<String> {
    let from_user = user.map(|u| match u.display_name.as_deref().map(str::trim) {
        Some(d) if !d.is_empty() => d.to_string(),
        _ => u.username.trim().to_string(),
    });
    from_user.or_else(|| remembered.map(|s| s.trim().to_string())).filter(|n| !n.is_empty())
}

impl Card {
    fn new(ctx: &mut Ctx, d: &ResultData, online: Option<&ScoreResult>) -> Card {
        let user = ctx.account.user.clone();
        let player = player_name(user.as_ref(), ctx.settings.account_name.as_deref());
        let avatar = user.as_ref().and_then(|u| u.image.as_deref()).and_then(|p| ctx.online.images.get(p));
        let mods = mod_tags(&d.mods);
        let e = &d.entry;
        Card {
            title: e.meta.title.clone(),
            artist: e.meta.artist.clone(),
            id: e.id.clone(),
            diff: if d.tutorial { t!("core.card.tutorial").into() } else { d.diff.name().into() },
            diff_color: d.diff.color(),
            accent: e.accent(),
            cover: ctx.cover(e),
            score: d.score,
            accuracy: d.accuracy,
            grade: d.grade.clone(),
            failed: d.failed,
            reached: d.timeline.iter().map(|(x, _)| *x).fold(0.0, f32::max).clamp(0.0, 1.0),
            summary: summary(d.failed, d.full_combo, d.counts, d.tutorial),
            counts: d.counts,
            max_combo: d.max_combo,
            mods,
            new_best: (d.new_best || online.is_some_and(|r| r.new_best)) && !d.mods.auto,
            auto: d.mods.auto,
            rank: online.and_then(|r| r.rank),
            prev_rank: online.and_then(|r| r.previous_rank),
            player,
            avatar,
            timeline: d.timeline.clone(),
            when: now_local(),
        }
    }

    fn file_name(&self) -> String {
        file_name(&self.title, &self.id, &self.diff, self.when)
    }
}

// ====================================================================== drawing

/// Square crop of a texture (covers and avatars are drawn square whatever their shape).
fn square_uv(t: &Texture2D) -> (Vec2, Vec2) {
    let (w, h) = (t.width().max(1.0), t.height().max(1.0));
    if w > h {
        let u = (1.0 - h / w) / 2.0;
        (vec2(u, 0.0), vec2(1.0 - u, 1.0))
    } else {
        let v = (1.0 - w / h) / 2.0;
        (vec2(0.0, v), vec2(1.0, 1.0 - v))
    }
}

/// Texture (square-cropped) on a convex polygon inside `r`; per-vertex tint.
fn tex_poly(t: &Texture2D, r: Rect, pts: &[Vec2], tint: &[Color]) {
    let (uv0, uv1) = square_uv(t);
    let vertices = pts
        .iter()
        .zip(tint)
        .map(|(p, c)| {
            let f = (*p - r.point()) / r.size();
            let uv = uv0 + (uv1 - uv0) * f;
            Vertex::new(p.x, p.y, 0.0, uv.x, uv.y, *c)
        })
        .collect();
    let mut indices = Vec::new();
    for i in 1..pts.len() as u16 - 1 {
        indices.extend_from_slice(&[0, i, i + 1]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: Some(t.clone()) });
}

/// Cut-corner picture with a white frame (cover, avatar). Without a picture: the colour
/// `fallback`, with a diamond when `pattern` (a cover that hasn't loaded).
fn framed(t: Option<&Texture2D>, r: Rect, cut: f32, frame: f32, fallback: Color, pattern: bool) {
    let o = Rect::new(r.x - frame, r.y - frame, r.w + frame * 2.0, r.h + frame * 2.0);
    draw::chamfer(Rect::new(o.x + frame * 1.5, o.y + frame * 2.5, o.w, o.h), cut + frame, alpha(BLACK, 0.45));
    draw::chamfer(o, cut + frame * 0.6, WHITE);
    let pts = draw::chamfer_pts(r, cut);
    match t {
        Some(t) => tex_poly(t, r, &pts, &[WHITE; 6]),
        None => {
            let (top, bottom) = (fallback, scale_rgb(fallback, 0.35));
            let at = |p: &Vec2| mix(top, bottom, (p.y - r.y) / r.h);
            let verts: Vec<Vertex> = pts.iter().map(|p| Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, at(p))).collect();
            draw_mesh(&Mesh { vertices: verts, indices: vec![0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5], texture: None });
            if pattern {
                let c = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
                draw::diamond(c, r.w * 0.26, alpha(WHITE, 0.25));
                draw::diamond_line(c, r.w * 0.36, 3.0, alpha(WHITE, 0.6));
            }
        }
    }
}

/// Title in up to `max_lines` lines, shrinking from `size` until it fits `max_w`.
fn wrap(g: &Gfx, f: F, text: &str, max_w: f32, mut size: f32, min: f32, max_lines: usize) -> (Vec<String>, f32) {
    let words: Vec<&str> = text.split_whitespace().collect();
    loop {
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for w in &words {
            let test = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
            if cur.is_empty() || draw::measure(g, f, &test, size, 0.0) <= max_w {
                cur = test;
            } else {
                lines.push(std::mem::take(&mut cur));
                cur = w.to_string();
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        let widest = lines.iter().map(|l| draw::measure(g, f, l, size, 0.0)).fold(0.0, f32::max);
        if (lines.len() <= max_lines && widest <= max_w) || size <= min {
            if lines.len() > max_lines {
                let rest = lines[max_lines - 1..].join(" ");
                lines.truncate(max_lines - 1);
                lines.push(rest);
            }
            let lines = lines.iter().map(|l| draw::fit(g, f, l, size, 0.0, max_w)).collect();
            return (lines, size);
        }
        size = (size * 0.92).max(min);
    }
}

/// The stage: purple / fuchsia gradient, the song's cover faded in on the right, big
/// translucent diamonds, spotlight beams and sparkle dust.
fn backdrop(g: &Gfx, c: &Card, grade_at: Vec2, grade_col: Color) {
    draw::quad(
        [vec2(0.0, 0.0), vec2(W, 0.0), vec2(W, H), vec2(0.0, H)],
        [mix(BG0, IRIS, 0.34), mix(BG0, IRIS, 0.18), mix(BG0, FUCHSIA, 0.24), mix(BG0, IRIS, 0.10)],
    );
    if let Some(t) = &c.cover {
        // Fades in from transparent on the left: no hard edge against the stage.
        let s = H * 1.16;
        let r = Rect::new(W - s * 0.80, (H - s) / 2.0, s, s);
        let (a0, a1) = (Color::new(0.5, 0.46, 0.6, 0.0), Color::new(0.5, 0.46, 0.6, 0.5));
        tex_poly(t, r, &[r.point(), vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h), vec2(r.x, r.y + r.h)], &[a0, a1, a1, a0]);
    }
    draw::grad_v(Rect::new(0.0, 0.0, W, H * 0.3), alpha(BG0, 0.35), alpha(BG0, 0.0));
    draw::grad_v(Rect::new(0.0, H * 0.62, W, H * 0.38), alpha(BG0, 0.0), alpha(BG0, 0.7));
    draw::diamond(vec2(W * 0.81, H * 0.42), H * 0.47, alpha(brighten(IRIS, 0.4), 0.045));
    draw::diamond_line(vec2(W * 0.81, H * 0.42), H * 0.55, 2.0, alpha(brighten(FUCHSIA, 0.45), 0.10));
    draw::diamond_line(vec2(W * 0.10, H * 0.80), H * 0.30, 2.0, alpha(brighten(IRIS, 0.5), 0.07));
    draw::diamond(vec2(W * 0.46, H * 0.04), H * 0.17, alpha(brighten(IRIS, 0.5), 0.04));

    g.additive(true);
    draw::glow_ellipse_raw(g, vec2(W * 0.55, H * 1.08), W * 0.62, H * 0.5, alpha(FUCHSIA, 0.24));
    draw::glow_ellipse_raw(g, vec2(W * 0.18, -H * 0.12), W * 0.5, H * 0.45, alpha(IRIS, 0.26));
    draw::glow_raw(g, grade_at, 400.0, alpha(grade_col, 0.20));
    // Spotlight beams from above the frame.
    let beam = brighten(IRIS, 0.45);
    for (fx, ang, inten) in [(0.12f32, 1.22f32, 0.8f32), (0.42, 1.78, 0.55), (0.70, 1.36, 0.7), (0.95, 2.0, 0.6)] {
        let src = vec2(W * fx, -50.0);
        let dir = vec2(ang.cos(), ang.sin());
        let nrm = vec2(-dir.y, dir.x);
        let end = src + dir * H * 1.3;
        for (k, (wd, al)) in [(0.55f32, 0.10f32), (1.0, 0.055), (1.6, 0.03)].iter().enumerate() {
            let w0 = 10.0 + k as f32 * 8.0;
            let w1 = 140.0 * wd;
            let c0 = alpha(beam, al * inten * 1.5);
            let c1 = alpha(beam, 0.0);
            draw::quad([src - nrm * w0, src + nrm * w0, end + nrm * w1, end - nrm * w1], [c0, c0, c1, c1]);
        }
        draw::glow_raw(g, src + dir * 60.0, 64.0, alpha(WHITE, 0.2 * inten));
    }
    // Dust and sparkles (the same field for every run of a song).
    let mut rng = Rng::new(hash_str(&c.id) ^ 0x70c1);
    for _ in 0..90 {
        let p = vec2(rng.f32() * W, rng.f32() * H);
        let size = rng.range(1.0, 3.2);
        let tw = rng.f32();
        let col = alpha(brighten(IRIS, 0.6), 0.25 + 0.5 * tw);
        if rng.chance(0.12) {
            draw::sparkle(p, size * 3.4 * (0.7 + 0.5 * tw), rng.range(0.0, 1.0), col);
            draw::glow_raw(g, p, size * 8.0, alpha(IRIS, 0.15 * tw));
        } else {
            draw::glow_raw(g, p, size * 3.0, col);
        }
    }
    g.additive(false);
}

/// Draw the card in card coordinates (W × H).
fn draw_card(g: &Gfx, c: &Card) {
    let acc = c.accent;
    let gc = if c.failed { CORAL } else { crate::scenes::grade_color(&c.grade) };
    let gcen = vec2(1290.0, 392.0);
    backdrop(g, c, gcen, gc);
    let x0 = 64.0;
    let colw = 940.0;

    // ---- header: cover, difficulty (+ mods), title, artist
    let cov = Rect::new(x0, 60.0, 264.0, 264.0);
    g.additive(true);
    draw::glow_raw(g, vec2(cov.x + cov.w / 2.0, cov.y + cov.h / 2.0), 300.0, alpha(acc, 0.22));
    g.additive(false);
    framed(c.cover.as_ref(), cov, 26.0, 6.0, acc, true);
    {
        let tx = cov.x + cov.w + 44.0;
        let max_w = x0 + colw - tx;
        let (lines, size) = wrap(g, F::Hero, &c.title.to_uppercase(), max_w, 78.0, 34.0, 2);
        let artist = draw::fit(g, F::UiBold, &c.artist.to_uppercase(), 22.0, 0.18, max_w);
        // Pill, title lines and artist as one block, centred on the cover.
        let pill_h = 36.0;
        let line_h = size * 0.98;
        let block = pill_h + 26.0 + size * 0.72 + line_h * (lines.len() as f32 - 1.0) + 22.0 + 22.0;
        let top = cov.y + (cov.h - block) / 2.0;
        let pw = draw::measure(g, F::HeroB, &c.diff, 22.0, 0.04) + 40.0;
        draw::skew(Rect::new(tx, top, pw, pill_h), 10.0, c.diff_color);
        draw::text_t(g, F::HeroB, &c.diff, tx + pw / 2.0 + 5.0, top + pill_h / 2.0, 22.0, 0.04, BG0, Align::Center);
        let mut mx = tx + pw + 18.0;
        for m in &c.mods {
            let w = draw::measure(g, F::UiBold, m, 16.0, 0.16) + 30.0;
            let r = Rect::new(mx, top + 2.0, w, pill_h - 4.0);
            draw::skew(r, 9.0, alpha(AMBER, 0.14));
            draw::skew_line(r, 9.0, 2.0, AMBER);
            draw::text_t(g, F::UiBold, m, r.x + w / 2.0 + 4.0, r.y + r.h / 2.0, 16.0, 0.16, AMBER, Align::Center);
            mx += w + 12.0;
        }
        let mut y = top + pill_h + 26.0 + size * 0.36;
        for l in &lines {
            draw::text_t(g, F::Hero, l, tx - 3.0, y, size, 0.0, WHITE, Align::Left);
            y += line_h;
        }
        draw::text_t(g, F::UiBold, &artist, tx, y - line_h + size * 0.36 + 34.0, 22.0, 0.18, TEXT_DIM, Align::Left);
    }

    // ---- score panel: score, accuracy, max combo
    let sr = Rect::new(x0, 356.0, colw, 168.0);
    {
        draw::chamfer(sr, 22.0, alpha(PANEL, 0.84));
        draw_rectangle(sr.x, sr.y, 8.0, sr.h, acc);
        draw::text_t(g, F::UiBold, t!("core.card.score"), sr.x + 40.0, sr.y + 36.0, 17.0, 0.42, TEXT_DIM, Align::Left);
        let dx = sr.x + 610.0;
        let st = thousands(c.score);
        let size = 100.0f32.min(100.0 * (dx - sr.x - 80.0) / draw::measure(g, F::Hero, &st, 100.0, 0.0).max(1.0));
        draw::text_fancy(g, F::Hero, &st, sr.x + 36.0, sr.y + 102.0, size, 0.0, WHITE, brighten(acc, 0.35), scale_rgb(acc, 0.25), 0.0, Align::Left);
        draw_line(dx, sr.y + 26.0, dx, sr.y + sr.h - 26.0, 1.5, alpha(TEXT_DIM, 0.3));
        // Accuracy with a bar.
        let ax = dx + 36.0;
        let aw = sr.x + sr.w - 40.0 - ax;
        draw::text_t(g, F::UiBold, t!("core.card.accuracy"), ax + 2.0, sr.y + 36.0, 17.0, 0.42, TEXT_DIM, Align::Left);
        let at = crate::util::fmt_pct(c.accuracy * 100.0, 2);
        let size = 64.0f32.min(64.0 * aw / draw::measure(g, F::Hero, &at, 64.0, 0.0).max(1.0));
        draw::text_t(g, F::Hero, &at, ax, sr.y + 92.0, size, 0.0, WHITE, Align::Left);
        let bar = Rect::new(ax, sr.y + 130.0, aw, 8.0);
        draw::skew(bar, 4.0, alpha(WHITE, 0.08));
        draw::skew_grad(Rect::new(bar.x, bar.y, bar.w * c.accuracy.clamp(0.0, 1.0), bar.h), 4.0, alpha(acc, 0.55), acc);
        if c.new_best {
            let nb = t!("core.card.new_best");
            let tw = (draw::measure(g, F::Hero, nb, 28.0, 0.02) + 48.0).max(196.0);
            let tag = Rect::new(sr.x + 400.0, sr.y - 24.0, tw, 48.0);
            draw::skew(tag, 14.0, FUCHSIA);
            draw::text_t(g, F::Hero, nb, tag.x + tag.w / 2.0 + 6.0, tag.y + 24.0, 28.0, 0.02, WHITE, Align::Center);
        }
    }

    // ---- judgement tiles, then max combo
    let ty = sr.y + sr.h + 24.0;
    let rows = [Judge::Perfect, Judge::Great, Judge::Good, Judge::Miss];
    let (gap, combo_gap) = (14.0, 30.0);
    let tw = (colw - 3.0 * gap - combo_gap) / 5.0;
    let tile = |r: Rect, label: &str, value: &str, col: Color, rb: f32| {
        draw::chamfer(r, 14.0, alpha(PANEL, 0.84));
        draw_rectangle(r.x, r.y, r.w, 5.0, col);
        let ls = 25.0f32.min(25.0 * (r.w - 26.0) / draw::measure(g, F::Hero, label, 25.0, 0.0).max(1.0));
        draw::text_fancy(g, F::Hero, label, r.x + r.w / 2.0, r.y + 36.0, ls, 0.0, brighten(col, 0.4), col, alpha(BG0, 0.0), rb, Align::Center);
        draw::text_t(g, F::Hero, value, r.x + r.w / 2.0, r.y + 86.0, 52.0, 0.0, WHITE, Align::Center);
    };
    for (i, j) in rows.iter().enumerate() {
        let r = Rect::new(x0 + i as f32 * (tw + gap), ty, tw, 124.0);
        let rb = if *j == Judge::Perfect { 0.62 } else { 0.0 };
        tile(r, j.label(), &c.counts[i].to_string(), judge_color(*j), rb);
    }
    tile(Rect::new(x0 + colw - tw, ty, tw, 124.0), t!("core.card.max_combo"), &format!("{}x", c.max_combo), brighten(acc, 0.2), 0.0);

    // ---- timeline: every judgement across the song
    let tl = Rect::new(x0, ty + 124.0 + 20.0, colw, 52.0);
    {
        draw::chamfer(tl, 10.0, alpha(PANEL, 0.7));
        for (x, j) in &c.timeline {
            let (yy, h) = match j {
                Judge::Perfect => (0.3, 14.0),
                Judge::Great => (0.5, 12.0),
                Judge::Good => (0.66, 10.0),
                Judge::Miss => (0.8, 16.0),
            };
            let px = tl.x + 14.0 + x.clamp(0.0, 1.0) * (tl.w - 28.0);
            draw_rectangle(px - 0.8, tl.y + tl.h * yy - h / 2.0, 1.8, h, alpha(judge_color(*j), 0.8));
        }
    }

    // ---- grade (right): ribbon, tick ring, the letter (or FAILED), worldwide rank
    {
        let ribbon = if c.failed { t!("core.card.reached", pct = crate::util::fmt_pct((c.reached * 100.0).floor(), 0)) } else { c.summary.to_string() };
        let rw = draw::measure(g, F::Hero, &ribbon, 34.0, 0.06) + 70.0;
        let rr = Rect::new(gcen.x - rw / 2.0, 70.0, rw, 56.0);
        draw::skew(rr, 16.0, gc);
        draw::text_t(g, F::Hero, &ribbon, gcen.x + 8.0, rr.y + 28.0, 34.0, 0.06, BG0, Align::Center);
        for i in 0..60 {
            let ang = i as f32 / 60.0 * std::f32::consts::TAU + 0.12;
            let d = vec2(ang.cos(), ang.sin());
            let (r0, r1) = if i % 5 == 0 { (176.0, 206.0) } else { (185.0, 198.0) };
            let major = i % 5 == 0;
            draw_line(gcen.x + d.x * r0, gcen.y + d.y * r0, gcen.x + d.x * r1, gcen.y + d.y * r1, if major { 3.0 } else { 1.5 }, alpha(if major { WHITE } else { gc }, 0.7));
        }
        draw::ring(gcen, 162.0, 3.0, alpha(gc, 0.55), 128);
        if c.failed {
            let failed = t!("core.card.failed");
            let fs = 86.0f32.min(86.0 * 300.0 / draw::measure(g, F::Hero, failed, 86.0, 0.0).max(1.0));
            draw::text_fancy(g, F::Hero, failed, gcen.x - 6.0, gcen.y - 4.0, fs, 0.0, WHITE, CORAL, scale_rgb(CORAL, 0.25), 0.0, Align::Center);
        } else {
            let size = if c.grade.chars().count() > 1 { 200.0 } else { 260.0 };
            draw::grade(g, &c.grade, vec2(gcen.x - 8.0, gcen.y - 6.0), size * 0.72, 1.0);
        }
        if let Some(rank) = c.rank {
            let main = t!("core.card.worldwide", rank = thousands(rank));
            let y = gcen.y + 252.0;
            draw::text_fancy(g, F::Hero, &main, gcen.x, y, 42.0, 0.02, WHITE, brighten(AMBER, 0.2), scale_rgb(AMBER, 0.2), 0.0, Align::Center);
            if let Some(p) = c.prev_rank.filter(|p| *p > rank) {
                draw::text_t(g, F::UiBold, &t!("core.card.from_rank", rank = thousands(p)), gcen.x, y + 44.0, 17.0, 0.2, MINT, Align::Center);
            }
        }
    }

    // ---- bottom band: player, date, tokigame.com, logo
    {
        let by = 770.0;
        draw::grad_h(Rect::new(x0, by - 1.0, W - x0 * 2.0, 2.0), alpha(IRIS, 0.9), alpha(FUCHSIA, 0.9));
        draw::diamond(vec2(x0, by), 5.0, IRIS);
        draw::diamond(vec2(W - x0, by), 5.0, FUCHSIA);
        let cy = by + 64.0;
        let av = Rect::new(x0 + 6.0, cy - 34.0, 68.0, 68.0);
        let tx = av.x + av.w + 28.0;
        let name = if c.auto { Some(t!("core.card.autoplay").to_string()) } else { c.player.clone() };
        let mut x = x0;
        if let Some(name) = name {
            if c.auto {
                crate::logo::draw_logo(g, 1, vec2(av.x + av.w / 2.0, av.y + av.h / 2.0 - 6.0), 0.48, 1.0, 0.0, 0.0, IRIS, IRIS);
            } else {
                framed(c.avatar.as_ref(), av, 12.0, 4.0, mix(IRIS, FUCHSIA, 0.35), false);
                if c.avatar.is_none() {
                    let init: String = name.chars().next().map(|ch| crate::i18n::upper(&ch.to_string())).unwrap_or_default();
                    draw::text_t(g, F::Hero, &init, av.x + av.w / 2.0, av.y + av.h / 2.0, 38.0, 0.0, WHITE, Align::Center);
                }
            }
            let n = draw::fit(g, F::Hero, &name, 40.0, 0.0, 470.0);
            draw::text_t(g, F::UiBold, t!("core.card.played_by"), tx + 2.0, cy - 20.0, 15.0, 0.36, TEXT_DIM, Align::Left);
            draw::text_t(g, F::Hero, &n, tx, cy + 16.0, 40.0, 0.0, WHITE, Align::Left);
            x = tx + draw::measure(g, F::Hero, &n, 40.0, 0.0).max(140.0) + 48.0;
            draw_line(x - 24.0, cy - 30.0, x - 24.0, cy + 30.0, 1.5, alpha(TEXT_DIM, 0.3));
        }
        draw::text_t(g, F::UiBold, t!("core.card.played_on"), x + 2.0, cy - 20.0, 15.0, 0.36, TEXT_DIM, Align::Left);
        draw::text_t(g, F::HeroB, &c.when.date_label(), x, cy + 14.0, 30.0, 0.02, TEXT, Align::Left);

        // Logo on the right, the website next to it.
        let xs = 0.21;
        let lc = vec2(W - x0 - 564.0 * xs, cy);
        crate::logo::draw_logo(g, 0, lc, xs / 0.78, 1.0, 0.6, 0.0, IRIS, IRIS);
        let lx = lc.x - 500.0 * xs - 36.0;
        draw::text_t(g, F::UiBold, "tokigame.com", lx, cy + 2.0, 24.0, 0.06, TEXT, Align::Right);
    }
}

/// Render the card offscreen (at SS× its size, whatever the window) and read it back.
fn render(g: &mut Gfx, c: &Card) -> Image {
    let rt = make_rt(W as u32 * SS as u32, H as u32 * SS as u32);
    let saved = (g.scale, g.shake, g.ui_pass);
    // Offscreen pass: SS pixels per card unit, no shake, gl_FragCoord in target space.
    g.scale = SS as f32;
    g.shake = Vec2::ZERO;
    g.ui_pass = false;
    // Twice: the card's big text adds many glyphs to the font atlases, and an atlas that runs
    // out of room re-packs every glyph, garbling text already drawn in the batch. The first
    // pass only fills the atlases; nothing new is rasterized in the second.
    for _ in 0..2 {
        set_camera(&rt_cam(&rt, W, H));
        clear_background(BG0);
        draw_card(g, c);
        gl_use_default_material();
        // Run the batched draw calls now.
        unsafe { get_internal_gl().flush() };
    }
    let img = rt.texture.get_texture_data();
    (g.scale, g.shake, g.ui_pass) = saved;
    g.resume_scene();
    img
}

// ====================================================================== saving

/// Box-filter `src` (`w`×`h`, `ch_in` channels) down by `f`, keeping RGB; `out_ch` 4 adds an
/// opaque alpha. The card is opaque: offscreen blending can leave alpha below 1, so it is
/// never read.
fn shrink(src: &[u8], w: usize, h: usize, ch_in: usize, f: usize, out_ch: usize) -> Vec<u8> {
    let (ow, oh) = (w / f, h / f);
    let mut out = vec![255u8; ow * oh * out_ch];
    let n = (f * f) as u32;
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = [0u32; 3];
            for dy in 0..f {
                let row = ((oy * f + dy) * w + ox * f) * ch_in;
                for dx in 0..f {
                    let p = row + dx * ch_in;
                    sum[0] += src[p] as u32;
                    sum[1] += src[p + 1] as u32;
                    sum[2] += src[p + 2] as u32;
                }
            }
            let o = (oy * ow + ox) * out_ch;
            for k in 0..3 {
                out[o + k] = ((sum[k] + n / 2) / n) as u8;
            }
        }
    }
    out
}

/// Where cards go: Pictures/Euphonia, or the data folder when there is no Pictures folder.
fn card_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(p) = dirs::picture_dir() {
        v.push(p.join("Euphonia"));
    }
    v.push(crate::song::data_dir().join("cards"));
    v
}

/// `name` in `dir`, or `name-2`, `name-3` … if taken.
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let stem = name.trim_end_matches(".png");
    (2..1000).map(|i| dir.join(format!("{stem}-{i}.png"))).find(|p| !p.exists()).unwrap_or(p)
}

const THUMB: usize = 5;

struct Saved {
    path: PathBuf,
    /// Small preview for the results screen (RGBA).
    thumb: (u16, u16, Vec<u8>),
}

fn write_png(dir: &Path, name: &str, rgb: &[u8], w: u32, h: u32) -> Result<PathBuf, String> {
    use image::ImageEncoder;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = unique_path(dir, name);
    let part = path.with_extension("png.part");
    let res = (|| {
        let file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut out = std::io::BufWriter::new(file);
        image::codecs::png::PngEncoder::new_with_quality(&mut out, image::codecs::png::CompressionType::Best, image::codecs::png::FilterType::Adaptive)
            .write_image(rgb, w, h, image::ColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        std::io::Write::flush(&mut out).map_err(|e| e.to_string())?;
        drop(out);
        std::fs::rename(&part, &path).map_err(|e| e.to_string())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(path)
}

/// Worker thread: downsample, encode, write (first folder that works).
fn save(img: Image, name: String) -> Result<Saved, String> {
    let (w, h) = (img.width as usize, img.height as usize);
    let rgb = shrink(&img.bytes, w, h, 4, SS, 3);
    let (ow, oh) = (w / SS, h / SS);
    // The first failure (Pictures) is the one worth showing.
    let mut err: Option<String> = None;
    for dir in card_dirs() {
        match write_png(&dir, &name, &rgb, ow as u32, oh as u32) {
            Ok(path) => {
                let thumb = shrink(&rgb, ow, oh, 3, THUMB, 4);
                return Ok(Saved { path, thumb: ((ow / THUMB) as u16, (oh / THUMB) as u16, thumb) });
            }
            Err(e) => {
                elog!("[share] {}: {e}", dir.display());
                err.get_or_insert(format!("{}: {e}", pretty_dir(&dir, dirs::home_dir().as_deref())));
            }
        }
    }
    Err(err.unwrap_or_else(|| t!("core.card.no_folder").into()))
}

/// Show the saved card in the file manager (Finder / Explorer select it).
pub(crate) fn reveal(path: &Path) {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let child = Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(windows)]
    let child = {
        use std::os::windows::process::CommandExt;
        // Explorer wants the quotes around the path only: /select,"C:\…\card.png".
        Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn()
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let child = Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn();
    match child {
        // Reap it so no zombie is left behind.
        Ok(mut c) => {
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
        Err(e) => elog!("[share] couldn't open the folder: {e}"),
    }
}

/// Like `draw::fit`, but keeps the end (paths: the folder's own name matters most).
fn fit_left(g: &Gfx, f: F, s: &str, size: f32, max_w: f32) -> String {
    if draw::measure(g, f, s, size, 0.0) <= max_w {
        return s.to_string();
    }
    let mut chars: Vec<char> = s.chars().collect();
    while !chars.is_empty() {
        chars.remove(0);
        let t: String = std::iter::once('…').chain(chars.iter().copied()).collect();
        if draw::measure(g, f, &t, size, 0.0) <= max_w {
            return t;
        }
    }
    String::new()
}

/// The folder for display: home shortened to `~` (just the rest on Windows).
fn pretty_dir(dir: &Path, home: Option<&Path>) -> String {
    if let Some(rest) = home.and_then(|h| dir.strip_prefix(h).ok()) {
        if cfg!(windows) {
            return rest.display().to_string();
        }
        return Path::new("~").join(rest).display().to_string();
    }
    dir.display().to_string()
}

// ====================================================================== names and dates

/// A local date and time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub y: i64,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
}

impl Stamp {
    /// "16 NOV 2026" (each language its own way: "16. NOV. 2026", "2026年11月16日" …)
    fn date_label(&self) -> String {
        let months: Vec<&str> = t!("core.date.months").split(' ').collect();
        let month = months.get((self.mo.clamp(1, 12) - 1) as usize).copied().unwrap_or("");
        t!("core.date.format", d = self.d, month = month, y = self.y)
    }
}

/// UTC date and time of a unix time (days-from-civil inverted, Howard Hinnant).
fn civil(secs: i64) -> Stamp {
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if mo <= 2 { 1 } else { 0 };
    Stamp { y, mo, d, h: (tod / 3600) as u32, mi: (tod % 3600 / 60) as u32, s: (tod % 60) as u32 }
}

/// Local time from the C library (libc / kernel32 are linked anyway); None if unavailable.
#[cfg(all(unix, target_pointer_width = "64"))]
fn local_time(secs: i64) -> Option<Stamp> {
    use std::os::raw::{c_char, c_int, c_long};
    #[repr(C)]
    #[allow(dead_code)]
    struct Tm {
        sec: c_int,
        min: c_int,
        hour: c_int,
        mday: c_int,
        mon: c_int,
        year: c_int,
        wday: c_int,
        yday: c_int,
        isdst: c_int,
        gmtoff: c_long,
        zone: *const c_char,
        /// Room for fields some C library might add.
        spare: [u64; 8],
    }
    extern "C" {
        fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    }
    // SAFETY: localtime_r only writes the struct we pass (zeroed, larger than `struct tm`).
    let mut tm: Tm = unsafe { std::mem::zeroed() };
    if unsafe { localtime_r(&secs, &mut tm) }.is_null() {
        return None;
    }
    Some(Stamp { y: tm.year as i64 + 1900, mo: (tm.mon + 1) as u32, d: tm.mday as u32, h: tm.hour as u32, mi: tm.min as u32, s: tm.sec as u32 })
}

#[cfg(windows)]
fn local_time(_secs: i64) -> Option<Stamp> {
    #[repr(C)]
    #[allow(dead_code)]
    struct SystemTime {
        year: u16,
        month: u16,
        dow: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(out: *mut SystemTime);
    }
    // SAFETY: GetLocalTime fills the SYSTEMTIME we pass.
    let mut st: SystemTime = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    Some(Stamp { y: st.year as i64, mo: st.month as u32, d: st.day as u32, h: st.hour as u32, mi: st.minute as u32, s: st.second as u32 })
}

#[cfg(not(any(all(unix, target_pointer_width = "64"), windows)))]
fn local_time(_secs: i64) -> Option<Stamp> {
    None
}

fn now_local() -> Stamp {
    let secs = now_unix() as i64;
    local_time(secs).filter(|s| (2000..3000).contains(&s.y) && (1..=12).contains(&s.mo) && (1..=31).contains(&s.d)).unwrap_or_else(|| civil(secs))
}

/// Local date and time of any unix time (file dates), at the clock's offset from UTC right now:
/// a date on the other side of a daylight-saving change can be an hour off.
pub(crate) fn local_stamp(secs: i64) -> Stamp {
    let now = now_unix() as i64;
    let (l, u) = (now_local(), civil(now));
    let day = |s: &Stamp| (s.y, s.mo, s.d);
    let sod = |s: &Stamp| (s.h * 3600 + s.mi * 60 + s.s) as i64;
    let days = match day(&l).cmp(&day(&u)) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    };
    // Offsets are whole quarter hours.
    let off = ((days * 86400 + sod(&l) - sod(&u)) as f64 / 900.0).round() as i64 * 900;
    civil(secs + off)
}

/// Up to `max` chars of a slug, cut at a dash when possible.
fn short_slug(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let cut = &s[..max];
    cut.rfind('-').filter(|i| *i >= max / 2).map(|i| &cut[..i]).unwrap_or(cut).trim_end_matches('-').to_string()
}

/// `toki-<song>-<difficulty>-<date>-<time>.png`, e.g. toki-pretend-expert-2026-11-16-143205.png.
/// Titles without Latin letters or digits fall back to the song id.
fn file_name(title: &str, id: &str, diff: &str, at: Stamp) -> String {
    let song = if title.chars().any(|c| c.is_ascii_alphanumeric()) { slugify(title) } else { slugify(id) };
    format!(
        "toki-{}-{}-{:04}-{:02}-{:02}-{:02}{:02}{:02}.png",
        short_slug(&song, 40),
        slugify(diff),
        at.y,
        at.mo,
        at.d,
        at.h,
        at.mi,
        at.s
    )
}

// ====================================================================== on the results screen

enum State {
    Idle,
    /// Asked for: waiting (briefly) for the upload's worldwide rank.
    Waiting(f32),
    Saving,
}

struct Notice {
    result: Result<PathBuf, String>,
    thumb: Option<Texture2D>,
    t: f32,
}

/// The results screen's SAVE CARD button, its keys, and the "saved" notice.
pub struct Share {
    state: State,
    job: Option<Job<Result<Saved, String>>>,
    notice: Option<Notice>,
    clicked: bool,
    open_clicked: bool,
    /// Seconds since the last save finished (button shows SAVED for a moment).
    done_t: f32,
}

impl Share {
    pub fn new(ctx: &mut Ctx) -> Share {
        // Start loading the player's avatar now, so it's there when the card is drawn.
        if let Some(p) = ctx.account.user.as_ref().and_then(|u| u.image.clone()) {
            ctx.online.images.get(&p);
        }
        Share { state: State::Idle, job: None, notice: None, clicked: false, open_clicked: false, done_t: 99.0 }
    }

    /// Save a card as if C was pressed (QA).
    pub fn request(&mut self) {
        self.clicked = true;
    }

    fn saved_path(&self) -> Option<&Path> {
        self.notice.as_ref().and_then(|n| n.result.as_ref().ok()).map(|p| p.as_path())
    }

    /// Per frame: keys (C / X to save, O / Y to open the folder), drawing and saving.
    /// `uploading`: the score is still on its way to tokigame.com (the rank may follow).
    pub fn update(&mut self, ctx: &mut Ctx, d: &ResultData, uploading: bool, online: Option<&ScoreResult>) {
        if ctx.recording {
            return;
        }
        let dt = ctx.dt;
        self.done_t += dt;
        if let Some(n) = &mut self.notice {
            n.t += dt;
            if n.result.is_err() && n.t > 7.0 {
                self.notice = None;
            }
        }
        // Cmd+F is fullscreen (main.rs); X on a controller arrives as F.
        let cmd = is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper);
        let key = !cmd && (is_key_pressed(KeyCode::C) || is_key_pressed(KeyCode::F));
        if (std::mem::take(&mut self.clicked) || key) && matches!(self.state, State::Idle) {
            ctx.play(Sfx::UiSelect);
            self.state = State::Waiting(0.0);
        }
        let open = std::mem::take(&mut self.open_clicked) || (!cmd && (is_key_pressed(KeyCode::O) || is_key_pressed(KeyCode::P)));
        if open {
            if let Some(p) = self.saved_path() {
                ctx.play(Sfx::UiSelect);
                reveal(p);
            }
        }
        if let State::Waiting(t) = &mut self.state {
            *t += dt;
            let cover_ready = ctx.cover(&d.entry).is_some();
            if (!uploading && cover_ready) || *t > RANK_WAIT {
                let card = Card::new(ctx, d, online);
                let img = render(&mut ctx.gfx, &card);
                let name = card.file_name();
                self.job = Some(net::spawn(move || save(img, name)));
                self.state = State::Saving;
            }
        }
        if let Some(r) = net::poll(&mut self.job) {
            self.state = State::Idle;
            self.done_t = 0.0;
            self.notice = Some(match r {
                Ok(s) => {
                    ctx.play(Sfx::UiToggle);
                    let (w, h, px) = s.thumb;
                    let t = Texture2D::from_rgba8(w, h, &px);
                    t.set_filter(FilterMode::Linear);
                    println!("[share] saved {}", s.path.display());
                    Notice { result: Ok(s.path), thumb: Some(t), t: 0.0 }
                }
                Err(e) => {
                    ctx.play(Sfx::UiError);
                    Notice { result: Err(e), thumb: None, t: 0.0 }
                }
            });
        }
    }

    /// The SAVE CARD button at `r`, the key hints (bottom left) and the notice (top right).
    pub fn draw(&mut self, ctx: &mut Ctx, r: Rect) {
        if ctx.recording {
            return;
        }
        let pad = crate::prompts::active();
        let busy = !matches!(self.state, State::Idle);
        let just_saved = self.done_t < 2.5 && self.saved_path().is_some();
        // ---- button
        {
            let id = crate::ui::id("share_card");
            let over = r.contains(ctx.ui.mouse) && !busy;
            if over {
                ctx.ui.hot = id;
            }
            let g = &ctx.gfx;
            let col = if busy {
                TEXT_FAINT
            } else if just_saved {
                MINT
            } else if over {
                WHITE
            } else {
                TEXT_DIM
            };
            draw::skew_line(r, 16.0, 2.0, alpha(if just_saved { MINT } else { WHITE }, if over { 0.9 } else { 0.4 }));
            if pad {
                crate::prompts::draw(g, crate::prompts::Glyph::X, r.x + 14.0, r.y + 26.0, 14.0, if busy { 0.5 } else { 1.0 });
            } else {
                draw::keycap(g, r.x + 24.0, r.y + 26.0, "C", 14.0, col);
            }
            let label = if busy {
                format!("{}{}", t!("core.card.saving"), ".".repeat(1 + (ctx.time * 3.0) as usize % 3))
            } else if just_saved {
                t!("core.card.saved_short").to_string()
            } else {
                t!("core.card.save").to_string()
            };
            let (label, size) = crate::ui::fit_label(g, F::Hero, &label, 30.0, 0.02, r.w - 80.0);
            draw::text_t(g, F::Hero, &label, r.x + r.w / 2.0 + 22.0, r.y + 26.0, size, 0.02, col, Align::Center);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.clicked = true;
            }
        }
        // ---- key hints (controller: X / Y)
        {
            let g = &ctx.gfx;
            let mut hints: Vec<(&str, &str)> = vec![(if pad { "F" } else { "C" }, t!("core.card.save"))];
            if self.saved_path().is_some() {
                hints.push((if pad { "P" } else { "O" }, t!("core.card.open_folder")));
            }
            let w = crate::ui::hint_bar_width(g, &hints);
            crate::ui::hint_bar(g, 90.0 + w, g.vh - 56.0, &hints);
        }
        self.draw_notice(ctx, pad);
    }

    /// Top right: the card's thumbnail, where it went, OPEN FOLDER.
    fn draw_notice(&mut self, ctx: &mut Ctx, pad: bool) {
        let Some(n) = &self.notice else { return };
        let g = &ctx.gfx;
        let k = ease_out_cubic(clamp01(n.t / 0.25)) * if n.result.is_err() { clamp01((7.0 - n.t) / 0.4) } else { 1.0 };
        // Right half only: the song header is on the left.
        let w = 720.0f32.min(g.vw * 0.5 - 40.0);
        let r = Rect::new(g.vw - 40.0 - w + (1.0 - k) * 60.0, 24.0, w, 92.0);
        let c = if n.result.is_ok() { MINT } else { CORAL };
        draw::chamfer(Rect::new(r.x + 4.0, r.y + 6.0, r.w, r.h), 12.0, alpha(BLACK, 0.35 * k));
        draw::chamfer(r, 12.0, alpha(hex(0x0f0b22), 0.97 * k));
        draw::chamfer_line(r, 12.0, 1.2, alpha(mix(LINE, c, 0.7), k));
        draw_rectangle(r.x, r.y + 12.0, 4.0, r.h - 24.0, alpha(c, k));
        match &n.result {
            Ok(path) => {
                // Thumbnail pops in like a photo.
                let tw = 124.0;
                let th = tw * H / W;
                let s = lerp(1.35, 1.0, ease_out_back(clamp01(n.t / 0.35)));
                let tc = vec2(r.x + 22.0 + tw / 2.0, r.y + r.h / 2.0);
                let tr = Rect::new(tc.x - tw * s / 2.0, tc.y - th * s / 2.0, tw * s, th * s);
                draw_rectangle(tr.x - 2.0, tr.y - 2.0, tr.w + 4.0, tr.h + 4.0, alpha(WHITE, 0.9 * k));
                if let Some(t) = &n.thumb {
                    draw_texture_ex(t, tr.x, tr.y, alpha(WHITE, k), DrawTextureParams { dest_size: Some(tr.size()), ..Default::default() });
                }
                // OPEN FOLDER button (right), as wide as its words.
                let open_l = t!("core.card.open_folder");
                let bw = (draw::measure(g, F::UiBold, open_l, 16.0, 0.12) + 82.0).clamp(192.0, 300.0);
                let br = Rect::new(r.x + r.w - 22.0 - bw, r.y + 22.0, bw, 48.0);
                let over = br.contains(ctx.ui.mouse);
                draw::skew(br, 12.0, alpha(mix(BG1, c, if over { 0.3 } else { 0.12 }), k));
                draw::skew_line(br, 12.0, 1.5, alpha(c, (if over { 1.0 } else { 0.6 }) * k));
                let col = alpha(if over { WHITE } else { TEXT }, k);
                let gw = if pad {
                    crate::prompts::draw(g, crate::prompts::Glyph::Y, br.x + 16.0, br.y + 24.0, 13.0, k)
                } else {
                    draw::keycap(g, br.x + 18.0, br.y + 24.0, "O", 13.0, col)
                };
                let lx = br.x + 18.0 + gw + 12.0;
                let open_l = draw::fit(g, F::UiBold, open_l, 16.0, 0.12, br.x + br.w - 14.0 - lx);
                draw::text_t(g, F::UiBold, &open_l, lx, br.y + 24.0, 16.0, 0.12, col, Align::Left);
                // Text between.
                let tx = r.x + 22.0 + tw + 24.0;
                let max_w = br.x - tx - 16.0;
                let saved = draw::fit(g, F::Hero, t!("core.card.saved"), 24.0, 0.02, max_w);
                draw::text_t(g, F::Hero, &saved, tx, r.y + 26.0, 24.0, 0.02, alpha(c, k), Align::Left);
                let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                let dir = path.parent().map(|d| pretty_dir(d, dirs::home_dir().as_deref())).unwrap_or_default();
                let file = draw::fit(g, F::UiSemi, &file, 15.0, 0.0, max_w);
                let room = max_w - draw::measure(g, F::UiSemi, &t!("core.card.in_folder", folder = ""), 15.0, 0.0);
                let dir = t!("core.card.in_folder", folder = fit_left(g, F::UiSemi, &dir, 15.0, room));
                draw::text_t(g, F::UiSemi, &file, tx, r.y + 54.0, 15.0, 0.0, alpha(TEXT, k), Align::Left);
                draw::text_t(g, F::UiSemi, &dir, tx, r.y + 74.0, 15.0, 0.0, alpha(TEXT_DIM, k), Align::Left);
                if over {
                    ctx.ui.hot = crate::ui::id("share_open");
                    if ctx.ui.pressed && !ctx.ui.consumed {
                        ctx.ui.consumed = true;
                        self.open_clicked = true;
                    }
                }
            }
            Err(e) => {
                let failed = draw::fit(g, F::Hero, t!("core.card.save_failed"), 24.0, 0.02, r.w - 56.0);
                draw::text_t(g, F::Hero, &failed, r.x + 28.0, r.y + 32.0, 24.0, 0.02, alpha(c, k), Align::Left);
                let m = draw::fit(g, F::UiSemi, e, 15.0, 0.0, r.w - 56.0);
                draw::text_t(g, F::UiSemi, &m, r.x + 28.0, r.y + 64.0, 15.0, 0.0, alpha(TEXT_DIM, k), Align::Left);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Stamp = Stamp { y: 2026, mo: 11, d: 6, h: 9, mi: 5, s: 3 };

    #[test]
    fn file_names() {
        assert_eq!(file_name("Pretend", "rezadead-pretend", "EXPERT", AT), "toki-pretend-expert-2026-11-06-090503.png");
        assert_eq!(file_name("Don't Stop (Remix)!", "x", "NORMAL", AT), "toki-don-t-stop-remix-normal-2026-11-06-090503.png");
        assert_eq!(file_name("Basics", "tutorial", "TUTORIAL", AT), "toki-basics-tutorial-2026-11-06-090503.png");
        // No Latin letters: the song id instead.
        assert_eq!(file_name("夜に駆ける", "yoasobi-yoru", "HARD", AT), "toki-yoasobi-yoru-hard-2026-11-06-090503.png");
        // Long titles are cut at a word.
        let n = file_name("This Is An Extremely Long Song Title That Goes On And On", "x", "EASY", AT);
        assert_eq!(n, "toki-this-is-an-extremely-long-song-title-easy-2026-11-06-090503.png");
        for c in ['/', '\\', ':', '*', '?', '"', '<', '>', '|', ' '] {
            assert!(!file_name("A/B\\C:D*E?F\"G<H>I|J K", "x", "EASY", AT).contains(c));
        }
    }

    #[test]
    fn short_slugs() {
        assert_eq!(short_slug("abc", 40), "abc");
        assert_eq!(short_slug("aaaa-bbbb-cccc", 11), "aaaa-bbbb");
        assert_eq!(short_slug("aaaaaaaaaaaaaaaa", 8), "aaaaaaaa");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), Stamp { y: 1970, mo: 1, d: 1, h: 0, mi: 0, s: 0 });
        // 2024-02-29 23:59:59 UTC (leap day).
        assert_eq!(civil(1_709_251_199), Stamp { y: 2024, mo: 2, d: 29, h: 23, mi: 59, s: 59 });
        assert_eq!(civil(1_709_251_200), Stamp { y: 2024, mo: 3, d: 1, h: 0, mi: 0, s: 0 });
        // Round trip with the API's ISO parser.
        let t = crate::online::types::parse_iso("2026-11-16T14:32:05Z").unwrap();
        assert_eq!(civil(t), Stamp { y: 2026, mo: 11, d: 16, h: 14, mi: 32, s: 5 });
        assert_eq!(civil(t).date_label(), "16 NOV 2026");
    }

    #[test]
    fn local_time_is_sane() {
        let now = now_local();
        let utc = civil(now_unix() as i64);
        // Within a day of UTC whatever the time zone.
        let day = |s: Stamp| crate::online::types::parse_iso(&format!("{:04}-{:02}-{:02}T00:00:00Z", s.y, s.mo, s.d)).unwrap();
        assert!((day(now) - day(utc)).abs() <= 86400, "{now:?} vs {utc:?}");
    }

    #[test]
    fn shrink_averages_and_is_opaque() {
        // 2x2 RGBA -> 1x1 RGB / RGBA.
        let px = [0, 0, 0, 10, 255, 255, 255, 20, 100, 0, 0, 30, 0, 100, 200, 40];
        assert_eq!(shrink(&px, 2, 2, 4, 2, 3), vec![89, 89, 114]);
        assert_eq!(shrink(&px, 2, 2, 4, 2, 4), vec![89, 89, 114, 255]);
        // 4x2 RGB -> 2x1.
        let rgb: Vec<u8> = (0..24).map(|i| i as u8).collect();
        assert_eq!(shrink(&rgb, 4, 2, 3, 2, 3), vec![8, 9, 10, 14, 15, 16]);
    }

    #[test]
    fn summaries() {
        assert_eq!(summary(true, false, [1, 0, 0, 3], false), "FAILED");
        assert_eq!(summary(false, true, [10, 0, 0, 0], false), "ALL PERFECT");
        assert_eq!(summary(false, true, [10, 1, 0, 0], false), "FULL COMBO");
        assert_eq!(summary(false, false, [10, 1, 0, 2], true), "TUTORIAL CLEAR");
        assert_eq!(summary(false, false, [10, 1, 0, 2], false), "TRACK CLEAR");
    }

    #[test]
    fn mod_tags_follow_the_hud() {
        use crate::scenes::game::Mods;
        assert!(mod_tags(&Mods::default()).is_empty());
        assert_eq!(mod_tags(&Mods { practice: 75, no_fail: true, ..Default::default() }), vec!["PRACTICE 75%"]);
        assert_eq!(mod_tags(&Mods { practice: 100, no_fail: true, mirror: true, ..Default::default() }), vec!["PRACTICE", "MIRROR"]);
        assert_eq!(mod_tags(&Mods { auto: true, no_fail: true, ..Default::default() }), vec!["AUTO", "NO FAIL"]);
    }

    #[test]
    fn player_names() {
        use crate::online::api::User;
        let u = |d: Option<&str>| User { id: "1".into(), username: "liliya".into(), image: None, friend_code: None, display_name: d.map(String::from) };
        assert_eq!(player_name(Some(&u(Some("Lili ✦"))), None).as_deref(), Some("Lili ✦"));
        assert_eq!(player_name(Some(&u(Some("  "))), None).as_deref(), Some("liliya"));
        assert_eq!(player_name(None, Some("offline-me")).as_deref(), Some("offline-me"));
        assert_eq!(player_name(None, Some(" ")), None);
        assert_eq!(player_name(None, None), None);
    }

    #[test]
    fn unique_paths_and_pretty_dirs() {
        let dir = std::env::temp_dir().join(format!("toki-share-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(unique_path(&dir, "a.png"), dir.join("a.png"));
        std::fs::write(dir.join("a.png"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "a.png"), dir.join("a-2.png"));
        std::fs::write(dir.join("a-2.png"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "a.png"), dir.join("a-3.png"));
        let _ = std::fs::remove_dir_all(&dir);

        let home = Path::new("/home/lili");
        if !cfg!(windows) {
            assert_eq!(pretty_dir(Path::new("/home/lili/Pictures/Euphonia"), Some(home)), "~/Pictures/Euphonia");
        }
        assert_eq!(pretty_dir(Path::new("/data/Toki/cards"), Some(home)), Path::new("/data/Toki/cards").display().to_string());
    }

    #[test]
    fn saves_a_png() {
        let dir = std::env::temp_dir().join(format!("toki-share-png-{}", std::process::id()));
        let rgb = vec![120u8; 8 * 4 * 3];
        let p = write_png(&dir, "card.png", &rgb, 8, 4).unwrap();
        let img = image::open(&p).unwrap();
        assert_eq!((img.width(), img.height()), (8, 4));
        assert!(!dir.join("card.png.part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
