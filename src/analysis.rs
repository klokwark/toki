//! Offline music analysis: onset detection, tempo + beat-phase estimation,
//! loudness/intensity curve, a spectrum for audio-reactive visuals and
//! waveform peaks for the Song Builder.

use crate::audio::SoundBuffer;
use rustfft::{num_complex::Complex, FftPlanner};

pub const BANDS: usize = 32;
pub const PEAK_RATE: f64 = 200.0;
const N: usize = 1024;
const H: usize = 256;

pub struct Analysis {
    pub duration: f64,
    /// Envelope frames per second.
    pub fps: f64,
    /// Time of envelope frame 0.
    pub t0: f64,
    pub onset: Vec<f32>,
    pub low: Vec<f32>,
    pub high: Vec<f32>,
    /// Vocal/synth (250-3000 Hz) onsets.
    pub mid: Vec<f32>,
    /// Melody pitch proxy 0..1 (log mid-band centroid, per-song normalized).
    pub pitch: Vec<f32>,
    /// Mid-band loudness 0..1 (sustained vocals/pads read high with few onsets).
    pub mid_level: Vec<f32>,
    /// Smoothed loudness 0..1 (≈1.2 s window: lags behind section changes).
    pub intensity: Vec<f32>,
    /// Fast loudness 0..1 (≈0.1 s window): where sections really change.
    pub loud: Vec<f32>,
    /// frames * BANDS log magnitudes.
    pub spectrum: Vec<u8>,
    /// Waveform absolute peaks at PEAK_RATE per second.
    pub peaks: Vec<f32>,
    pub bpm: f64,
    /// Time of a downbeat, in [0, bar length).
    pub offset: f64,
    pub bpm_confidence: f32,
}

impl Analysis {
    pub fn empty(duration: f64) -> Analysis {
        Analysis {
            duration,
            fps: 86.0,
            t0: 0.0,
            onset: vec![],
            low: vec![],
            high: vec![],
            mid: vec![],
            pitch: vec![],
            mid_level: vec![],
            intensity: vec![],
            loud: vec![],
            spectrum: vec![],
            peaks: vec![],
            bpm: 120.0,
            offset: 0.0,
            bpm_confidence: 0.0,
        }
    }

    fn fidx(&self, t: f64) -> f64 {
        (t - self.t0) * self.fps
    }

    fn sample(v: &[f32], f: f64) -> f32 {
        if v.is_empty() || f < 0.0 {
            return 0.0;
        }
        let i = f.floor() as usize;
        if i + 1 >= v.len() {
            return *v.last().unwrap_or(&0.0);
        }
        let t = (f - i as f64) as f32;
        v[i] + (v[i + 1] - v[i]) * t
    }

    fn max_in(v: &[f32], a: f64, b: f64) -> f32 {
        if v.is_empty() {
            return 0.0;
        }
        let i0 = a.floor().max(0.0) as usize;
        let i1 = (b.ceil().max(0.0) as usize).min(v.len() - 1);
        let mut m = 0.0f32;
        for x in v.iter().take(i1 + 1).skip(i0) {
            m = m.max(*x);
        }
        m
    }

    pub fn onset_max(&self, t: f64, win: f64) -> f32 {
        Self::max_in(&self.onset, self.fidx(t - win), self.fidx(t + win))
    }
    pub fn low_max(&self, t: f64, win: f64) -> f32 {
        Self::max_in(&self.low, self.fidx(t - win), self.fidx(t + win))
    }
    pub fn high_max(&self, t: f64, win: f64) -> f32 {
        Self::max_in(&self.high, self.fidx(t - win), self.fidx(t + win))
    }
    pub fn mid_max(&self, t: f64, win: f64) -> f32 {
        Self::max_in(&self.mid, self.fidx(t - win), self.fidx(t + win))
    }
    pub fn pitch_at(&self, t: f64) -> f32 {
        Self::sample(&self.pitch, self.fidx(t))
    }
    pub fn mid_level_at(&self, t: f64) -> f32 {
        Self::sample(&self.mid_level, self.fidx(t))
    }
    /// Mean of onset strength over [a, b] (low = few new attacks).
    pub fn onset_mean(&self, a: f64, b: f64) -> f32 {
        let n = 12;
        (0..n).map(|i| Self::sample(&self.onset, self.fidx(a + (b - a) * (i as f64 + 0.5) / n as f64))).sum::<f32>() / n as f32
    }

    pub fn intensity_at(&self, t: f64) -> f32 {
        Self::sample(&self.intensity, self.fidx(t))
    }

    /// Mean intensity over [a, b].
    /// Mean fast loudness over [a, b) (falls back to intensity for old caches).
    pub fn loud_mean(&self, a: f64, b: f64) -> f32 {
        if self.loud.is_empty() {
            return self.intensity_mean(a, b);
        }
        let n = 16;
        (0..n).map(|i| Self::sample(&self.loud, self.fidx(a + (b - a) * (i as f64 + 0.5) / n as f64))).sum::<f32>() / n as f32
    }

    pub fn intensity_mean(&self, a: f64, b: f64) -> f32 {
        let n = 8;
        (0..n).map(|i| self.intensity_at(a + (b - a) * (i as f64 + 0.5) / n as f64)).sum::<f32>() / n as f32
    }

    /// Interpolated spectrum (0..1) at time t.
    pub fn spectrum_at(&self, t: f64, out: &mut [f32; BANDS]) {
        let frames = self.spectrum.len() / BANDS;
        if frames == 0 {
            out.iter_mut().for_each(|v| *v = 0.0);
            return;
        }
        let f = self.fidx(t).max(0.0);
        let i = (f.floor() as usize).min(frames - 1);
        let j = (i + 1).min(frames - 1);
        let k = (f - f.floor()) as f32;
        for b in 0..BANDS {
            let a = self.spectrum[i * BANDS + b] as f32;
            let c = self.spectrum[j * BANDS + b] as f32;
            out[b] = (a + (c - a) * k) / 255.0;
        }
    }

    pub fn peak_range(&self, a: f64, b: f64) -> f32 {
        let i0 = (a * PEAK_RATE).floor().max(0.0) as usize;
        let i1 = ((b * PEAK_RATE).ceil().max(0.0) as usize).min(self.peaks.len());
        let mut m = 0.0f32;
        for p in self.peaks.iter().take(i1).skip(i0) {
            m = m.max(*p);
        }
        m
    }
}

fn percentile(v: &[f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s: Vec<f32> = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let i = ((s.len() - 1) as f32 * p).round() as usize;
    s[i]
}

fn moving_average(v: &[f32], half: usize) -> Vec<f32> {
    let n = v.len();
    let mut prefix = vec![0.0f64; n + 1];
    for i in 0..n {
        prefix[i + 1] = prefix[i] + v[i] as f64;
    }
    (0..n)
        .map(|i| {
            let a = i.saturating_sub(half);
            let b = (i + half + 1).min(n);
            ((prefix[b] - prefix[a]) / (b - a) as f64) as f32
        })
        .collect()
}

/// Adaptive onset normalisation: subtract the local mean, rectify, scale so p97 ~ 1.
fn normalize_onset(v: &[f32], fps: f64) -> Vec<f32> {
    let mean = moving_average(v, (fps * 0.15) as usize);
    let mut out: Vec<f32> = v.iter().zip(mean.iter()).map(|(x, m)| (x - m).max(0.0)).collect();
    let p = percentile(&out, 0.97).max(1e-6);
    for x in out.iter_mut() {
        *x = (*x / p).min(2.0);
    }
    out
}

pub fn analyze(buf: &SoundBuffer, progress: &dyn Fn(f32)) -> Analysis {
    let dec = if buf.rate >= 32000 { 2 } else { 1 };
    let rate = buf.rate as f64 / dec as f64;
    let n_src = buf.frames();
    let duration = buf.duration();

    // Mono, decimated (pairwise average is an adequate anti-alias for onset work).
    let mono: Vec<f32> = (0..n_src / dec)
        .map(|i| {
            let mut s = 0.0;
            for k in 0..dec {
                let j = (i * dec + k) * 2;
                s += buf.samples[j] + buf.samples[j + 1];
            }
            s / (2 * dec) as f32
        })
        .collect();

    let per = (rate / PEAK_RATE).max(1.0) as usize;
    let peaks: Vec<f32> = mono.chunks(per).map(|c| c.iter().fold(0.0f32, |m, x| m.max(x.abs()))).collect();

    if mono.len() < N * 4 {
        let mut a = Analysis::empty(duration);
        a.peaks = peaks;
        return a;
    }

    let fps = rate / H as f64;
    let n_frames = (mono.len() - N) / H + 1;
    // Empirically the flux peak of an onset lands when the onset is ~3/4 into the frame.
    let t0 = (N as f64 * 0.75) / rate;

    let window: Vec<f32> = (0..N)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos())
        .collect();
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N);
    let bins = N / 2;
    let bin_hz = rate / N as f64;
    let hz_bin = |hz: f64| ((hz / bin_hz).round() as usize).clamp(1, bins - 1);
    let (low_a, low_b) = (hz_bin(35.0), hz_bin(170.0));
    let (high_a, high_b) = (hz_bin(3500.0), hz_bin(10500.0f64.min(rate * 0.48)));
    let flux_top = hz_bin(11000.0f64.min(rate * 0.48));
    let (mid_a, mid_b) = (hz_bin(250.0), hz_bin(3000.0));

    // Log-spaced visual bands.
    let mut band_edges = [0usize; BANDS + 1];
    for (b, e) in band_edges.iter_mut().enumerate() {
        let f = 40.0 * (11000.0f64 / 40.0).powf(b as f64 / BANDS as f64);
        *e = hz_bin(f.min(rate * 0.48));
    }
    for b in 1..=BANDS {
        if band_edges[b] <= band_edges[b - 1] {
            band_edges[b] = (band_edges[b - 1] + 1).min(bins - 1);
        }
    }

    let mut flux = Vec::with_capacity(n_frames);
    let mut lowf = Vec::with_capacity(n_frames);
    let mut highf = Vec::with_capacity(n_frames);
    let mut rms = Vec::with_capacity(n_frames);
    let mut midf = Vec::with_capacity(n_frames);
    let mut centroid = Vec::with_capacity(n_frames);
    let mut midlev = Vec::with_capacity(n_frames);
    let mut spectrum = Vec::with_capacity(n_frames * BANDS);
    let mut prev = vec![0.0f32; bins];
    let mut cur = vec![0.0f32; bins];
    let mut cbuf = vec![Complex::new(0.0f32, 0.0); N];
    let norm = 4.0 / N as f32;
    let log_k = 1.0 / (1001.0f32).ln();

    for fi in 0..n_frames {
        let s = fi * H;
        let mut e = 0.0f32;
        for i in 0..N {
            let v = mono[s + i];
            e += v * v;
            cbuf[i] = Complex::new(v * window[i], 0.0);
        }
        rms.push((e / N as f32).sqrt());
        fft.process(&mut cbuf);
        let (mut f_all, mut f_low, mut f_high, mut f_mid) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut c_num, mut c_den) = (0.0f32, 0.0f32);
        for k in 1..bins {
            let m = cbuf[k].norm() * norm;
            let l = (1.0 + 1000.0 * m).ln() * log_k;
            cur[k] = l;
            let d = (l - prev[k]).max(0.0);
            if k <= flux_top {
                f_all += d;
            }
            if k >= low_a && k <= low_b {
                f_low += d;
            }
            if k >= high_a && k <= high_b {
                f_high += d;
            }
            if k >= mid_a && k <= mid_b {
                f_mid += d;
                let w = l * l;
                c_num += w * (k as f32).ln();
                c_den += w;
            }
        }
        midf.push(f_mid);
        centroid.push(if c_den > 1e-6 { c_num / c_den } else { 0.0 });
        midlev.push(c_den);
        flux.push(f_all);
        lowf.push(f_low);
        highf.push(f_high);
        for b in 0..BANDS {
            let (a, z) = (band_edges[b], band_edges[b + 1].max(band_edges[b] + 1));
            let mut m = 0.0f32;
            for c in cur.iter().take(z).skip(a) {
                m = m.max(*c);
            }
            // Tilt so highs are visible too.
            let tilt = 1.0 + b as f32 / BANDS as f32 * 0.6;
            spectrum.push(((m * tilt - 0.05) * 1.25 * 255.0).clamp(0.0, 255.0) as u8);
        }
        std::mem::swap(&mut prev, &mut cur);
        if fi % 600 == 0 {
            progress(0.1 + 0.6 * fi as f32 / n_frames as f32);
        }
    }

    let onset = normalize_onset(&flux, fps);
    let low = normalize_onset(&lowf, fps);
    let high = normalize_onset(&highf, fps);
    let mid = normalize_onset(&midf, fps);
    // Pitch proxy: smoothed log-centroid normalized to the song's own range.
    let csm = moving_average(&centroid, (fps * 0.06) as usize);
    let (plo, phi) = (percentile(&csm, 0.05), percentile(&csm, 0.95));
    let pitch: Vec<f32> = csm.iter().map(|v| ((v - plo) / (phi - plo).max(1e-3)).clamp(0.0, 1.0)).collect();
    let mlsm = moving_average(&midlev, (fps * 0.2) as usize);
    let (llo, lhi) = (percentile(&mlsm, 0.1), percentile(&mlsm, 0.97));
    let mid_level: Vec<f32> = mlsm.iter().map(|v| ((v - llo) / (lhi - llo).max(1e-6)).clamp(0.0, 1.0)).collect();

    // Intensity: dB loudness, smoothed over ~1.2s, normalized p5..p97.
    let db: Vec<f32> = rms.iter().map(|r| 20.0 * (r + 1e-5).log10()).collect();
    let sm = moving_average(&db, (fps * 0.6) as usize);
    let lo = percentile(&sm, 0.05);
    let hi = percentile(&sm, 0.97);
    let intensity: Vec<f32> = sm.iter().map(|v| ((v - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0)).collect();
    let fast = moving_average(&db, (fps * 0.1) as usize);
    let loud: Vec<f32> = fast.iter().map(|v| ((v - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0)).collect();

    progress(0.75);
    // Beats are defined by the kick: weight the low band heavily so the grid
    // locks onto kicks rather than off-beat hi-hats.
    let beat_env: Vec<f32> = low.iter().zip(onset.iter()).map(|(l, o)| l * 1.0 + o * 0.3).collect();
    let (bpm, phase_frames, conf) = estimate_tempo(&beat_env, fps);
    progress(0.9);

    let mut a = Analysis {
        duration,
        fps,
        t0,
        onset,
        low,
        high,
        mid,
        pitch,
        mid_level,
        intensity,
        loud,
        spectrum,
        peaks,
        bpm,
        offset: 0.0,
        bpm_confidence: conf,
    };
    let first_beat = t0 + phase_frames / fps;
    a.offset = pick_downbeat(&a, first_beat, bpm);
    progress(1.0);
    a
}

/// Folded-phase histogram score: how consistently onsets land on one phase of `period`.
fn fold_score(env: &[f32], period: f64, bins: usize) -> (f32, f64) {
    let mut hist = vec![0.0f32; bins];
    let inv = 1.0 / period;
    for (t, &v) in env.iter().enumerate() {
        if v <= 0.0 {
            continue;
        }
        let ph = (t as f64 * inv).fract();
        let b = ((ph * bins as f64) as usize).min(bins - 1);
        hist[b] += v;
    }
    let total: f32 = hist.iter().sum::<f32>().max(1e-6);
    let mut best = 0.0f32;
    let mut best_b = 0usize;
    for b in 0..bins {
        let l = hist[(b + bins - 1) % bins];
        let r = hist[(b + 1) % bins];
        let s = hist[b] + 0.5 * (l + r);
        if s > best {
            best = s;
            best_b = b;
        }
    }
    // Sub-bin refinement (parabolic).
    let l = hist[(best_b + bins - 1) % bins];
    let c = hist[best_b];
    let r = hist[(best_b + 1) % bins];
    let denom = l - 2.0 * c + r;
    let delta = if denom.abs() > 1e-9 { (0.5 * (l - r) / denom).clamp(-0.5, 0.5) } else { 0.0 };
    let phase = ((best_b as f64 + 0.5 + delta as f64) / bins as f64) * period;
    (best / total * bins as f32 / 2.0, phase)
}

fn tempo_prior(bpm: f64) -> f32 {
    let x = (bpm / 128.0).log2() / 0.8;
    (-0.5 * x * x).exp() as f32
}

/// Returns (bpm, phase of beat 0 in frames, confidence).
fn estimate_tempo(env: &[f32], fps: f64) -> (f64, f64, f32) {
    let m = env.len();
    let min_lag = (fps * 60.0 / 200.0).floor() as usize;
    let max_lag = (fps * 60.0 / 65.0).ceil() as usize;
    if m < max_lag * 4 {
        return (120.0, 0.0, 0.0);
    }
    // Autocorrelation.
    let mut ac = vec![0.0f32; max_lag * 2 + 2];
    for (lag, slot) in ac.iter_mut().enumerate().skip(min_lag / 2) {
        if lag >= m {
            break;
        }
        let mut s = 0.0f32;
        for t in 0..m - lag {
            s += env[t] * env[t + lag];
        }
        *slot = s / (m - lag) as f32;
    }
    let mut cands: Vec<(f32, f64)> = Vec::new();
    for lag in min_lag..=max_lag {
        let l2 = (lag * 2).min(ac.len() - 1);
        let s = ac[lag] + 0.5 * ac[l2];
        let local_max = ac[lag] >= ac[lag - 1] && ac[lag] >= ac[lag + 1];
        if local_max {
            cands.push((s, fps * 60.0 / lag as f64));
        }
    }
    cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut tests: Vec<f64> = Vec::new();
    for (_, b) in cands.iter().take(6) {
        for k in [0.5, 1.0, 2.0] {
            let v = b * k;
            if (70.0..=185.0).contains(&v) && !tests.iter().any(|t| (t - v).abs() < 1.5) {
                tests.push(v);
            }
        }
    }
    if tests.is_empty() {
        tests.push(120.0);
    }

    // Refine each candidate with the folded histogram.
    let mut best = (f32::MIN, 120.0f64, 0.0f64, 0.0f32);
    for &b0 in &tests {
        let mut local = (f32::MIN, b0, 0.0f64, 0.0f32);
        let span = b0 * 0.025;
        // Coarse then fine.
        let mut step = 0.05;
        let mut lo = b0 - span;
        let mut hi = b0 + span;
        for _pass in 0..3 {
            let mut b = lo;
            while b <= hi {
                let period = fps * 60.0 / b;
                let (s, ph) = fold_score(env, period, 64);
                if s > local.0 {
                    local = (s, b, ph, s);
                }
                b += step;
            }
            lo = local.1 - step * 2.0;
            hi = local.1 + step * 2.0;
            step /= 5.0;
        }
        let weighted = local.0 * tempo_prior(local.1);
        if std::env::var("TOKI_DEBUG_TEMPO").is_ok() {
            eprintln!("  cand {:>7.2} -> refined {:>7.2}  fold {:>6.2}  prior {:.2}  weighted {:>6.2}", b0, local.1, local.0, tempo_prior(local.1), weighted);
        }
        if weighted > best.0 {
            best = (weighted, local.1, local.2, local.3);
        }
    }
    let mut bpm = best.1;
    // Snap to integer / half-integer BPMs when it costs (almost) nothing.
    // Compare at a coarser phase resolution so tiny drifts don't veto the snap.
    let (ref_score, _) = fold_score(env, fps * 60.0 / bpm, 32);
    for snap in [bpm.round(), (bpm * 2.0).round() / 2.0] {
        if (snap - bpm).abs() < 0.2 {
            let (s, _) = fold_score(env, fps * 60.0 / snap, 32);
            if std::env::var("TOKI_DEBUG_TEMPO").is_ok() {
                eprintln!("  snap {snap:.2}: {s:.3} vs {ref_score:.3}");
            }
            if s >= ref_score * 0.96 {
                bpm = snap;
                break;
            }
        }
    }
    let period = fps * 60.0 / bpm;
    let (score, phase) = fold_score(env, period, 192);
    (bpm, phase, score)
}

/// Choose which of the 4 beats in a bar is the downbeat; returns offset in [0, bar).
fn pick_downbeat(a: &Analysis, first_beat: f64, bpm: f64) -> f64 {
    let beat = 60.0 / bpm;
    let n_beats = ((a.duration - first_beat) / beat).floor().max(0.0) as usize;
    // Sections (drops, drop-outs, builds) change on downbeats: the beat-to-beat
    // loudness jumps (squared, so the big ones dominate) vote for the bar phase.
    // Uses the fast loudness: the smoothed intensity lags and picked a late beat.
    let mut scores = [0.0f32; 4];
    let beat_loud = |i: usize| a.loud_mean(first_beat + i as f64 * beat, first_beat + (i + 1) as f64 * beat);
    let mut prev = beat_loud(0);
    for i in 0..n_beats {
        let t = first_beat + i as f64 * beat;
        let l = beat_loud(i);
        let jump = (l - prev).abs();
        prev = l;
        scores[i % 4] += a.low_max(t, 0.03) * 0.05 + a.high_max(t, 0.03) * 0.03 + jump * jump * 40.0;
    }
    let k = (0..4).max_by(|&x, &y| scores[x].partial_cmp(&scores[y]).unwrap()).unwrap_or(0);
    let bar = beat * 4.0;
    (first_beat + k as f64 * beat).rem_euclid(bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic kick + hat track with known tempo/offset.
    fn synth(bpm: f64, offset: f64, secs: f64) -> SoundBuffer {
        let rate = 44100u32;
        let n = (secs * rate as f64) as usize;
        let mut s = vec![0.0f32; n * 2];
        let beat = 60.0 / bpm;
        let mut t = offset;
        let mut i = 0;
        while t < secs - 0.5 {
            let start = (t * rate as f64) as usize;
            for k in 0..(rate as usize / 5) {
                let tt = k as f32 / rate as f32;
                let f = 50.0 + 120.0 * (-tt * 30.0).exp();
                let v = (tt * f * std::f32::consts::TAU).sin() * (-tt * 12.0).exp() * if i % 4 == 0 { 0.9 } else { 0.7 };
                if start + k < n {
                    s[(start + k) * 2] += v;
                    s[(start + k) * 2 + 1] += v;
                }
            }
            // offbeat hat
            let hs = ((t + beat / 2.0) * rate as f64) as usize;
            let mut seed = 1u32;
            for k in 0..(rate as usize / 30) {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (seed >> 9) as f32 / (1u32 << 23) as f32 - 1.0;
                let v = noise * (-(k as f32 / rate as f32) * 80.0).exp() * 0.25;
                if hs + k < n {
                    s[(hs + k) * 2] += v;
                    s[(hs + k) * 2 + 1] += v;
                }
            }
            t += beat;
            i += 1;
        }
        SoundBuffer { samples: s, rate }
    }

    #[test]
    fn detects_tempo_and_phase() {
        for &(bpm, off) in &[(128.0, 0.37), (174.0, 0.12), (100.0, 0.81), (140.0, 0.05)] {
            let buf = synth(bpm, off, 40.0);
            let a = analyze(&buf, &|_| {});
            let beat = 60.0 / bpm;
            let mut err = ((a.offset - off) / beat).fract();
            if err > 0.5 {
                err -= 1.0;
            }
            if err < -0.5 {
                err += 1.0;
            }
            let err_ms = err * beat * 1000.0;
            println!("bpm {bpm} -> {:.3} conf {:.2}, phase error {:.1} ms", a.bpm, a.bpm_confidence, err_ms);
            assert!((a.bpm - bpm).abs() < 0.2, "bpm {} vs {}", a.bpm, bpm);
            assert!(err_ms.abs() < 12.0, "phase error {err_ms} ms");
        }
    }
}
