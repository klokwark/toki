//! Song select: big tilted cover, thumbnail list, LEVEL dial with diamonds.

use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::settings::Scores;
use crate::sfx::Sfx;
use crate::song::{load_async, LoadHandle, LoadedSong, SongEntry};
use crate::ui::theme::*;
use crate::ui::{self, hint_bar};
use crate::util::*;
use macroquad::prelude::*;

use super::game::{Game, Launch, Mods};

const SORTS: [&str; 4] = ["ALL MUSIC", "A-Z", "BPM", "LEVEL"];

pub struct Select {
    order: Vec<usize>,
    sel: usize,
    scroll: f32,
    diff: usize,
    sort: usize,
    mods: Mods,
    loading: Option<(LoadHandle, usize, usize)>,
    intro: f32,
    sel_anim: f32,
    diff_anim: [f32; 4],
    lib_rev: u64,
    hover_preview: f32,
    next_clicked: bool,

    back_clicked: bool,
    mod_clicked: Option<usize>,
    row_clicked: Option<usize>,
    diff_clicked: Option<usize>,
    wheel_acc: f32,
    wheel_cool: f32,
}

impl Select {
    pub fn new(ctx: &mut Ctx) -> Select {
        let mut s = Select {
            order: Vec::new(),
            sel: 0,
            scroll: 0.0,
            diff: ctx.settings.last_difficulty.min(3),
            sort: 0,
            mods: Mods::default(),
            loading: None,
            intro: 0.0,
            sel_anim: 0.0,
            diff_anim: [0.0; 4],
            lib_rev: 0,
            hover_preview: 0.0,
            next_clicked: false,

            back_clicked: false,
            mod_clicked: None,
            row_clicked: None,
            diff_clicked: None,
            wheel_acc: 0.0,
            wheel_cool: 0.0,
        };
        s.rebuild(ctx);
        if let Some(last) = ctx.settings.last_song.clone() {
            if let Some(pos) = s.order.iter().position(|&i| ctx.lib.songs[i].id == last) {
                s.sel = pos;
            }
        } else if let Some(pos) = s.order.iter().position(|&i| ctx.lib.songs[i].id == "rezadead-pretend") {
            s.sel = pos;
        }
        s.scroll = s.sel as f32;
        s
    }

    fn rebuild(&mut self, ctx: &Ctx) {
        let songs = &ctx.lib.songs;
        let cur_id = self.order.get(self.sel).and_then(|&i| songs.get(i)).map(|e| e.id.clone());
        let mut order: Vec<usize> = (0..songs.len()).collect();
        match self.sort {
            1 => order.sort_by_key(|&i| songs[i].meta.title.to_lowercase()),
            2 => order.sort_by(|&a, &b| songs[a].meta.bpm.partial_cmp(&songs[b].meta.bpm).unwrap()),
            3 => order.sort_by_key(|&i| songs[i].charts[self.diff].map(|c| c.level).unwrap_or(0)),
            _ => {}
        }
        self.order = order;
        if let Some(id) = cur_id {
            if let Some(p) = self.order.iter().position(|&i| songs[i].id == id) {
                self.sel = p;
            }
        }
        self.sel = self.sel.min(self.order.len().saturating_sub(1));
        self.lib_rev = ctx.lib.revision;
    }

    fn current<'a>(&self, ctx: &'a Ctx) -> Option<&'a SongEntry> {
        self.order.get(self.sel).and_then(|&i| ctx.lib.songs.get(i))
    }

    fn start(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let e = self.current(ctx)?.clone();
        let d = Difficulty::from_index(self.diff);
        if e.charts[self.diff].is_none() {
            ctx.play(Sfx::UiError);
            return None;
        }
        ctx.settings.last_song = Some(e.id.clone());
        ctx.settings.last_difficulty = self.diff;
        ctx.settings.save();
        // Right on ENTER the preview goes under water and stays there through loading
        // and the READY card, until SPACE starts the song.
        ctx.audio.set_lowpass(420.0, 0.35);
        ctx.audio.set_music_gain(0.8, 0.35);
        if let Some(s) = ctx.cached(&e.id) {
            return self.launch(ctx, &e, d, s);
        }
        let i = self.order[self.sel];
        self.loading = Some((load_async(&e), i, self.diff));
        ctx.play(Sfx::Start);
        None
    }

    fn launch(&mut self, ctx: &mut Ctx, e: &SongEntry, d: Difficulty, s: Arc<LoadedSong>) -> Option<Box<dyn Scene>> {
        let chart = e.load_chart(d)?;
        ctx.play(Sfx::Start);
        Some(Box::new(Game::new(
            ctx,
            Launch { entry: e.clone(), diff: d, chart, song: s, mods: self.mods, start_at: 0.0, return_to: None, tutorial: false },
        )))
    }
}

impl Scene for Select {
    fn name(&self) -> &'static str {
        "select"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.intro = (self.intro + ctx.dt * 1.6).min(1.0);
        if ctx.lib.revision != self.lib_rev {
            self.rebuild(ctx);
        }
        // Loading a song to play.
        if let Some((h, idx, diff)) = &mut self.loading {
            let (idx, diff) = (*idx, *diff);
            if let Some(res) = h.poll().cloned() {
                self.loading = None;
                match res {
                    Ok(s) => {
                        ctx.put_cache(s.clone());
                        if let Some(e) = ctx.lib.songs.get(idx).cloned() {
                            return self.launch(ctx, &e, Difficulty::from_index(diff), s);
                        }
                    }
                    Err(e) => {
                        eprintln!("load failed: {e}");
                        ctx.play(Sfx::UiError);
                    }
                }
            }
            return None;
        }
        if std::mem::take(&mut self.back_clicked) {
            return Some(Box::new(super::title::Title::with_selection(ctx, 0)));
        }
        let n = self.order.len();
        if n > 0 {
            let mut moved = false;
            // The list stops at both ends (no wrap-around).
            if (is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S)) && self.sel + 1 < n {
                self.sel += 1;
                moved = true;
            }
            if (is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W)) && self.sel > 0 {
                self.sel -= 1;
                moved = true;
            }
            // Trackpads fire lots of tiny wheel events: accumulate and rate-limit.
            let over_list = ctx.ui.mouse.x > ctx.gfx.vw * 0.42;
            self.wheel_cool = (self.wheel_cool - ctx.dt).max(0.0);
            if over_list {
                self.wheel_acc += ctx.ui.wheel;
            }
            if self.wheel_acc.abs() >= 2.0 && self.wheel_cool <= 0.0 {
                let next = if self.wheel_acc > 0.0 { self.sel.saturating_sub(1) } else { (self.sel + 1).min(n - 1) };
                self.wheel_acc = 0.0;
                self.wheel_cool = 0.11;
                if next != self.sel {
                    self.sel = next;
                    moved = true;
                }
            }
            self.wheel_acc *= 0.9;
            if let Some(i) = self.row_clicked.take() {
                if i == self.sel {
                    self.next_clicked = true;
                } else {
                    self.sel = i;
                    moved = true;
                }
            }
            if moved {
                ctx.play(Sfx::UiScroll);
                self.sel_anim = 0.0;
                self.hover_preview = 0.0;
                // Colours follow the selection immediately; warm up the neighbours.
                if let Some(e) = self.current(ctx).cloned() {
                    ctx.stage.set_colors(e.accent(), e.accent2());
                    ctx.prefetch(&e);
                }
                for j in [self.sel + 1, self.sel.wrapping_sub(1)] {
                    if let Some(e) = self.order.get(j).and_then(|&i| ctx.lib.songs.get(i)).cloned() {
                        ctx.prefetch(&e);
                    }
                }
            }
        }
        let old_diff = self.diff;
        if let Some(d) = self.diff_clicked.take() {
            self.diff = d;
        }
        if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) {
            self.diff = (self.diff + 1).min(3);
        }
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) {
            self.diff = self.diff.saturating_sub(1);
        }
        if self.diff != old_diff {
            ctx.play(Sfx::UiToggle);
            if self.sort == 3 {
                self.rebuild(ctx);
            }
        }
        if is_key_pressed(KeyCode::E) || is_key_pressed(KeyCode::Q) {
            self.sort = if is_key_pressed(KeyCode::E) { (self.sort + 1) % 4 } else { (self.sort + 3) % 4 };
            self.rebuild(ctx);
            ctx.play(Sfx::UiToggle);
        }
        if let Some(m) = self.mod_clicked.take() {
            match m {
                0 => self.mods.no_fail = !self.mods.no_fail,
                1 => self.mods.auto = !self.mods.auto,
                _ => self.mods.mirror = !self.mods.mirror,
            }
        }
        // Preview after a short dwell; also revive music if it died.
        self.hover_preview += ctx.dt;
        if self.hover_preview > 1.0 {
            let cur = self.current(ctx).cloned();
            ctx.keep_music_alive(cur.as_ref());
        }
        self.sel_anim = (self.sel_anim + ctx.dt * 4.0).min(1.0);
        if self.hover_preview > 0.15 {
            if let Some(e) = self.current(ctx).cloned() {
                ctx.preview(&e);
            }
        }
        for i in 0..4 {
            self.diff_anim[i] = damp(self.diff_anim[i], if i == self.diff { 1.0 } else { 0.0 }, 14.0, ctx.dt);
        }
        if std::mem::take(&mut self.next_clicked) || is_key_pressed(KeyCode::Space) {
            return self.start(ctx);
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let beat = ctx.beat();
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;

        // Smooth list scroll.
        self.scroll = damp(self.scroll, self.sel as f32, 12.0, ctx.dt);

        let cur = self.current(ctx).cloned();
        let cover = cur.as_ref().and_then(|e| ctx.cover(e));

        // ---------------------------------------------------- left: cover
        let cx = vw * 0.21 + 20.0;
        let cy = 400.0;
        let cs = 420.0;
        let pop = ease_out_back(self.sel_anim);
        {
            let g = &ctx.gfx;
            // Frame brackets with side equalizer bars.
            let fr = Rect::new(cx - cs / 2.0 - 46.0, cy - cs / 2.0 - 46.0, cs + 92.0, cs + 92.0);
            draw::chamfer_line(fr, 34.0, 5.0, alpha(acc, 0.9));
            draw::chamfer_line(Rect::new(fr.x - 12.0, fr.y - 12.0, fr.w + 24.0, fr.h + 24.0), 40.0, 1.5, alpha(acc, 0.35));
            for side in [-1.0f32, 1.0] {
                for k in 0..5 {
                    let v = ctx.music.spectrum[2 + k * 3];
                    let hgt = 40.0 + v * 150.0 + k as f32 * 6.0;
                    let x = cx + side * (cs / 2.0 + 74.0 + k as f32 * 16.0);
                    draw_rectangle(x - 3.0, cy + 60.0 - hgt, 6.0, hgt, alpha(brighten(acc, 0.3), 0.5 + 0.5 * v));
                }
            }
            g.additive(true);
            draw::glow_ellipse_raw(g, vec2(cx, cy), cs * 0.9, cs * 0.9, alpha(acc, 0.18 + 0.12 * beat.pulse));
            g.additive(false);
            if let Some(tex) = &cover {
                let s = cs * (0.92 + 0.08 * pop);
                // Stacked tilted copies behind.
                for (rot, off, tint) in [(-0.09f32, vec2(-22.0, 14.0), 0.35f32), (0.06, vec2(18.0, 10.0), 0.55)] {
                    let r = Rect::new(cx - s / 2.0 + off.x, cy - s / 2.0 + off.y, s, s);
                    draw_texture_ex(
                        tex,
                        r.x,
                        r.y,
                        Color::new(tint, tint, tint * 1.1, 0.9),
                        DrawTextureParams { dest_size: Some(vec2(s, s)), rotation: rot, ..Default::default() },
                    );
                }
                draw_rectangle(cx - s / 2.0 - 5.0, cy - s / 2.0 - 5.0, s + 10.0, s + 10.0, WHITE);
                draw_texture_ex(tex, cx - s / 2.0, cy - s / 2.0, WHITE, DrawTextureParams { dest_size: Some(vec2(s, s)), ..Default::default() });
            } else {
                draw::chamfer(Rect::new(cx - cs / 2.0, cy - cs / 2.0, cs, cs), 20.0, alpha(BG2, 0.9));
                draw::text_t(g, F::UiBold, "LOADING ART", cx, cy, 18.0, 0.3, TEXT_DIM, Align::Center);
            }
        }

        // Title block.
        if let Some(e) = &cur {
            let g = &ctx.gfx;
            let title = draw::fit(g, F::Hero, &e.meta.title.to_uppercase(), 58.0, 0.0, cs + 120.0);
            draw::text_fancy(g, F::Hero, &title, cx, cy + cs / 2.0 + 92.0, 58.0, 0.0, WHITE, brighten(acc, 0.5), scale_rgb(acc, 0.35), 0.0, Align::Center);
            let artist = draw::fit(g, F::UiBold, &e.meta.artist.to_uppercase(), 22.0, 0.16, cs + 120.0);
            draw::text_t(g, F::UiBold, &artist, cx, cy + cs / 2.0 + 140.0, 22.0, 0.16, TEXT, Align::Center);
            let info = format!("{:.0} BPM   ·   {}", e.meta.bpm, fmt_time(e.meta.duration));
            draw::text_t(g, F::UiSemi, &info, cx, cy + cs / 2.0 + 172.0, 17.0, 0.2, TEXT_DIM, Align::Center);
        }

        // ---------------------------------------------------- difficulty tiles
        {
            let g = &ctx.gfx;
            let tw = 132.0;
            let th = 100.0;
            let gap = 12.0;
            let total = tw * 4.0 + gap * 3.0;
            let x0 = cx - total / 2.0;
            let y0 = cy + cs / 2.0 + 214.0;
            for i in 0..4 {
                let d = Difficulty::from_index(i);
                let a = self.diff_anim[i];
                let info = cur.as_ref().and_then(|e| e.charts[i]);
                let col = d.color();
                let r0 = Rect::new(x0 + i as f32 * (tw + gap), y0 - a * 10.0, tw, th);
                let over = r0.contains(ctx.ui.mouse);
                if over && ctx.ui.pressed && !ctx.ui.consumed && info.is_some() {
                    self.diff_clicked = Some(i);
                    ctx.ui.consumed = true;
                }
                let hov = if over { 1.0 } else { 0.0 };
                if a > 0.02 {
                    g.additive(true);
                    draw::glow_ellipse_raw(g, r0.center(), tw * 0.9, th * 0.8, alpha(col, 0.35 * a));
                    g.additive(false);
                }
                let base = mix(alpha(hex(0x0d0a1e), 0.88), col, a);
                draw::chamfer(r0, 14.0, base);
                draw::chamfer_line(r0, 14.0, 1.5, alpha(mix(col, WHITE, 0.3 * hov), 0.35 + 0.65 * a.max(hov)));
                draw_rectangle(r0.x + 14.0, r0.y, r0.w - 14.0, 4.0, alpha(col, 1.0 - a * 0.6));
                let fg = mix(col, BG0, a);
                let name_col = if info.is_some() { mix(mix(col, WHITE, 0.15), BG0, a) } else { alpha(TEXT_FAINT, 1.0) };
                draw::text_t(g, F::Hero, d.name(), r0.x + tw / 2.0 + 4.0, r0.y + th / 2.0 + 2.0, 24.0 + 4.0 * a, 0.02, name_col, Align::Center);
                let _ = fg;
                if a > 0.5 {
                    draw::sparkle(vec2(r0.x + r0.w - 10.0, r0.y + 6.0), 10.0 + beat.pulse * 4.0, ctx.time, WHITE);
                }
            }
            // Arrows hint at keyboard control.
            let ay = y0 + th / 2.0;
            for (side, glyph) in [(-1.0f32, "◀"), (1.0, "▶")] {
                let _ = glyph;
                let x = cx + side * (total / 2.0 + 26.0);
                draw::poly(&[vec2(x + side * 9.0, ay), vec2(x - side * 7.0, ay - 11.0), vec2(x - side * 7.0, ay + 11.0)], alpha(TEXT_DIM, 0.8));
            }
        }

        // ---------------------------------------------------- right: list
        let lx = vw * 0.44;
        let lw = vw - lx - 90.0;
        // Tabs.
        {
            let g = &ctx.gfx;
            let mut x = lx;
            let y = 70.0;
            for (i, t) in SORTS.iter().enumerate() {
                let w = draw::measure(g, F::Hero, t, 28.0, 0.02) + 44.0;
                let r = Rect::new(x, y - 26.0, w, 52.0);
                if i == self.sort {
                    draw::skew(r, 12.0, acc);
                    draw::text_t(g, F::Hero, t, r.x + w / 2.0 + 6.0, y, 28.0, 0.02, WHITE, Align::Center);
                } else {
                    draw::text_t(g, F::Hero, t, r.x + w / 2.0 + 6.0, y, 26.0, 0.02, alpha(brighten(acc, 0.3), 0.65), Align::Center);
                }
                x += w + 8.0;
            }
            draw_rectangle(lx, y + 30.0, lw, 3.0, alpha(acc, 0.6));
            for k in 0..6 {
                draw_rectangle(x + 10.0 + k as f32 * 9.0, y - 12.0, 5.0, 24.0, alpha(acc, 0.6 - k as f32 * 0.09));
            }
        }

        let row_h = 100.0;
        let list_cy = 470.0;
        let n = self.order.len();
        let mut thumbs = Vec::new();
        for (pos, &i) in self.order.iter().enumerate() {
            let rel = pos as f32 - self.scroll;
            if rel.abs() > 2.75 {
                continue;
            }
            let e = ctx.lib.songs[i].clone();
            thumbs.push((pos, rel, e));
        }
        let thumb_tex: Vec<Option<Texture2D>> = thumbs.iter().map(|(_, _, e)| ctx.cover(e)).collect();
        {
            let g = &ctx.gfx;
            for (k, (pos, rel, e)) in thumbs.iter().enumerate() {
                let selected = *pos == self.sel;
                let gap = if rel.abs() < 1.0 { rel * 1.25 } else { rel.signum() * (1.25 + (rel.abs() - 1.0)) };
                let y = list_cy + gap * row_h;
                let fade = clamp01(1.0 - (rel.abs() - 1.9) / 0.85) * ease_out_cubic(clamp01(self.intro * 2.0 - k as f32 * 0.05));
                let x = lx + rel.abs() * 10.0;
                let r = Rect::new(x, y - row_h * 0.42, lw - rel.abs() * 10.0, row_h * 0.84);
                if r.contains(ctx.ui.mouse) && ctx.ui.pressed && !ctx.ui.consumed && self.loading.is_none() {
                    self.row_clicked = Some(*pos);
                    ctx.ui.consumed = true;
                }
                let ts = if selected { 108.0 } else { 80.0 };
                if selected {
                    let a = e.accent();
                    let br = Rect::new(r.x + 40.0, y - 50.0, r.w - 40.0, 100.0);
                    draw::skew_grad(br, 0.0, alpha(a, 0.95), alpha(a, 0.0));
                    draw::hatch(Rect::new(br.x, br.y, br.w * 0.7, br.h), 9.0, 1.0, alpha(WHITE, 0.07));
                    draw_rectangle(br.x, br.y + br.h - 3.0, br.w * 0.8, 3.0, alpha(WHITE, 0.6));
                } else {
                    draw::skew_grad(Rect::new(r.x + 40.0, y - 36.0, r.w * 0.55, 72.0), 0.0, alpha(WHITE, 0.07 * fade), alpha(WHITE, 0.0));
                }
                // Thumbnail.
                let tx = r.x;
                if let Some(t) = &thumb_tex[k] {
                    if selected {
                        draw_rectangle(tx - 10.0, y - ts / 2.0 - 8.0, ts + 6.0, ts + 6.0, alpha(WHITE, 0.4));
                    }
                    draw_rectangle(tx - 3.0, y - ts / 2.0 - 3.0, ts + 6.0, ts + 6.0, alpha(WHITE, 0.9 * fade));
                    draw_texture_ex(
                        t,
                        tx,
                        y - ts / 2.0,
                        alpha(WHITE, fade),
                        DrawTextureParams { dest_size: Some(vec2(ts, ts)), rotation: if selected { -0.05 } else { 0.0 }, ..Default::default() },
                    );
                } else {
                    draw_rectangle(tx, y - ts / 2.0, ts, ts, alpha(BG2, fade));
                }
                let text_x = tx + ts + 28.0;
                let title = e.meta.title.to_uppercase();
                if selected {
                    let t = draw::fit(g, F::Hero, &title, 42.0, 0.0, r.w - ts - 120.0);
                    draw::text_t(g, F::Hero, &t, text_x, y - 12.0, 42.0, 0.0, WHITE, Align::Left);
                    draw::text_t(g, F::UiBold, &e.meta.artist.to_uppercase(), text_x + 2.0, y + 28.0, 18.0, 0.14, alpha(WHITE, 0.92), Align::Left);
                } else {
                    let t = draw::fit(g, F::UiBold, &title, 32.0, 0.06, r.w - ts - 120.0);
                    draw::text_t(g, F::UiBold, &t, text_x, y, 32.0, 0.06, alpha(mix(TEXT_DIM, TEXT, 0.4), fade), Align::Left);
                }
                // Difficulty dots.
                for d in 0..4 {
                    if let Some(c) = e.charts[d] {
                        let _ = c;
                        let p = vec2(r.x + r.w - 110.0 + d as f32 * 24.0, y + if selected { 30.0 } else { 0.0 });
                        draw::diamond(p, if d == self.diff { 8.0 } else { 5.0 }, alpha(Difficulty::from_index(d).color(), fade * if d == self.diff { 1.0 } else { 0.5 }));
                    }
                }
            }
            // Scrollbar.
            let sx = vw - 50.0;
            draw_line(sx, 150.0, sx, vh - 170.0, 1.5, alpha(acc, 0.5));
            draw::diamond_line(vec2(sx, 136.0), 10.0, 2.0, acc);
            draw::diamond_line(vec2(sx, vh - 156.0), 10.0, 2.0, acc);
            if n > 1 {
                let k = self.scroll / (n - 1) as f32;
                let y = lerp(170.0, vh - 190.0, k);
                draw_rectangle(sx - 3.0, y - 24.0, 6.0, 48.0, acc);
            }
            if n == 0 {
                draw::text_t(g, F::Hero, "NO SONGS YET", lx + 40.0, 400.0, 48.0, 0.0, TEXT, Align::Left);
                draw::text_t(g, F::UiSemi, "Drop mp3 / ogg / wav files into the songs folder", lx + 42.0, 450.0, 20.0, 0.02, TEXT_DIM, Align::Left);
                draw::text_t(g, F::UiSemi, "or import them in the SONG BUILDER.", lx + 42.0, 478.0, 20.0, 0.02, TEXT_DIM, Align::Left);
            }
        }

        // ---------------------------------------------------- best score card + mods
        if let Some(e) = &cur {
            let key = e.charts[self.diff].map(|c| Scores::key(&e.id, self.diff, c.fingerprint));
            let best = key.and_then(|k| ctx.scores.get(&k).cloned());
            let g = &ctx.gfx;
            let r = Rect::new(lx + 40.0, vh - 226.0, 520.0, 96.0);
            draw::poly(&[vec2(r.x, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w - 26.0, r.y + r.h), vec2(r.x, r.y + r.h)], alpha(hex(0xeeeaf6), 0.94));
            let dark = hex(0x2c2742);
            draw::text_t(g, F::Hero, "BEST", r.x + 24.0, r.y + 30.0, 26.0, 0.0, scale_rgb(acc, 0.6), Align::Left);
            match best {
                Some(b) => {
                    draw::text_t(g, F::Hero, &format!("{}", b.score), r.x + 24.0, r.y + 66.0, 34.0, 0.0, dark, Align::Left);
                    draw::text_t(g, F::UiBold, &format!("{:.2}%   x{}", b.accuracy * 100.0, b.max_combo), r.x + 230.0, r.y + 66.0, 18.0, 0.06, dark, Align::Left);
                    let gc = super::grade_color(&b.grade);
                    draw::text_fancy(g, F::Hero, &b.grade, r.x + r.w - 80.0, r.y + 48.0, 64.0, 0.0, WHITE, gc, scale_rgb(gc, 0.4), 0.0, Align::Center);
                    if b.full_combo {
                        draw::text_t(g, F::UiBold, "FULL COMBO", r.x + 230.0, r.y + 30.0, 14.0, 0.2, scale_rgb(acc, 0.7), Align::Left);
                    }
                }
                None => {
                    draw::text_t(g, F::UiBold, "NO PLAYS YET", r.x + 24.0, r.y + 66.0, 20.0, 0.16, alpha(dark, 0.6), Align::Left);
                }
            }
            if let Some(c) = &e.authors[self.diff] {
                draw::text_t(g, F::UiSemi, &format!("CHART BY {}", c.to_uppercase()), r.x + r.w + 24.0, r.y + 30.0, 14.0, 0.2, TEXT_DIM, Align::Left);
            }
            // Mods.
            let names = [("NO FAIL", self.mods.no_fail), ("AUTO", self.mods.auto), ("MIRROR", self.mods.mirror)];
            for (i, (name, on)) in names.iter().enumerate() {
                let mr = Rect::new(r.x + r.w + 24.0 + i as f32 * 120.0, r.y + 50.0, 110.0, 40.0);
                let over = mr.contains(ctx.ui.mouse);
                if over && ctx.ui.pressed && !ctx.ui.consumed {
                    self.mod_clicked = Some(i);
                    ctx.ui.consumed = true;
                    ctx.ui.sounds.push(Sfx::UiToggle);
                }
                draw::chamfer(mr, 8.0, if *on { acc } else { alpha(BG1, 0.8) });
                draw::chamfer_line(mr, 8.0, 1.5, if *on { WHITE } else { alpha(mix(LINE, acc, if over { 1.0 } else { 0.0 }), 1.0) });
                draw::text_t(g, F::UiBold, name, mr.x + mr.w / 2.0, mr.y + mr.h / 2.0, 15.0, 0.14, if *on { WHITE } else { TEXT_DIM }, Align::Center);
            }
        }

        // ---------------------------------------------------- chrome
        if ui::esc_back(&mut ctx.ui, &ctx.gfx, "BACK") && self.loading.is_none() {
            self.back_clicked = true;
        }
        {
            let g = &ctx.gfx;
            hint_bar(g, vw - 290.0, vh - 56.0, &[("Q E", "SORT"), ("↑ ↓", "SONG"), ("← →", "LEVEL")]);
        }
        if ui::next_button(&mut ctx.ui, &ctx.gfx, "PLAY", acc) && self.loading.is_none() {
            self.next_clicked = true;
        }
        super::import_status(ctx);

        if let Some((h, _, _)) = &self.loading {
            let g = &ctx.gfx;
            draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.6));
            let p = h.progress();
            draw::text_fancy(g, F::Hero, "GET READY", vw / 2.0, vh / 2.0 - 20.0, 72.0, 0.0, WHITE, brighten(acc, 0.4), scale_rgb(acc, 0.3), 0.0, Align::Center);
            let bar = Rect::new(vw / 2.0 - 220.0, vh / 2.0 + 40.0, 440.0, 8.0);
            draw::skew(bar, 6.0, alpha(WHITE, 0.15));
            draw::skew(Rect::new(bar.x, bar.y, bar.w * p, bar.h), 6.0, acc);
            draw::text_t(g, F::UiBold, "LOADING TRACK", vw / 2.0, vh / 2.0 + 74.0, 16.0, 0.36, TEXT_DIM, Align::Center);
        }
    }
}
