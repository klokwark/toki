//! The loading loop: plays from PLAY in song select through loading and the READY card, and is
//! low-passed away when the player starts the song.
//!
//! A track the player drops into `<data dir>/music/loading.(ogg|mp3|wav|flac)` is used if it's
//! there; otherwise Toki's own loop is rendered here (an original composition: pumping pad
//! chords, a quiet pluck arpeggio, half-time kick and hats). It's rendered once on a worker
//! thread and wraps seamlessly.

use std::f32::consts::TAU;
use std::sync::Arc;

use crate::audio::SoundBuffer;

pub const BPM: f64 = 118.0;
const BARS: usize = 8;

/// Toki's loop at `sr`: exactly 8 bars at 118 BPM, seamless.
pub fn render(sr: u32) -> SoundBuffer {
    let srf = sr as f32;
    let beat = 60.0 / BPM as f32;
    let len = (beat * 4.0 * BARS as f32 * srf).round() as usize;
    let tail = (2.5 * srf) as usize;
    let mut l = vec![0.0f32; len + tail];
    let mut r = vec![0.0f32; len + tail];
    // Two bars per chord (MIDI notes), i - VI - III - VII in E minor, voiced warm and open.
    let chords: [[u8; 4]; 4] = [[52, 59, 62, 66], [48, 55, 59, 64], [55, 59, 62, 69], [50, 57, 62, 64]];
    let hz = |m: u8| 440.0 * 2f32.powf((m as f32 - 69.0) / 12.0);

    // ---- pad: three detuned poly-BLEP saws per note, low-passed, pumping on every beat
    for (ci, chord) in chords.iter().enumerate() {
        let start = (ci as f32 * 8.0 * beat * srf) as usize;
        let dur = (8.0 * beat * srf) as usize;
        let rel = (1.2 * srf) as usize;
        for (ni, &m) in chord.iter().enumerate() {
            let f = hz(m);
            for (vi, det) in [-0.06f32, 0.0, 0.07].iter().enumerate() {
                let fr = f * 2f32.powf(det / 12.0);
                let mut ph = (ni as f32 * 0.37 + vi as f32 * 0.21).fract();
                let pan = if (ni + vi) % 2 == 0 { (0.75, 0.45) } else { (0.45, 0.75) };
                let mut lp = 0.0f32;
                for i in 0..dur + rel {
                    let idx = start + i;
                    if idx >= l.len() {
                        break;
                    }
                    let t = i as f32 / srf;
                    let env = (t / 0.35).min(1.0) * if i > dur { 1.0 - (i - dur) as f32 / rel as f32 } else { 1.0 };
                    let dt = fr / srf;
                    ph += dt;
                    if ph >= 1.0 {
                        ph -= 1.0;
                    }
                    let mut s = 2.0 * ph - 1.0;
                    s -= poly_blep(ph, dt);
                    // Gentle one-pole low-pass with a slow sweep.
                    let tt = idx as f32 / srf;
                    let fc = 900.0 + 500.0 * (TAU * tt / (beat * 16.0)).sin();
                    let a = 1.0 - (-TAU * fc / srf).exp();
                    lp += a * (s - lp);
                    let v = lp * env * 0.055;
                    l[idx] += v * pan.0;
                    r[idx] += v * pan.1;
                }
            }
        }
    }
    // Sidechain pump on the pad (every beat), applied before the drums are added.
    for i in 0..l.len() {
        // Duck eases in over a few ms (an instant drop would click on every beat).
        let t = (i as f32 / srf) % beat;
        let duck = (1.0 - (-t / 0.005).exp()) * (-t / 0.11).exp();
        let g = 1.0 - 0.6 * duck;
        l[i] *= g;
        r[i] *= g;
    }

    // ---- pluck arpeggio, 16ths, an octave up, ping-pong
    let pattern = [0usize, 2, 1, 3, 2, 1, 3, 2];
    let steps = BARS * 16;
    for s in 0..steps {
        let chord = &chords[(s / 32) % 4];
        let m = chord[pattern[s % 8]] + 12 + if s % 16 >= 12 { 12 } else { 0 };
        let f = hz(m);
        let at = (s as f32 * beat / 4.0 * srf) as usize;
        let n = (0.35 * srf) as usize;
        let accent = if s % 4 == 0 { 1.0 } else { 0.7 };
        let (pl, pr) = if s % 2 == 0 { (0.8, 0.4) } else { (0.4, 0.8) };
        for i in 0..n {
            let idx = at + i;
            if idx >= l.len() {
                break;
            }
            let t = i as f32 / srf;
            let env = (-t / 0.09).exp() * (t / 0.003).min(1.0);
            let v = ((TAU * f * t).sin() * 0.7 + (TAU * f * 2.0 * t).sin() * 0.18 * (-t / 0.03).exp()) * env * 0.05 * accent;
            l[idx] += v * pl;
            r[idx] += v * pr;
        }
    }

    // ---- half-time kick (beats 1 and 3) and soft hats (off-beats, a touch of swing)
    for b in 0..BARS * 4 {
        let at = (b as f32 * beat * srf) as usize;
        if b % 2 == 0 {
            let n = (0.45 * srf) as usize;
            let mut ph = 0.0f32;
            for i in 0..n {
                let idx = at + i;
                if idx >= l.len() {
                    break;
                }
                let t = i as f32 / srf;
                let f = 46.0 + 90.0 * (-t / 0.035).exp();
                ph += f / srf;
                let v = (ph * TAU).sin() * (-t / 0.16).exp() * (t / 0.002).min(1.0) * 0.32;
                l[idx] += v;
                r[idx] += v;
            }
        }
        let hat_at = at + ((0.5 + 0.03) * beat * srf) as usize;
        let n = (0.05 * srf) as usize;
        let mut seed = 0x9e37_79b9u32 ^ (b as u32).wrapping_mul(2654435761);
        let mut prev = 0.0f32;
        for i in 0..n {
            let idx = hat_at + i;
            if idx >= l.len() {
                break;
            }
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let w = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
            let hp = w - prev; // crude high-pass
            prev = w;
            let t = i as f32 / srf;
            let v = hp * (-t / 0.012).exp() * 0.035;
            l[idx] += v * 0.8;
            r[idx] += v;
        }
    }

    // Wrap the tails into the start so the loop is seamless, then trim.
    for i in 0..tail {
        l[i] += l[len + i];
        r[i] += r[len + i];
    }
    l.truncate(len);
    r.truncate(len);
    // Peak-normalise to leave headroom under the songs.
    let peak = l.iter().chain(r.iter()).fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let k = 0.5 / peak;
    let samples = l.iter().zip(r.iter()).flat_map(|(a, b)| [*a * k, *b * k]).collect();
    SoundBuffer { samples, rate: sr }
}

/// Poly-BLEP correction for a naive saw (removes most aliasing).
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// The player's own loading track, if they put one in `<data dir>/music/`.
pub fn custom_file() -> Option<std::path::PathBuf> {
    let dir = crate::song::data_dir().join("music");
    ["ogg", "mp3", "wav", "flac"].iter().map(|e| dir.join(format!("loading.{e}"))).find(|p| p.is_file())
}

/// Load the custom track or render Toki's loop (call on a worker thread).
pub fn load(sr: u32) -> Arc<SoundBuffer> {
    if let Some(p) = custom_file() {
        match crate::audio::decode_file(&p) {
            Ok((b, _)) => return Arc::new(b),
            Err(e) => eprintln!("[loading music] {}: {e}", p.display()),
        }
    }
    Arc::new(render(sr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_is_eight_bars_seamless_and_has_headroom() {
        let sr = 22050;
        let b = render(sr);
        let frames = b.samples.len() / 2;
        let want = (60.0 / BPM * 32.0 * sr as f64).round() as usize;
        assert_eq!(frames, want);
        let peak = b.samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((peak - 0.5).abs() < 1e-3, "peak {peak}");
        // The seam (last frame -> first frame) moves no more than the music does anywhere else.
        let left: Vec<f32> = b.samples.iter().step_by(2).copied().collect();
        let steepest = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let seam = (left[0] - left[left.len() - 1]).abs();
        assert!(seam <= steepest * 1.05, "seam jump {seam} vs steepest step {steepest}");
        // It isn't silence anywhere for long (pad holds through).
        let quiet = b.samples.chunks(2 * sr as usize / 10).filter(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs())) < 0.01).count();
        assert_eq!(quiet, 0);
    }
}
