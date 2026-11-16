//! Toki's synthesized sound design: a small DSP toolkit (oscillators, envelopes, filters,
//! FM bells, reverb) plus one recipe per sound so the whole set shares one character.
//!
//! The game no longer runs these at startup: `toki --export-assets assets/` renders the
//! shipped set ([`recipe`], listed in `sfx::SYNTH`) to assets/sfx/synth/*.wav (48 kHz,
//! 32-bit float) and sfx.rs plays those files. Recipes marked `allow(dead_code)` are retired:
//! their slots play CC0 recordings (assets/sfx/CREDITS.txt); they stay for reference and the
//! render test.

use crate::audio::SoundBuffer;
use std::f32::consts::TAU;

struct Buf {
    l: Vec<f32>,
    r: Vec<f32>,
    sr: f32,
}

impl Buf {
    fn new(secs: f32, sr: f32) -> Buf {
        let n = (secs * sr) as usize;
        Buf { l: vec![0.0; n], r: vec![0.0; n], sr }
    }
    fn len(&self) -> usize {
        self.l.len()
    }
    /// Add a mono signal starting at `at` seconds with constant pan (-1..1).
    fn add(&mut self, at: f32, pan: f32, sig: &[f32]) {
        let start = (at * self.sr) as usize;
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        let (gl, gr) = (a.cos() * 1.414, a.sin() * 1.414);
        for (i, v) in sig.iter().enumerate() {
            let k = start + i;
            if k >= self.l.len() {
                break;
            }
            self.l[k] += v * gl;
            self.r[k] += v * gr;
        }
    }
    fn finish(mut self, peak: f32, drive: f32) -> SoundBuffer {
        if drive > 0.0 {
            for v in self.l.iter_mut().chain(self.r.iter_mut()) {
                *v = (*v * (1.0 + drive)).tanh() / (1.0 + drive).tanh();
            }
        }
        let m = self.l.iter().chain(self.r.iter()).fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
        let g = peak / m;
        // Tiny fade-out so nothing clicks at the end.
        let n = self.len();
        let fade = (self.sr * 0.004) as usize;
        let mut samples = Vec::with_capacity(n * 2);
        for i in 0..n {
            let f = if i + fade > n { (n - i) as f32 / fade as f32 } else { 1.0 };
            samples.push(self.l[i] * g * f);
            samples.push(self.r[i] * g * f);
        }
        SoundBuffer { samples, rate: self.sr as u32 }
    }
}

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn exp_env(t: f32, tau: f32) -> f32 {
    (-t / tau).exp()
}

fn attack(t: f32, a: f32) -> f32 {
    if a <= 0.0 {
        1.0
    } else {
        (t / a).min(1.0)
    }
}

/// Sine with exponential pitch glide f0 -> f1 (time constant tau_p).
fn sweep_sine(secs: f32, sr: f32, f0: f32, f1: f32, tau_p: f32, tau_a: f32) -> Vec<f32> {
    let n = (secs * sr) as usize;
    let mut ph = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let f = f1 + (f0 - f1) * (-t / tau_p).exp();
            ph += f / sr;
            (ph * TAU).sin() * exp_env(t, tau_a) * attack(t, 0.0015)
        })
        .collect()
}

/// FM bell: carrier `f`, modulator ratio `ratio`, decaying index.
fn bell(secs: f32, sr: f32, f: f32, ratio: f32, index: f32, tau: f32) -> Vec<f32> {
    let n = (secs * sr) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let idx = index * exp_env(t, tau * 0.4);
            let m = (TAU * f * ratio * t).sin() * idx;
            (TAU * f * t + m).sin() * exp_env(t, tau) * attack(t, 0.002)
        })
        .collect()
}

/// Band-limited-ish saw via a few harmonics, with pitch glide.
fn saw(secs: f32, sr: f32, f0: f32, f1: f32, tau_p: f32) -> Vec<f32> {
    let n = (secs * sr) as usize;
    let mut ph = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let f = f1 + (f0 - f1) * (-t / tau_p).exp();
            ph += f / sr;
            let mut v = 0.0;
            let harm = ((sr * 0.45) / f.max(20.0)).min(24.0) as i32;
            for h in 1..=harm.max(1) {
                v += (ph * TAU * h as f32).sin() / h as f32;
            }
            v * 0.55
        })
        .collect()
}

fn noise(secs: f32, sr: f32, seed: u32) -> Vec<f32> {
    let mut n = Noise(seed | 1);
    (0..(secs * sr) as usize).map(|_| n.next()).collect()
}

fn mul_env(sig: &mut [f32], sr: f32, f: impl Fn(f32) -> f32) {
    for (i, v) in sig.iter_mut().enumerate() {
        *v *= f(i as f32 / sr);
    }
}

/// State-variable filter, cutoff can move over time. mode: 0 low, 1 band, 2 high.
fn svf(sig: &mut [f32], sr: f32, mode: u8, q: f32, cutoff: impl Fn(f32) -> f32) {
    let (mut lp, mut bp) = (0.0f32, 0.0f32);
    let damp = 1.0 / q.max(0.3);
    for (i, v) in sig.iter_mut().enumerate() {
        let fc = cutoff(i as f32 / sr).clamp(20.0, sr * 0.45);
        let f = 2.0 * (std::f32::consts::PI * fc / sr).sin();
        let hp = *v - lp - damp * bp;
        bp += f * hp;
        lp += f * bp;
        *v = match mode {
            0 => lp,
            1 => bp,
            _ => hp,
        };
    }
}

/// Small Schroeder reverb (stereo-ish via slightly different delays), returns wet tail added.
fn reverb(b: &mut Buf, wet: f32, size: f32) {
    let sr = b.sr;
    for (ch, offset) in [(0usize, 0.0f32), (1, 0.0013)] {
        let input: Vec<f32> = if ch == 0 { b.l.clone() } else { b.r.clone() };
        let mut out = vec![0.0f32; input.len()];
        for d in [0.0297f32, 0.0371, 0.0411, 0.0437] {
            let delay = (((d + offset) * size) * sr) as usize;
            let mut buf = vec![0.0f32; delay.max(1)];
            let mut idx = 0;
            for i in 0..input.len() {
                let y = buf[idx];
                buf[idx] = input[i] + y * 0.78;
                idx = (idx + 1) % buf.len();
                out[i] += y * 0.25;
            }
        }
        for (d, g) in [(0.005f32, 0.7f32), (0.0017, 0.7)] {
            let delay = ((d * sr) as usize).max(1);
            let mut buf = vec![0.0f32; delay];
            let mut idx = 0;
            for v in out.iter_mut() {
                let bv = buf[idx];
                let y = -g * *v + bv;
                buf[idx] = *v + g * y;
                idx = (idx + 1) % delay;
                *v = y;
            }
        }
        let target = if ch == 0 { &mut b.l } else { &mut b.r };
        for (t, o) in target.iter_mut().zip(out.iter()) {
            *t += o * wet;
        }
    }
}

// ====================================================================== shipped set

/// Sample rate of the pre-rendered files in assets/sfx/synth.
pub const EXPORT_RATE: u32 = 48_000;

/// Render one shipped sound by its file name (assets/sfx/synth/<name>.wav, listed in
/// `sfx::SYNTH`) at `sr`. Used by `--export-assets` and the tests.
pub fn recipe(name: &str, sr: f32) -> Option<SoundBuffer> {
    Some(match name {
        "hit" => hit(sr),
        "hit-soft" => hit_soft(sr),
        // The recorded racket strike (CC0, assets/sfx/CREDITS.txt) layered with a sub thump.
        "smash" => {
            let bytes = include_bytes!("../assets/sfx/tennis-smash.mp3").to_vec();
            let (b, _) = crate::audio::decode_bytes(bytes, Some("mp3")).ok()?;
            smash_from_sample(&b, sr)
        }
        "smash-zap" => smash_zap(sr),
        "overdrive" => overdrive(sr),
        "fail" => fail(sr),
        "clear" => clear(sr),
        "grade" => grade(sr),
        "remove" => tick(sr, 880.0),
        "wall" => wall(sr),
        "metro" => crate::audio::synth_click(1320.0, 0.08, sr as u32),
        "metro-accent" => crate::audio::synth_click(1980.0, 0.1, sr as u32),
        _ => return None,
    })
}

// ====================================================================== recipes

pub fn hit(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.2, sr);
    b.add(0.0, 0.0, &sweep_sine(0.2, sr, 540.0, 250.0, 0.012, 0.045).iter().map(|v| v * 0.75).collect::<Vec<_>>());
    let mut click = noise(0.02, sr, 7);
    svf(&mut click, sr, 2, 0.7, |_| 3500.0);
    mul_env(&mut click, sr, |t| exp_env(t, 0.003) * 0.45);
    b.add(0.0, 0.0, &click);
    b.add(0.0, 0.0, &bell(0.2, sr, 1318.5, 1.41, 2.0, 0.07).iter().map(|v| v * 0.22).collect::<Vec<_>>());
    b.finish(0.9, 0.6)
}

pub fn hit_soft(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.09, sr);
    b.add(0.0, 0.0, &sweep_sine(0.09, sr, 2400.0, 1760.0, 0.004, 0.022));
    let mut c = noise(0.01, sr, 9);
    svf(&mut c, sr, 2, 0.7, |_| 5000.0);
    mul_env(&mut c, sr, |t| exp_env(t, 0.002) * 0.3);
    b.add(0.0, 0.0, &c);
    b.finish(0.75, 0.0)
}

#[allow(dead_code)]
pub fn smash(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.6, sr);
    b.add(0.0, 0.0, &sweep_sine(0.6, sr, 170.0, 46.0, 0.03, 0.16));
    let mut snap = noise(0.3, sr, 11);
    svf(&mut snap, sr, 1, 0.9, |_| 1900.0);
    mul_env(&mut snap, sr, |t| exp_env(t, 0.07) * 0.9);
    b.add(0.0, 0.0, &snap);
    let mut zap = saw(0.25, sr, 420.0, 1800.0, 0.06);
    svf(&mut zap, sr, 0, 1.2, |t| 1500.0 + t * 16000.0);
    mul_env(&mut zap, sr, |t| exp_env(t, 0.09) * 0.25);
    b.add(0.0, -0.3, &zap);
    b.add(0.03, 0.3, &bell(0.5, sr, 2637.0, 1.5, 3.0, 0.18).iter().map(|v| v * 0.12).collect::<Vec<_>>());
    reverb(&mut b, 0.12, 1.0);
    b.finish(0.95, 1.4)
}

pub fn smash_zap(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.22, sr);
    let mut n = noise(0.22, sr, 13);
    svf(&mut n, sr, 1, 2.0, |t| 800.0 * (1.0 + t * 40.0));
    mul_env(&mut n, sr, |t| (t / 0.18).min(1.0).powf(2.0) * if t > 0.19 { 0.0 } else { 1.0 });
    b.add(0.0, 0.0, &n);
    b.finish(0.6, 0.0)
}

#[allow(dead_code)]
pub fn miss(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.32, sr);
    b.add(0.0, 0.0, &sweep_sine(0.32, sr, 230.0, 85.0, 0.06, 0.11));
    let mut th = noise(0.2, sr, 17);
    svf(&mut th, sr, 0, 0.7, |_| 380.0);
    mul_env(&mut th, sr, |t| exp_env(t, 0.05) * 1.2);
    b.add(0.0, 0.0, &th);
    b.finish(0.75, 0.3)
}

#[allow(dead_code)]
pub fn ui_hover(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.05, sr);
    b.add(0.0, 0.0, &sweep_sine(0.05, sr, 2600.0, 2300.0, 0.005, 0.009));
    b.finish(0.5, 0.0)
}

#[allow(dead_code)]
pub fn ui_nav(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.08, sr);
    b.add(0.0, 0.0, &bell(0.08, sr, 1180.0, 2.76, 1.6, 0.018));
    b.finish(0.65, 0.0)
}

fn chime(sr: f32, notes: &[(f32, f32)], tau: f32, len: f32, wet: f32) -> SoundBuffer {
    let mut b = Buf::new(len, sr);
    for (i, (at, f)) in notes.iter().enumerate() {
        let pan = if notes.len() > 1 { -0.3 + 0.6 * i as f32 / (notes.len() - 1) as f32 } else { 0.0 };
        b.add(*at, pan, &bell(len - at, sr, *f, 2.0, 1.4, tau).iter().map(|v| v * 0.6).collect::<Vec<_>>());
        b.add(*at, pan, &bell(len - at, sr, f * 2.0, 3.01, 0.6, tau * 0.6).iter().map(|v| v * 0.12).collect::<Vec<_>>());
    }
    reverb(&mut b, wet, 1.1);
    b.finish(0.85, 0.0)
}

#[allow(dead_code)]
pub fn ui_select(sr: f32) -> SoundBuffer {
    chime(sr, &[(0.0, 1046.5), (0.055, 1568.0)], 0.14, 0.5, 0.22)
}

#[allow(dead_code)]
pub fn ui_back(sr: f32) -> SoundBuffer {
    chime(sr, &[(0.0, 784.0), (0.05, 523.3)], 0.1, 0.38, 0.15)
}

#[allow(dead_code)]
pub fn ui_toggle(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.08, sr);
    b.add(0.0, 0.0, &sweep_sine(0.04, sr, 1500.0, 1500.0, 0.01, 0.012));
    b.add(0.025, 0.0, &sweep_sine(0.05, sr, 1980.0, 1980.0, 0.01, 0.014));
    b.finish(0.6, 0.0)
}

#[allow(dead_code)]
pub fn ui_error(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.26, sr);
    for at in [0.0f32, 0.12] {
        let mut s = saw(0.09, sr, 196.0, 190.0, 0.05);
        svf(&mut s, sr, 0, 0.8, |_| 1100.0);
        mul_env(&mut s, sr, |t| attack(t, 0.004) * exp_env(t, 0.05));
        b.add(at, 0.0, &s);
    }
    b.finish(0.6, 0.2)
}

#[allow(dead_code)]
pub fn whoosh(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.45, sr);
    let mut n = noise(0.45, sr, 21);
    svf(&mut n, sr, 1, 1.4, |t| 300.0 * (1.0 + t * 30.0));
    mul_env(&mut n, sr, |t| (std::f32::consts::PI * (t / 0.42).min(1.0)).sin().max(0.0).powf(1.5));
    // Pan sweep left -> right by splitting into chunks.
    let chunk = n.len() / 6;
    for (k, part) in n.chunks(chunk.max(1)).enumerate() {
        b.add(k as f32 * chunk as f32 / sr, -0.8 + 1.6 * k as f32 / 5.0, part);
    }
    b.finish(0.55, 0.0)
}

#[allow(dead_code)]
pub fn combo(sr: f32) -> SoundBuffer {
    chime(sr, &[(0.0, 1046.5), (0.045, 1318.5), (0.09, 1568.0), (0.135, 2093.0)], 0.18, 0.8, 0.28)
}

pub fn overdrive(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(1.1, sr);
    let mut n = noise(0.42, sr, 23);
    svf(&mut n, sr, 1, 1.6, |t| 400.0 * (1.0 + t * 45.0));
    mul_env(&mut n, sr, |t| (t / 0.4).min(1.0).powf(2.0) * 0.8);
    b.add(0.0, 0.0, &n);
    for (f, pan) in [(261.6f32, -0.4f32), (329.6, 0.4), (392.0, -0.2), (523.3, 0.2)] {
        let mut s = saw(0.7, sr, f, f, 1.0);
        svf(&mut s, sr, 0, 1.4, |t| 300.0 + 6000.0 * (1.0 - (-t / 0.05).exp()));
        mul_env(&mut s, sr, |t| attack(t, 0.005) * exp_env(t, 0.25) * 0.35);
        b.add(0.4, pan, &s);
    }
    b.add(0.4, 0.0, &sweep_sine(0.5, sr, 140.0, 50.0, 0.04, 0.2));
    reverb(&mut b, 0.18, 1.2);
    b.finish(0.9, 0.5)
}

pub fn fail(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(1.2, sr);
    for (f, pan) in [(330.0f32, -0.3f32), (392.0, 0.3), (494.0, 0.0)] {
        let n = (1.1 * sr) as usize;
        let mut ph = 0.0f32;
        let mut s: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / sr;
                let ff = f * (1.0 - t / 1.1).powf(2.2).max(0.04);
                ph += ff / sr;
                ((ph * TAU).sin() + 0.4 * (ph * TAU * 2.0).sin()) * (1.0 - t / 1.1)
            })
            .collect();
        svf(&mut s, sr, 0, 0.8, |t| 3000.0 * (1.0 - t / 1.2) + 100.0);
        b.add(0.0, pan, &s);
    }
    b.finish(0.75, 0.4)
}

pub fn clear(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(1.6, sr);
    for (i, f) in [523.3f32, 659.3, 784.0, 987.8].iter().enumerate() {
        for det in [0.997f32, 1.003] {
            let n = (1.5 * sr) as usize;
            let s: Vec<f32> = (0..n)
                .map(|k| {
                    let t = k as f32 / sr;
                    (TAU * f * det * t).sin() * attack(t, 0.08) * exp_env(t, 0.6) * 0.25
                })
                .collect();
            b.add(i as f32 * 0.03, if det < 1.0 { -0.4 } else { 0.4 }, &s);
        }
    }
    b.add(0.05, 0.0, &bell(1.2, sr, 2093.0, 2.0, 1.2, 0.3).iter().map(|v| v * 0.2).collect::<Vec<_>>());
    reverb(&mut b, 0.25, 1.3);
    b.finish(0.8, 0.0)
}

pub fn grade(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(1.3, sr);
    b.add(0.0, 0.0, &sweep_sine(1.0, sr, 90.0, 38.0, 0.08, 0.3));
    let mut crack = noise(0.2, sr, 31);
    svf(&mut crack, sr, 2, 0.7, |_| 1800.0);
    mul_env(&mut crack, sr, |t| exp_env(t, 0.03));
    b.add(0.0, 0.0, &crack);
    b.add(0.0, -0.2, &bell(1.2, sr, 3136.0, 1.41, 2.5, 0.45).iter().map(|v| v * 0.22).collect::<Vec<_>>());
    b.add(0.0, 0.2, &bell(1.2, sr, 1568.0, 2.0, 1.5, 0.5).iter().map(|v| v * 0.2).collect::<Vec<_>>());
    reverb(&mut b, 0.22, 1.3);
    b.finish(0.95, 0.8)
}

pub fn tick(sr: f32, f: f32) -> SoundBuffer {
    let mut b = Buf::new(0.06, sr);
    b.add(0.0, 0.0, &bell(0.06, sr, f, 2.76, 1.2, 0.02));
    b.finish(0.7, 0.0)
}

pub fn wall(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.2, sr);
    let mut s = sweep_sine(0.2, sr, 130.0, 80.0, 0.05, 0.07);
    svf(&mut s, sr, 0, 0.7, |_| 700.0);
    b.add(0.0, 0.0, &s);
    b.finish(0.5, 0.0)
}

#[allow(dead_code)]
pub fn start(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.9, sr);
    let mut n = noise(0.35, sr, 41);
    svf(&mut n, sr, 1, 1.4, |t| 300.0 * (1.0 + t * 60.0));
    mul_env(&mut n, sr, |t| (t / 0.33).min(1.0).powf(2.0) * 0.7);
    b.add(0.0, 0.0, &n);
    let c = chime(sr, &[(0.0, 1046.5), (0.0, 1318.5), (0.0, 1568.0)], 0.25, 0.5, 0.0);
    let mono: Vec<f32> = c.samples.chunks(2).map(|f| (f[0] + f[1]) * 0.5).collect();
    b.add(0.33, 0.0, &mono);
    reverb(&mut b, 0.2, 1.2);
    b.finish(0.8, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_wav(path: &str, b: &SoundBuffer) {
        let n = b.samples.len();
        let mut out = Vec::with_capacity(44 + n * 2);
        let data_len = (n * 2) as u32;
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&b.rate.to_le_bytes());
        out.extend_from_slice(&(b.rate * 4).to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for s in &b.samples {
            out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn all_sounds_render_cleanly() {
        let sr = 44100.0;
        let set: Vec<(&str, SoundBuffer)> = vec![
            ("hit", hit(sr)),
            ("hit_soft", hit_soft(sr)),
            ("smash", smash(sr)),
            ("smash_zap", smash_zap(sr)),
            ("miss", miss(sr)),
            ("ui_hover", ui_hover(sr)),
            ("ui_nav", ui_nav(sr)),
            ("ui_select", ui_select(sr)),
            ("ui_back", ui_back(sr)),
            ("ui_toggle", ui_toggle(sr)),
            ("ui_error", ui_error(sr)),
            ("whoosh", whoosh(sr)),
            ("combo", combo(sr)),
            ("overdrive", overdrive(sr)),
            ("fail", fail(sr)),
            ("clear", clear(sr)),
            ("grade", grade(sr)),
            ("start", start(sr)),
        ];
        let dir = std::env::var("TOKI_SFX_OUT").ok();
        for (name, b) in &set {
            assert!(b.samples.iter().all(|v| v.is_finite()), "{name} has NaN");
            let peak = b.samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let rms = (b.samples.iter().map(|v| v * v).sum::<f32>() / b.samples.len() as f32).sqrt();
            println!("{name:<10} {:>5.0} ms  peak {peak:.2}  rms {rms:.3}", b.duration() * 1000.0);
            assert!(peak > 0.3 && peak <= 1.0, "{name} peak {peak}");
            if let Some(d) = &dir {
                write_wav(&format!("{d}/{name}.wav"), b);
            }
        }
    }
}

// ====================================================================== additions

/// SMASH: the recorded racket strike (CC0) trimmed to the hit, layered with a sub thump.
pub fn smash_from_sample(sample: &SoundBuffer, sr: f32) -> SoundBuffer {
    let ch = 2;
    let n = sample.samples.len() / ch;
    let peak = sample.samples.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let onset = (0..n).find(|&i| sample.samples[i * 2].abs() > peak * 0.12).unwrap_or(0);
    let start = onset.saturating_sub((sample.rate as f32 * 0.003) as usize);
    let keep = (sample.rate as f32 * 0.42) as usize;
    let src_sr = sample.rate as f32;
    let mut b = Buf::new(0.45, sr);
    let len = b.len();
    for i in 0..len {
        // Resample (linear) from the clip's rate to the output rate.
        let pos = i as f32 * src_sr / sr;
        let k = pos as usize;
        if k + 1 >= keep || start + k + 1 >= n {
            break;
        }
        let f = pos - k as f32;
        let t = i as f32 / sr;
        let env = (-(t / 0.16)).exp().max(if t < 0.03 { 1.0 } else { 0.0 });
        for c in 0..2 {
            let a = sample.samples[(start + k) * 2 + c];
            let bb = sample.samples[(start + k + 1) * 2 + c];
            let v = (a + (bb - a) * f) / peak * env;
            if c == 0 {
                b.l[i] += v;
            } else {
                b.r[i] += v;
            }
        }
    }
    b.add(0.0, 0.0, &sweep_sine(0.45, sr, 150.0, 48.0, 0.03, 0.12).iter().map(|v| v * 0.55).collect::<Vec<_>>());
    b.finish(0.95, 0.5)
}

/// Overdrive charge-up: soft rising tone + shimmer (kept gentle).
#[allow(dead_code)]
pub fn charge(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.9, sr);
    let n = (0.85 * sr) as usize;
    let mut ph = 0.0f32;
    let s: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let f = 220.0 * 2f32.powf(t / 0.85 * 2.0);
            ph += f / sr;
            let env = (t / 0.7).min(1.0).powf(1.5) * (1.0 - ((t - 0.75) / 0.1).clamp(0.0, 1.0));
            ((ph * TAU).sin() + 0.3 * (ph * TAU * 2.01).sin()) * env * 0.4
        })
        .collect();
    b.add(0.0, 0.0, &s);
    let mut nz = noise(0.85, sr, 51);
    svf(&mut nz, sr, 1, 2.0, |t| 1500.0 * (1.0 + t * 8.0));
    mul_env(&mut nz, sr, |t| (t / 0.8).min(1.0).powf(2.0) * 0.18);
    b.add(0.0, 0.0, &nz);
    b.add(0.78, 0.0, &bell(0.12, sr, 1760.0, 2.0, 1.0, 0.05).iter().map(|v| v * 0.25).collect::<Vec<_>>());
    reverb(&mut b, 0.2, 1.0);
    b.finish(0.7, 0.0)
}

/// Dodging a spike: airy swish with a tiny high glint.
#[allow(dead_code)]
pub fn dodge(sr: f32) -> SoundBuffer {
    let mut b = Buf::new(0.25, sr);
    let mut n = noise(0.22, sr, 61);
    svf(&mut n, sr, 1, 1.8, |t| 2500.0 + 9000.0 * (t / 0.22));
    mul_env(&mut n, sr, |t| (std::f32::consts::PI * (t / 0.2).min(1.0)).sin().max(0.0) * 0.8);
    b.add(0.0, -0.3, &n);
    b.add(0.05, 0.3, &bell(0.15, sr, 3136.0, 1.5, 0.8, 0.04).iter().map(|v| v * 0.2).collect::<Vec<_>>());
    b.finish(0.6, 0.0)
}

/// Soft, loopable backstage pad for the READY card (8 s, seamless).
#[allow(dead_code)]
pub fn ambience(sr: f32) -> SoundBuffer {
    let len = 8.0f32;
    let n = (len * sr) as usize;
    let chord = [130.81f32, 196.0, 261.63, 329.63, 392.0];
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    for (k, f) in chord.iter().enumerate() {
        // Integer cycles per loop keep it seamless.
        let fr = (f * len).round() / len;
        for i in 0..n {
            let t = i as f32 / sr;
            let lfo = 0.6 + 0.4 * (TAU * t / len * (1 + k % 2) as f32).sin();
            let v = (TAU * fr * t).sin() * lfo * 0.16;
            l[i] += v * if k % 2 == 0 { 1.0 } else { 0.6 };
            r[i] += v * if k % 2 == 0 { 0.6 } else { 1.0 };
        }
    }
    let samples = l.iter().zip(r.iter()).flat_map(|(a, b)| [*a, *b]).collect();
    SoundBuffer { samples, rate: sr as u32 }
}

/// A recorded clip prepared for the mixer: resampled to the output rate, leading
/// silence trimmed, peak-normalised, with short fades so it never clicks.
pub fn clip_from_sample(sample: &SoundBuffer, sr: f32, max_secs: f32, peak: f32) -> SoundBuffer {
    let n = sample.samples.len() / 2;
    let pk = sample.samples.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let onset = (0..n).find(|&i| sample.samples[i * 2].abs().max(sample.samples[i * 2 + 1].abs()) > pk * 0.02).unwrap_or(0);
    let start = onset.saturating_sub((sample.rate as f32 * 0.002) as usize);
    let src_sr = sample.rate as f32;
    let avail = (n - start) as f32 / src_sr;
    let secs = avail.min(max_secs);
    let len = (secs * sr) as usize;
    let fade_in = (sr * 0.003) as usize;
    let fade_out = ((sr * secs * 0.18) as usize).max(1);
    let mut out = Vec::with_capacity(len * 2);
    for i in 0..len {
        let pos = i as f32 * src_sr / sr;
        let k = start + pos as usize;
        if k + 1 >= n {
            break;
        }
        let f = pos.fract();
        let mut env = 1.0f32;
        if i < fade_in {
            env = i as f32 / fade_in as f32;
        }
        if i + fade_out > len {
            let r = (len - i) as f32 / fade_out as f32;
            env *= r * r;
        }
        for c in 0..2 {
            let a = sample.samples[k * 2 + c];
            let b = sample.samples[(k + 1) * 2 + c];
            out.push((a + (b - a) * f) / pk * peak * env);
        }
    }
    SoundBuffer { samples: out, rate: sr as u32 }
}

/// Look-ahead peak limiter for a finished clip (interleaved stereo, both channels share the gain):
/// peaks are brought down by `db` decibels, the gain dips 1.5 ms ahead of each peak and recovers
/// with a `release` (s) time constant. With the clip normalised afterwards this makes a spiky
/// recording denser (louder at the same peak) without clipping it.
pub fn limit(samples: &mut [f32], sr: f32, db: f32, release: f32) {
    if db <= 0.0 || samples.len() < 4 {
        return;
    }
    let pk = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let thr = pk * 10f32.powf(-db / 20.0);
    let mut g: Vec<f32> = samples.chunks(2).map(|f| (thr / f[0].abs().max(f[1].abs()).max(1e-9)).min(1.0)).collect();
    let kr = 1.0 - (-1.0 / (release * sr)).exp();
    for i in 1..g.len() {
        g[i] = g[i].min(g[i - 1] + (1.0 - g[i - 1]) * kr);
    }
    let ka = 1.0 - (-1.0 / (0.0015 * sr)).exp();
    for i in (0..g.len() - 1).rev() {
        g[i] = g[i].min(g[i + 1] + (1.0 - g[i + 1]) * ka);
    }
    for (f, g) in samples.chunks_mut(2).zip(g) {
        f[0] *= g;
        f[1] *= g;
    }
}

/// Time (s) of the loudest 20 ms window: lets a whoosh be scheduled so its
/// peak lands exactly on a visual hit.
pub fn peak_time(b: &SoundBuffer) -> f32 {
    let win = (b.rate as f32 * 0.02) as usize * 2;
    let mut best = (0.0f32, 0usize);
    for (i, w) in b.samples.chunks(win.max(2)).enumerate() {
        let e: f32 = w.iter().map(|v| v * v).sum();
        if e > best.0 {
            best = (e, i);
        }
    }
    best.1 as f32 * 0.02
}
