//! `toki --export-assets <dir>`: renders the fixed content the game used to generate in code at
//! startup into files under `<dir>` (normally `assets/`, where the build embeds them from):
//!
//!   sfx/synth/*.wav   synthesized sound effects (synth.rs), 48 kHz 32-bit float stereo
//!   textures/*.png    glow sprite and lit-sphere textures (gfx/mod.rs)
//!   logo/*.png        logo art (logo.rs vector recipe)
//!
//! Every file is checked against its generator, and the logo images are compared with the
//! vector logo at the sizes the game draws it (`TOKI_EXPORT_CHECK_DIR=<dir>` also saves both
//! renders as PNGs). Rebuild afterwards to embed changed files.
//! Opens a small window (the logo is rendered on the GPU).

use std::path::{Path, PathBuf};

use macroquad::prelude::*;

use crate::audio::SoundBuffer;

pub fn window_conf() -> Conf {
    Conf { window_title: "Toki - exporting assets".to_owned(), window_width: 640, window_height: 360, ..Default::default() }
}

/// 32-bit float stereo WAV (WAVE_FORMAT_IEEE_FLOAT): the samples exactly as generated.
fn wav_f32(b: &SoundBuffer) -> Vec<u8> {
    let data = (b.samples.len() * 4) as u32;
    let mut o = Vec::with_capacity(58 + data as usize);
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&(50 + data).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&18u32.to_le_bytes());
    o.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    o.extend_from_slice(&2u16.to_le_bytes()); // stereo
    o.extend_from_slice(&b.rate.to_le_bytes());
    o.extend_from_slice(&(b.rate * 8).to_le_bytes()); // bytes per second
    o.extend_from_slice(&8u16.to_le_bytes()); // bytes per frame
    o.extend_from_slice(&32u16.to_le_bytes()); // bits per sample
    o.extend_from_slice(&0u16.to_le_bytes()); // no extension
    o.extend_from_slice(b"fact");
    o.extend_from_slice(&4u32.to_le_bytes());
    o.extend_from_slice(&(b.frames() as u32).to_le_bytes());
    o.extend_from_slice(b"data");
    o.extend_from_slice(&data.to_le_bytes());
    for s in &b.samples {
        o.extend_from_slice(&s.to_le_bytes());
    }
    o
}

fn png(img: &Image) -> Vec<u8> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Best, FilterType::Adaptive)
        .write_image(&img.bytes, img.width as u32, img.height as u32, image::ColorType::Rgba8)
        .expect("png encode");
    out
}

fn decode_png(bytes: &[u8]) -> Image {
    Image::from_file_with_format(bytes, Some(ImageFormat::Png)).expect("png decode")
}

/// Write `bytes` to `dir/name` and print one line about it.
fn write(dir: &Path, name: &str, bytes: &[u8], embedded: &[u8], what: &str) {
    std::fs::create_dir_all(dir).expect("create export folder");
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let state = if bytes == embedded { "same as the embedded file" } else { "CHANGED - rebuild to embed it" };
    println!("  {:<34} {:>9.1} KB  {:<34} {state}", path.display().to_string(), bytes.len() as f64 / 1024.0, what);
}

pub async fn run(dir: PathBuf) {
    next_frame().await;
    println!("Exporting Toki's generated assets to {}", dir.display());

    // ---- sound effects: decode the file again and require the exact samples
    let rate = crate::synth::EXPORT_RATE;
    println!("\nsound effects ({rate} Hz, 32-bit float WAV)");
    for (_, name, embedded) in crate::sfx::SYNTH {
        let b = crate::synth::recipe(name, rate as f32).unwrap_or_else(|| panic!("no recipe for {name}"));
        let bytes = wav_f32(&b);
        let (back, _) = crate::audio::decode_bytes(bytes.clone(), Some("wav")).expect("wav decode");
        assert!(back.rate == b.rate && back.samples == b.samples, "{name}.wav does not decode to the generated samples");
        write(&dir.join("sfx/synth"), &format!("{name}.wav"), &bytes, embedded, &format!("{:.3} s, decodes bit-exact", b.duration()));
    }

    // ---- UI textures: decode the PNG again and require the exact pixels
    println!("\nUI textures");
    for ((name, embedded), img) in crate::gfx::TEXTURE_FILES.iter().zip(crate::gfx::texture_images()) {
        let bytes = png(&img);
        assert!(decode_png(&bytes).bytes == img.bytes, "{name} does not decode to the generated pixels");
        write(&dir.join("textures"), name, &bytes, embedded, &format!("{}x{}, decodes bit-exact", img.width, img.height));
    }

    // ---- logo art (GPU)
    println!("\nlogo art");
    let logo_dir = dir.join("logo");
    let mut fresh: Vec<Vec<u8>> = Vec::new();
    for (sheet, emb) in crate::logo::SHEETS.iter().zip(crate::logo::EMBEDDED) {
        let img = crate::logo::render_sheet(sheet);
        let bytes = png(&img);
        write(&logo_dir, sheet.file, &bytes, emb, &format!("{}x{}", img.width, img.height));
        fresh.push(bytes);
    }

    // ---- logo check: the images, drawn the way the game draws them, against the vector logo
    println!("\nlogo images vs the vector logo (1920x1080, 4x MSAA; differences are 0..255 per channel)");
    let mut g = crate::gfx::Gfx::new();
    g.logo = crate::logo::LogoArt::upload(crate::logo::decode([&fresh[0], &fresh[1], &fresh[2]]).map(crate::logo::mip_chain));
    let keep = std::env::var("TOKI_EXPORT_CHECK_DIR").ok().map(PathBuf::from);
    let c = vec2(960.0, 540.0);
    let acc = Color::new(0.55, 0.36, 1.0, 1.0);
    // (label, variant, scale, progress k, beat pulse)
    let cases: [(&str, usize, f32, f32, f32); 9] = [
        ("title / login", 0, 0.42, 1.0, 0.0),
        ("title on the beat", 0, 0.42, 1.0, 1.0),
        ("credits", 0, 0.55, 1.0, 0.3),
        ("boot", 0, 1.0, 1.0, 0.0),
        ("boot on the beat", 0, 1.0, 1.0, 1.0),
        ("boot assembling k=0.3", 0, 1.0, 0.3, 0.0),
        ("boot assembling k=0.6", 0, 1.0, 0.6, 0.0),
        ("transition mark", 1, 0.9, 1.0, 0.0),
        ("mark on the beat", 1, 1.4, 1.0, 1.0),
    ];
    for (label, variant, s, k, pulse) in cases {
        let shoot = |vector: bool| {
            let rt = render_target_ex(1920, 1080, RenderTargetParams { sample_count: 4, depth: false });
            set_camera(&Camera2D { target: c, zoom: vec2(2.0 / 1920.0, 2.0 / 1080.0), render_target: Some(rt.clone()), ..Default::default() });
            clear_background(crate::ui::theme::BG0);
            if vector {
                crate::logo::draw_logo_vector(&g, variant, c, s, k, 1.3, pulse, acc);
            } else {
                crate::logo::draw_logo(&g, variant, c, s, k, 1.3, pulse, acc, acc);
            }
            unsafe { get_internal_gl().flush() };
            set_default_camera();
            rt.texture.get_texture_data()
        };
        let (a, b) = (shoot(true), shoot(false));
        let (mut sum, mut big, mut max, mut lit) = (0u64, 0usize, 0u8, 0usize);
        let bg = [7u8, 6, 15];
        for (pa, pb) in a.bytes.chunks_exact(4).zip(b.bytes.chunks_exact(4)) {
            let d = (0..3).map(|i| pa[i].abs_diff(pb[i])).max().unwrap_or(0);
            sum += d as u64;
            max = max.max(d);
            big += (d > 24) as usize;
            lit += (0..3).any(|i| pa[i].abs_diff(bg[i]) > 2) as usize;
        }
        let lit = lit.max(1);
        println!(
            "  {:<24} mean diff {:>5.2} over the logo's pixels, {:>5.2}% of them off by more than 24, max {:>3}",
            label,
            sum as f64 / lit as f64,
            big as f64 * 100.0 / lit as f64,
            max
        );
        if let Some(d) = &keep {
            let _ = std::fs::create_dir_all(d);
            let slug: String = label.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' }).collect();
            for (img, tag) in [(&a, "vector"), (&b, "images")] {
                let _ = image::save_buffer(d.join(format!("{slug}-{tag}.png")), &img.bytes, 1920, 1080, image::ColorType::Rgba8);
            }
        }
    }
    println!("\nDone. Rebuild (cargo build) so the game embeds any changed file.");
}
