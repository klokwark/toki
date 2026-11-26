//! Procedural "jacket" cover art for songs without a cover.png.
//! Rendered once into a texture; three layouts picked by hash.

use super::draw::{self, Align, F};
use super::{make_rt, rt_cam, Gfx};
use crate::util::*;
use macroquad::prelude::*;

pub const SIZE: u32 = 512;

fn wrap_title(g: &Gfx, title: &str, max_w: f32, mut size: f32) -> (Vec<String>, f32) {
    let up = title.to_uppercase();
    let words: Vec<&str> = up.split_whitespace().collect();
    loop {
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for w in &words {
            let test = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
            if draw::measure(g, F::Hero, &test, size, 0.0) <= max_w || cur.is_empty() {
                cur = test;
            } else {
                lines.push(std::mem::take(&mut cur));
                cur = w.to_string();
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        let widest = lines.iter().map(|l| draw::measure(g, F::Hero, l, size, 0.0)).fold(0.0, f32::max);
        if (lines.len() <= 2 && widest <= max_w) || size < 26.0 {
            return (lines, size);
        }
        size *= 0.9;
    }
}

/// Render a cover. `spectrum` (32 values 0..1) adds an audio fingerprint ring.
/// Returns the render target; keep it alive (its pass runs at end of frame).
pub fn render(g: &mut Gfx, title: &str, artist: &str, hue: f32, seed: u64, spectrum: Option<&[f32]>) -> RenderTarget {
    let s = SIZE as f32;
    let rt = make_rt(SIZE, SIZE);
    let (old_scale, old_shake) = (g.scale, g.shake);
    g.scale = 1.0;
    g.shake = Vec2::ZERO;
    set_camera(&rt_cam(&rt, s, s));
    clear_background(BLACK);

    let mut rng = Rng::new(seed);
    let c1 = hsv(hue, 0.62, 0.97);
    let c2 = hsv(hue + 0.08, 0.82, 0.62);
    let deep = hsv(hue + 0.03, 0.9, 0.17);
    let pop = hsv(hue + 0.47, 0.5, 1.0);
    let variant = seed % 3;

    match variant {
        0 => {
            // ---------------- Rings / vinyl
            draw::quad(
                [vec2(0.0, 0.0), vec2(s, 0.0), vec2(s, s), vec2(0.0, s)],
                [c1, c2, deep, scale_rgb(c2, 0.8)],
            );
            for y in 0..20 {
                for x in 0..20 {
                    let fx = x as f32 / 19.0;
                    let fy = y as f32 / 19.0;
                    let k = 1.0 - (fx + fy) * 0.75;
                    if k > 0.0 {
                        draw::disc(vec2(14.0 + x as f32 * 26.0, 14.0 + y as f32 * 26.0), 7.0 * k, alpha(WHITE, 0.2), 10);
                    }
                }
            }
            let c = vec2(s * 0.70, s * 0.60);
            let mut r = 40.0;
            let mut i = 0;
            while r < 330.0 {
                draw::ring(c, r, 2.0, alpha(deep, if i % 2 == 0 { 0.55 } else { 0.3 }), 72);
                r += 12.0 + (i % 3) as f32 * 4.0;
                i += 1;
            }
            draw::disc(c, 70.0, deep, 48);
            draw::disc(c, 66.0, alpha(pop, 0.9), 48);
            draw::disc(c, 8.0, deep, 16);
            let a0 = rng.range(0.0, 6.0);
            draw::arc(c, 190.0, 14.0, a0, a0 + 1.6, alpha(WHITE, 0.85), 48);
            draw::arc(c, 230.0, 5.0, a0 + 2.5, a0 + 3.3, alpha(pop, 0.9), 32);
            if let Some(sp) = spectrum {
                let n = sp.len();
                for (k, v) in sp.iter().enumerate() {
                    for side in [1.0f32, -1.0] {
                        let ang = -std::f32::consts::FRAC_PI_2 + side * (k as f32 + 0.5) / n as f32 * std::f32::consts::PI;
                        let d = vec2(ang.cos(), ang.sin());
                        let r0 = 84.0;
                        let r1 = r0 + 8.0 + v * 80.0;
                        draw_line(c.x + d.x * r0, c.y + d.y * r0, c.x + d.x * r1, c.y + d.y * r1, 5.0, alpha(WHITE, 0.85));
                    }
                }
            }
        }
        1 => {
            // ---------------- Diagonal bands + burst
            draw::quad(
                [vec2(0.0, 0.0), vec2(s, 0.0), vec2(s, s), vec2(0.0, s)],
                [deep, scale_rgb(c2, 0.7), deep, scale_rgb(deep, 0.6)],
            );
            let o = vec2(s * rng.range(0.55, 0.8), s * rng.range(0.25, 0.45));
            for k in 0..36 {
                let a = k as f32 / 36.0 * std::f32::consts::TAU;
                let d = vec2(a.cos(), a.sin());
                let w = if k % 2 == 0 { 0.06 } else { 0.03 };
                draw::poly(
                    &[o, o + vec2((a - w).cos(), (a - w).sin()) * 900.0, o + d * 900.0],
                    alpha(WHITE, 0.05),
                );
            }
            draw::disc(o, 130.0, alpha(c1, 0.95), 64);
            draw::ring(o, 150.0, 3.0, alpha(WHITE, 0.6), 64);
            let bands = [(c1, 90.0, 0.85), (pop, 26.0, 0.9), (c2, 54.0, 0.8)];
            let mut off = rng.range(-60.0, 40.0);
            for (col, wd, al) in bands {
                let y = s * 0.62 + off;
                draw::poly(
                    &[vec2(-50.0, y + 120.0), vec2(s + 50.0, y - 160.0), vec2(s + 50.0, y - 160.0 + wd), vec2(-50.0, y + 120.0 + wd)],
                    alpha(col, al),
                );
                off += wd + 18.0;
            }
            if let Some(sp) = spectrum {
                let n = sp.len();
                for (k, v) in sp.iter().enumerate() {
                    let x = 24.0 + k as f32 * (s - 48.0) / n as f32;
                    let hh = 6.0 + v * 70.0;
                    draw_rectangle(x, 40.0 + 70.0 - hh, (s - 48.0) / n as f32 - 4.0, hh, alpha(WHITE, 0.7));
                }
            }
        }
        _ => {
            // ---------------- Diamond lattice
            draw::grad_v(Rect::new(0.0, 0.0, s, s), c2, deep);
            let step = 64.0;
            for y in -1..10 {
                for x in -1..10 {
                    let cx = x as f32 * step + if y % 2 == 0 { 0.0 } else { step / 2.0 };
                    draw::diamond_line(vec2(cx, y as f32 * step / 2.0), step / 2.0, 1.5, alpha(WHITE, 0.08));
                }
            }
            let c = vec2(s * 0.5, s * 0.44);
            let r = 170.0;
            draw::quad(
                [vec2(c.x, c.y - r), vec2(c.x + r, c.y), vec2(c.x, c.y + r), vec2(c.x - r, c.y)],
                [brighten(c1, 0.3), c1, pop, c1],
            );
            draw::diamond_line(c, r - 22.0, 3.0, alpha(WHITE, 0.8));
            draw::diamond_line(c, r + 20.0, 2.0, alpha(WHITE, 0.35));
            draw::diamond(c, 26.0, deep);
            if let Some(sp) = spectrum {
                let n = sp.len();
                for (k, v) in sp.iter().enumerate() {
                    let ang = k as f32 / n as f32 * std::f32::consts::TAU;
                    let d = vec2(ang.cos(), ang.sin());
                    let r0 = 40.0;
                    let r1 = r0 + 6.0 + v * 60.0;
                    draw_line(c.x + d.x * r0, c.y + d.y * r0, c.x + d.x * r1, c.y + d.y * r1, 4.0, alpha(deep, 0.8));
                }
            }
        }
    }

    // Sparkles.
    for _ in 0..(3 + rng.index(3)) {
        let p = vec2(rng.range(30.0, s - 30.0), rng.range(30.0, s * 0.6));
        draw::sparkle(p, rng.range(8.0, 20.0), 0.0, alpha(WHITE, 0.9));
    }

    // Typography block.
    let (lines, size) = wrap_title(g, title, s - 70.0, 74.0);
    let n = lines.len() as f32;
    let block_h = n * size * 0.95 + 46.0;
    let y0 = s - block_h - 26.0;
    draw::poly(
        &[vec2(0.0, y0 - 6.0), vec2(s * 0.92, y0 - 6.0 - 24.0), vec2(s, y0 - 30.0), vec2(s, s), vec2(0.0, s)],
        alpha(deep, 0.82),
    );
    draw_line(0.0, y0 - 6.0, s * 0.92, y0 - 30.0, 4.0, alpha(pop, 0.95));
    let artist_up = artist.to_uppercase();
    let art = draw::fit(g, F::UiBold, &artist_up, 22.0, 0.14, s - 70.0);
    draw::text_t(g, F::UiBold, &art, 32.0, y0 + 22.0, 22.0, 0.14, pop, Align::Left);
    for (i, l) in lines.iter().enumerate() {
        let y = y0 + 46.0 + size * 0.5 + i as f32 * size * 0.95;
        draw::text_t(g, F::Hero, l, 30.0, y, size, 0.0, WHITE, Align::Left);
    }

    g.scale = old_scale;
    g.shake = old_shake;
    rt.texture.set_filter(FilterMode::Linear);
    rt
}

// ---------------------------------------------------------------- generated cover as a file

/// Bump when the cover design above changes, so covers saved by older versions are redrawn.
const STYLE: u32 = 1;
const CACHE_PREFIX: &str = ".generated-cover-";

/// File name of the saved fallback cover for the song as it is now (title, artist, hue,
/// fingerprint): a renamed or re-analysed song gets a new one. Not `cover.*`, so it is never
/// mistaken for real cover art (publishing, the visualizer).
fn cache_name(e: &crate::song::SongEntry) -> String {
    let m = &e.meta;
    let mut key = format!("{STYLE}|{}|{}|{}|{:08x}|", e.id, m.title, m.artist, m.hue.to_bits());
    for b in &m.fingerprint {
        key.push_str(&format!("{b:02x}"));
    }
    format!("{CACHE_PREFIX}{:016x}.png", hash_str(&key))
}

/// Only songs in the player's own data folder (never inside the app bundle or a dev checkout).
fn cacheable(e: &crate::song::SongEntry) -> bool {
    let (Ok(data), Ok(dir)) = (std::fs::canonicalize(crate::song::data_dir()), std::fs::canonicalize(&e.dir)) else { return false };
    dir.starts_with(data) && (e.protected() || dir.join("song.json").is_file())
}

/// The fallback cover saved on an earlier run, if the song still looks the same.
pub fn load_generated(e: &crate::song::SongEntry) -> Option<Texture2D> {
    let path = e.dir.join(cache_name(e));
    let bytes = std::fs::read(&path).ok()?;
    match Image::from_file_with_format(&bytes, Some(ImageFormat::Png)) {
        Ok(img) if img.width as u32 == SIZE && img.height as u32 == SIZE => {
            let t = Texture2D::from_image(&img);
            t.set_filter(FilterMode::Linear);
            Some(t)
        }
        _ => {
            let _ = std::fs::remove_file(&path);
            None
        }
    }
}

/// Save a cover just made by [`render`] into the song's folder, so later runs load the file
/// instead of drawing it again (older saved versions are removed). PNG encoding runs on a
/// worker thread.
pub fn save_generated(rt: &RenderTarget, e: &crate::song::SongEntry) {
    if !cacheable(e) {
        return;
    }
    // The cover's draw calls are still batched: run them, then read the pixels back.
    unsafe { get_internal_gl().flush() };
    let img = rt.texture.get_texture_data();
    let (dir, name) = (e.dir.clone(), cache_name(e));
    std::thread::spawn(move || {
        let part = dir.join(format!("{name}.part"));
        let ok = image::save_buffer_with_format(&part, &img.bytes, SIZE, SIZE, image::ColorType::Rgba8, image::ImageFormat::Png).is_ok()
            && std::fs::rename(&part, dir.join(&name)).is_ok();
        if !ok {
            let _ = std::fs::remove_file(&part);
            return;
        }
        for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let n = old.file_name().to_string_lossy().to_string();
            if n.starts_with(CACHE_PREFIX) && n != name {
                let _ = std::fs::remove_file(old.path());
            }
        }
    });
}

/// A song's cover art as pixels: its `cover.png`, else a generated cover saved on an earlier
/// run. No GPU, so a worker thread can do the decoding (upload with `Texture2D::from_image`).
pub fn decode(e: &crate::song::SongEntry) -> Option<Image> {
    for name in ["cover.png", "Cover.png", "cover.PNG"] {
        if let Some(bytes) = e.read(name) {
            return Image::from_file_with_format(&bytes, Some(ImageFormat::Png)).ok();
        }
    }
    let bytes = std::fs::read(e.dir.join(cache_name(e))).ok()?;
    Image::from_file_with_format(&bytes, Some(ImageFormat::Png)).ok().filter(|img| img.width as u32 == SIZE && img.height as u32 == SIZE)
}

/// The song's `cover.png` (folder or level package), if it has one.
pub fn load_png(e: &crate::song::SongEntry) -> Option<Texture2D> {
    for name in ["cover.png", "Cover.png", "cover.PNG"] {
        if let Some(bytes) = e.read(name) {
            let t = Texture2D::from_file_with_format(&bytes, Some(ImageFormat::Png));
            t.set_filter(FilterMode::Linear);
            return Some(t);
        }
    }
    None
}
