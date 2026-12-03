//! `toki --export-assets <dir>`: renders the fixed content the game used to generate in code at
//! startup into files under `<dir>` (normally `assets/`, where the build embeds them from):
//!
//!   sfx/synth/*.wav   synthesized sound effects (synth.rs), 48 kHz 32-bit float stereo
//!   textures/*.png    glow sprite and lit-sphere textures (gfx/mod.rs)
//!
//! Every file is checked against its generator. Rebuild afterwards to embed changed files.
//! (The logo art in `logo/` comes from the brand vectors: tools/logo_art.py.)
//! Opens a small window.

use std::path::{Path, PathBuf};

use macroquad::prelude::*;

use crate::audio::SoundBuffer;

pub fn window_conf() -> Conf {
    Conf { window_title: "Euphonia - exporting assets".to_owned(), window_width: 640, window_height: 360, ..Default::default() }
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
    println!("Exporting Euphonia's generated assets to {}", dir.display());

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

    // ---- logo art: rendered from the Euphonia brand vectors by tools/logo_art.py, not here.
    println!("\nlogo art: python3 tools/logo_art.py (from the brand vectors)");

    println!("\nDone. Rebuild (cargo build) so the game embeds any changed file.");
}
