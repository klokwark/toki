//! Custom low-latency audio engine on top of cpal.
//!
//! Why custom: a rhythm game needs a sample-accurate music clock. The mixer counts
//! output samples and publishes "position P will be heard at instant T", so the game
//! can interpolate the exact audible song time every frame. It also gives us music
//! effects (low-pass sweep, tape-stop slowdown on fail, looping previews with fades).

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Decoded audio, interleaved stereo f32.
pub struct SoundBuffer {
    pub samples: Vec<f32>,
    pub rate: u32,
}

impl SoundBuffer {
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }
    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.rate as f64
    }
    #[inline]
    fn frame(&self, i: isize) -> (f32, f32) {
        if i < 0 || i as usize >= self.frames() {
            (0.0, 0.0)
        } else {
            let k = i as usize * 2;
            (self.samples[k], self.samples[k + 1])
        }
    }
}

#[derive(Clone, Copy)]
pub struct MusicOpts {
    pub volume: f32,
    pub fade_in: f32,
    /// Loop between (start, end) seconds with soft fades at the seams (song previews).
    pub loop_region: Option<(f64, f64)>,
    pub rate: f64,
    /// The loop region wraps seamlessly as it is (a prepared loop): no fades at the seams.
    pub seamless: bool,
}

impl Default for MusicOpts {
    fn default() -> Self {
        MusicOpts { volume: 1.0, fade_in: 0.0, loop_region: None, rate: 1.0, seamless: false }
    }
}

enum Cmd {
    PlayMusic { buf: Arc<SoundBuffer>, start: f64, opts: MusicOpts, id: u64 },
    StopMusic { fade: f32 },
    Pause(bool),
    Seek(f64),
    Rate { rate: f64, time: f32 },
    Gain { gain: f32, time: f32 },
    Lowpass { hz: f32, time: f32 },
    /// The window went to the background (true) / came back: muffle + duck the music.
    Background(bool),
    /// Silence the whole game (music and effects) while it's in the background, and back.
    BackgroundMute(bool),
    Sfx { buf: Arc<SoundBuffer>, vol: f32, pan: f32, rate: f32 },
    /// Start a sound exactly when the music reaches `at` seconds.
    SfxAt { buf: Arc<SoundBuffer>, vol: f32, pan: f32, at: f64, id: u64 },
    CancelSfx(u64),
    Volumes { master: f32, music: f32, sfx: f32 },
}

#[derive(Clone, Copy, Default)]
pub struct Status {
    pub music_id: u64,
    pub has_music: bool,
    pub playing: bool,
    pub finished: bool,
    /// Song position (seconds) of the sample heard at `stamp`.
    pub pos: f64,
    /// Seconds since engine epoch.
    pub stamp: f64,
    pub rate: f64,
    pub level: f32,
}

/// Video export: nothing plays; music segments and sound effects are logged against a
/// virtual clock (`now`, video seconds) and mixed after rendering (see `render_offline`).
#[derive(Default)]
pub struct Offline {
    pub now: f64,
    pub segments: Vec<Segment>,
    pub sfx: std::cell::RefCell<Vec<(f64, Arc<SoundBuffer>, f32, f32, f32)>>,
    /// Every command the live mixer would have got, at its video time: replayed through the
    /// real mixer after recording (`render_mixer`), so the video has the game's exact audio
    /// (filters, fades, crossfades, scheduled sounds, the limiter).
    cmds: std::cell::RefCell<Vec<(f64, Cmd)>>,
}

pub struct Segment {
    pub t0: f64,
    pub t1: Option<f64>,
    pub buf: Arc<SoundBuffer>,
    pub pos: f64,
    pub volume: f32,
    pub loop_region: Option<(f64, f64)>,
}

impl Offline {
    fn open(&self) -> Option<&Segment> {
        self.segments.last().filter(|s| s.t1.is_none())
    }
    fn close(&mut self) {
        let now = self.now;
        if let Some(s) = self.segments.last_mut() {
            if s.t1.is_none() {
                s.t1 = Some(now);
            }
        }
    }
    fn song_pos(s: &Segment, now: f64) -> f64 {
        let p = s.pos + (now - s.t0);
        match s.loop_region {
            Some((a, b)) if b > a && p >= b => a + (p - a) % (b - a),
            _ => p,
        }
    }
}

/// The recording's audio exactly as the game plays it: the logged commands replayed through
/// the real mixer at their video times (64-frame steps, 1.3 ms at 48 kHz). `music` and `sfx`
/// set the bus volumes (master 1).
pub fn render_mixer(off: &Offline, end: f64, rate: u32, music: f32, sfx: f32) -> Vec<f32> {
    let (_tx, rx) = channel();
    let mut m = Mixer::new(rx, Arc::new(Mutex::new(Status::default())), Instant::now(), rate);
    m.handle(Cmd::Volumes { master: 1.0, music, sfx });
    let cmds = std::mem::take(&mut *off.cmds.borrow_mut());
    let n = (end * rate as f64) as usize;
    let mut out = vec![0.0f32; n * 2];
    let mut cmds = cmds.into_iter().peekable();
    let mut f = 0;
    while f < n {
        let t = f as f64 / rate as f64;
        while cmds.peek().is_some_and(|(at, _)| *at <= t) {
            m.handle(cmds.next().unwrap().1);
        }
        let len = 64.min(n - f);
        m.render(&mut out[f * 2..(f + len) * 2], 0.0);
        f += len;
    }
    out
}

/// Mix an offline timeline to interleaved stereo at `rate` (soft-limited).
pub fn render_offline(off: &Offline, end: f64, rate: u32, music_gain: f32, sfx_gain: f32) -> Vec<f32> {
    let n = (end * rate as f64) as usize;
    let mut out = vec![0.0f32; n * 2];
    let sample = |b: &SoundBuffer, t: f64, ch: usize| -> f32 {
        let x = t * b.rate as f64;
        let i = x.floor();
        if i < 0.0 {
            return 0.0;
        }
        let i = i as usize;
        let f = (x - i as f64) as f32;
        let a = b.samples.get(i * 2 + ch).copied().unwrap_or(0.0);
        let c = b.samples.get(i * 2 + 2 + ch).copied().unwrap_or(0.0);
        a + (c - a) * f
    };
    for s in &off.segments {
        let i0 = ((s.t0 * rate as f64) as usize).min(n);
        let i1 = ((s.t1.unwrap_or(end) * rate as f64) as usize).min(n);
        for i in i0..i1 {
            let now = i as f64 / rate as f64;
            let p = Offline::song_pos(s, now);
            if p < 0.0 || p >= s.buf.duration() {
                continue;
            }
            for ch in 0..2 {
                out[i * 2 + ch] += sample(&s.buf, p, ch) * s.volume * music_gain;
            }
        }
    }
    for (t, b, vol, pan, r) in off.sfx.borrow().iter() {
        let i0 = (*t * rate as f64) as usize;
        let len = (b.duration() / (*r as f64).max(0.05) * rate as f64) as usize;
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        let (gl, gr) = (a.cos() * 1.414, a.sin() * 1.414);
        for k in 0..len {
            let i = i0 + k;
            if i >= n {
                break;
            }
            let st = k as f64 / rate as f64 * *r as f64;
            out[i * 2] += sample(b, st, 0) * vol * gl * sfx_gain;
            out[i * 2 + 1] += sample(b, st, 1) * vol * gr * sfx_gain;
        }
    }
    // The same master limiter as live play (no saturation on loud moments); it runs a few
    // frames late, so feed it that much silence at the end and drop its first frames.
    let mut lim = BusLimiter::new(rate as f64);
    let d = lim.delay;
    let mut mixed = Vec::with_capacity(out.len());
    for f in 0..n + d {
        let (l, r) = if f < n { (out[f * 2], out[f * 2 + 1]) } else { (0.0, 0.0) };
        let (l, r) = lim.process(l, r);
        if f >= d {
            mixed.push(l);
            mixed.push(r);
        }
    }
    mixed
}

pub struct Audio {
    /// Video export timeline (when set, nothing reaches the sound device).
    pub offline: Option<Offline>,
    tx: Option<Sender<Cmd>>,
    status: Arc<Mutex<Status>>,
    epoch: Instant,
    _stream: Option<cpal::Stream>,
    /// The mixer the stream's callback runs, kept here so the output can move to another
    /// device without losing what plays.
    mixer: Option<Arc<Mutex<Mixer>>>,
    pub out_rate: u32,
    pub available: bool,
    /// The output device in use, by name ("" = the system's default).
    pub device: String,
    next_id: u64,
    pending_id: u64,
    // Fallback clock when no audio device exists.
    fake: FakeClock,
}

#[derive(Default)]
struct FakeClock {
    active: bool,
    start_pos: f64,
    started: Option<Instant>,
    paused_at: Option<f64>,
    rate: f64,
    len: f64,
}

impl Audio {
    pub fn new() -> Audio {
        Audio::with_device("")
    }

    /// Open `device` (a name from `output_devices`; "" or a device that's gone = the system's
    /// default).
    pub fn with_device(device: &str) -> Audio {
        let epoch = Instant::now();
        let status = Arc::new(Mutex::new(Status { rate: 1.0, ..Default::default() }));
        match start_stream(epoch, status.clone(), device) {
            Ok((stream, tx, rate, mixer, used)) => Audio {
                tx: Some(tx),
                status,
                epoch,
                _stream: Some(stream),
                mixer: Some(mixer),
                out_rate: rate,
                available: true,
                device: used,
                next_id: 1,
                pending_id: 0,
                fake: FakeClock::default(),
                offline: None,
            },
            Err(e) => {
                elog!("[audio] no output device, running silent: {e}");
                Audio {
                    tx: None,
                    status,
                    epoch,
                    _stream: None,
                    mixer: None,
                    out_rate: 44100,
                    available: false,
                    device: String::new(),
                    next_id: 1,
                    pending_id: 0,
                    fake: FakeClock::default(),
                    offline: None,
                }
            }
        }
    }

    /// Move the output to `device` ("" = the system's default) right away: the stream on the
    /// old device stops and one on the new device starts with the same mixer, so the music,
    /// the volumes and the clock carry on. On an error the old device opens again.
    pub fn set_device(&mut self, device: &str) -> Result<(), String> {
        if self.offline.is_some() {
            self.device = device.to_string();
            return Ok(());
        }
        let Some(mixer) = self.mixer.clone() else {
            // There was no sound at start: try from scratch (nothing plays yet, so nothing is lost).
            let mut a = Audio::with_device(device);
            if !a.available {
                return Err("no output device".into());
            }
            self.tx = a.tx.take();
            self._stream = a._stream.take();
            self.mixer = a.mixer.take();
            self.status = a.status.clone();
            self.epoch = a.epoch;
            self.out_rate = a.out_rate;
            self.device = a.device.clone();
            self.available = true;
            return Ok(());
        };
        let dev = find_device(device).ok_or_else(|| format!("{device}: not found"))?;
        // The old stream stops first: two callbacks must never run the mixer at once.
        self._stream = None;
        match open_stream(&dev, mixer.clone()) {
            Ok((stream, rate)) => {
                self._stream = Some(stream);
                self.out_rate = rate;
                self.device = device.to_string();
                elog!("[audio] output now on {}", if device.is_empty() { "the system default" } else { device });
                Ok(())
            }
            Err(e) => {
                elog!("[audio] couldn't open {device}: {e}");
                let back = find_device(&self.device).or_else(|| find_device(""));
                match back.and_then(|d| open_stream(&d, mixer).ok()) {
                    Some((stream, rate)) => {
                        self._stream = Some(stream);
                        self.out_rate = rate;
                    }
                    None => self.available = false,
                }
                Err(e)
            }
        }
    }

    fn send(&self, c: Cmd) {
        if let Some(off) = &self.offline {
            off.cmds.borrow_mut().push((off.now, c));
            return;
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(c);
        }
    }

    pub fn play_music(&mut self, buf: Arc<SoundBuffer>, start: f64, opts: MusicOpts) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.pending_id = id;
        if let Some(off) = &mut self.offline {
            off.close();
            off.segments.push(Segment { t0: off.now, t1: None, buf: buf.clone(), pos: start, volume: opts.volume, loop_region: opts.loop_region });
            off.cmds.borrow_mut().push((off.now, Cmd::PlayMusic { buf, start, opts, id }));
            return id;
        }
        self.fake = FakeClock {
            active: true,
            start_pos: start,
            started: Some(Instant::now()),
            paused_at: None,
            rate: opts.rate,
            len: buf.duration(),
        };
        self.send(Cmd::PlayMusic { buf, start, opts, id });
        id
    }

    pub fn stop_music(&mut self, fade: f32) {
        if let Some(off) = &mut self.offline {
            off.close();
            off.cmds.borrow_mut().push((off.now, Cmd::StopMusic { fade }));
            return;
        }
        self.pending_id = 0;
        self.fake.active = false;
        self.send(Cmd::StopMusic { fade });
    }

    pub fn pause_music(&mut self, paused: bool) {
        if paused {
            if self.fake.paused_at.is_none() {
                self.fake.paused_at = Some(self.fake_time());
            }
        } else if let Some(p) = self.fake.paused_at.take() {
            self.fake.start_pos = p;
            self.fake.started = Some(Instant::now());
        }
        self.send(Cmd::Pause(paused));
    }

    pub fn seek_music(&mut self, t: f64) {
        self.fake.start_pos = t;
        self.fake.started = Some(Instant::now());
        if self.fake.paused_at.is_some() {
            self.fake.paused_at = Some(t);
        }
        self.send(Cmd::Seek(t));
    }

    pub fn set_music_rate(&mut self, rate: f64, time: f32) {
        let now = self.fake_time();
        self.fake.start_pos = now;
        self.fake.started = Some(Instant::now());
        self.fake.rate = rate;
        self.send(Cmd::Rate { rate, time });
    }

    pub fn set_music_gain(&mut self, gain: f32, time: f32) {
        self.send(Cmd::Gain { gain, time });
    }

    /// Low-pass filter on the music bus. 20000+ Hz = bypass.
    pub fn set_lowpass(&mut self, hz: f32, time: f32) {
        self.send(Cmd::Lowpass { hz, time });
    }

    /// The window is in the background: music fades to muffled and quieter (and back).
    /// Separate from `set_lowpass`, so scenes keep their own filter.
    pub fn set_background(&mut self, on: bool) {
        self.send(Cmd::Background(on));
    }

    /// The window has been in the background a while (or the player wants silence there):
    /// everything fades out, and back in when the window returns.
    pub fn set_background_mute(&mut self, on: bool) {
        self.send(Cmd::BackgroundMute(on));
    }

    pub fn play_sfx(&self, buf: &Arc<SoundBuffer>, vol: f32, pan: f32, rate: f32) {
        if let Some(off) = &self.offline {
            off.sfx.borrow_mut().push((off.now, buf.clone(), vol, pan, rate));
            off.cmds.borrow_mut().push((off.now, Cmd::Sfx { buf: buf.clone(), vol, pan, rate }));
            return;
        }
        self.send(Cmd::Sfx { buf: buf.clone(), vol, pan, rate });
    }

    /// Sample-accurate sound at a music position (rhythm hit sounds).
    pub fn play_sfx_at(&mut self, buf: &Arc<SoundBuffer>, vol: f32, pan: f32, at: f64) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        if let Some(off) = &self.offline {
            off.cmds.borrow_mut().push((off.now, Cmd::SfxAt { buf: buf.clone(), vol, pan, at, id }));
            return id;
        }
        if !self.available {
            return id;
        }
        self.send(Cmd::SfxAt { buf: buf.clone(), vol, pan, at, id });
        id
    }

    pub fn cancel_sfx(&self, id: u64) {
        self.send(Cmd::CancelSfx(id));
    }

    /// Slider positions (0..1) in; the gains follow the fader curve (`fader`).
    pub fn set_volumes(&self, master: f32, music: f32, sfx: f32) {
        self.send(Cmd::Volumes { master: fader(master), music: fader(music), sfx: fader(sfx) });
    }

    fn fake_time(&self) -> f64 {
        if let Some(p) = self.fake.paused_at {
            return p;
        }
        match self.fake.started {
            Some(s) => self.fake.start_pos + s.elapsed().as_secs_f64() * self.fake.rate,
            None => self.fake.start_pos,
        }
    }

    pub fn status(&self) -> Status {
        if let Some(off) = &self.offline {
            let open = off.open();
            let pos = open.map(|s| Offline::song_pos(s, off.now)).unwrap_or(0.0);
            let finished = open.map(|s| s.loop_region.is_none() && pos >= s.buf.duration()).unwrap_or(false);
            return Status { music_id: self.pending_id, has_music: open.is_some(), playing: open.is_some() && !finished, finished, pos, stamp: 0.0, rate: 1.0, level: 0.0 };
        }
        if !self.available {
            let t = self.fake_time();
            return Status {
                music_id: self.pending_id,
                has_music: self.fake.active,
                playing: self.fake.active && self.fake.paused_at.is_none() && t < self.fake.len,
                finished: self.fake.active && t >= self.fake.len,
                pos: t,
                stamp: self.epoch.elapsed().as_secs_f64(),
                rate: self.fake.rate,
                level: 0.0,
            };
        }
        *self.status.lock().unwrap()
    }

    /// Interpolated audible position of the current music, or None if the most
    /// recently requested music has not started in the mixer yet.
    pub fn music_time(&self) -> Option<f64> {
        if let Some(off) = &self.offline {
            return off.open().map(|s| Offline::song_pos(s, off.now));
        }
        if !self.available {
            return if self.fake.active { Some(self.fake_time()) } else { None };
        }
        let s = self.status();
        if s.music_id != self.pending_id || !s.has_music {
            return None;
        }
        if s.playing {
            let now = self.epoch.elapsed().as_secs_f64();
            Some(s.pos + (now - s.stamp) * s.rate)
        } else {
            Some(s.pos)
        }
    }

    pub fn music_finished(&self) -> bool {
        if let Some(off) = &self.offline {
            return off.open().map(|s| s.loop_region.is_none() && Offline::song_pos(s, off.now) >= s.buf.duration()).unwrap_or(false);
        }
        let s = self.status();
        s.music_id == self.pending_id && s.finished
    }
}

// ====================================================================== mixer

struct MusicVoice {
    buf: Arc<SoundBuffer>,
    pos: f64, // source frames
    rate: f64,
    rate_target: f64,
    rate_step: f64,
    gain: f32,
    gain_target: f32,
    gain_step: f32,
    stop_when_silent: bool,
    loop_region: Option<(f64, f64)>,
    seamless: bool,
    id: u64,
    finished: bool,
}

struct SfxVoice {
    buf: Arc<SoundBuffer>,
    pos: f64,
    step: f64,
    gl: f32,
    gr: f32,
}

struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z: [[f32; 2]; 2],
}

impl Biquad {
    fn new() -> Self {
        Biquad { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z: [[0.0; 2]; 2] }
    }
    fn set_lowpass(&mut self, fc: f32, sr: f32, q: f32) {
        let w0 = 2.0 * std::f32::consts::PI * (fc / sr).min(0.49);
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 - c) / 2.0) / a0;
        self.b1 = (1.0 - c) / a0;
        self.b2 = ((1.0 - c) / 2.0) / a0;
        self.a1 = (-2.0 * c) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }
    #[inline]
    fn process(&mut self, ch: usize, x: f32) -> f32 {
        // Transposed direct form II
        let z = &mut self.z[ch];
        let y = self.b0 * x + z[0];
        z[0] = self.b1 * x - self.a1 * y + z[1];
        z[1] = self.b2 * x - self.a2 * y;
        y
    }
}

struct Mixer {
    rx: Receiver<Cmd>,
    status: Arc<Mutex<Status>>,
    epoch: Instant,
    out_rate: f64,
    music: Option<MusicVoice>,
    fading_out: Vec<MusicVoice>,
    paused: bool,
    sfx: Vec<SfxVoice>,
    scheduled: Vec<(u64, Arc<SoundBuffer>, f32, f32, f64)>,
    master: f32,
    music_vol: f32,
    sfx_vol: f32,
    lp: Biquad,
    lp_hz: f32,
    lp_target: f32,
    lp_step: f32,
    /// Background filter, independent of the scenes' `lp_*`: the lower cutoff wins.
    bg_hz: f32,
    bg_target: f32,
    bg_step: f32,
    bg_gain: f32,
    bg_gain_target: f32,
    bg_gain_step: f32,
    /// Background mute on the whole mix (music + effects), ramped like `bg_gain`.
    mute_gain: f32,
    mute_target: f32,
    mute_step: f32,
    /// Cutoff the biquad is set to right now (min of the two filters).
    lp_eff: f32,
    level: f32,
    limiter: BusLimiter,
}

/// Master bus limiter: music + effects never clip or crunch. A hit on top of a loud song used
/// to go through a per-sample saturator, which distorted every attack; now the whole mix dips
/// smoothly for a moment instead. It looks `delay` frames ahead (the output is that much later,
/// 1.5 ms), so the gain is already down when a peak arrives, then recovers over ~120 ms.
struct BusLimiter {
    delay: usize,
    /// Delayed output frames (ring of `delay`).
    frames: Vec<(f32, f32)>,
    /// Gain each input frame needs (ring of `delay` + 1: the look-ahead window).
    need: Vec<f32>,
    /// Released gain over the last `delay` frames (boxcar ring) and their sum.
    gains: Vec<f32>,
    sum: f32,
    n: usize,
    g: f32,
    release: f32,
    thr: f32,
}

impl BusLimiter {
    fn new(sr: f64) -> BusLimiter {
        let delay = ((sr * 0.0015) as usize).max(8);
        BusLimiter {
            delay,
            frames: vec![(0.0, 0.0); delay],
            need: vec![1.0; delay + 1],
            gains: vec![1.0; delay],
            sum: delay as f32,
            n: 0,
            g: 1.0,
            release: 1.0 - (-1.0 / (0.12 * sr as f32)).exp(),
            thr: 0.93,
        }
    }

    /// Seconds the output runs behind the input.
    fn latency(&self, sr: f64) -> f64 {
        self.delay as f64 / sr
    }

    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let p = l.abs().max(r.abs());
        let w = self.need.len();
        self.need[self.n % w] = if p > self.thr { self.thr / p } else { 1.0 };
        // Every frame still in the delay line (and this one) must get through under the
        // threshold: the lowest gain any of them needs, released slowly once they've passed.
        let wmin = self.need.iter().fold(1.0f32, |m, v| m.min(*v));
        self.g = if wmin < self.g { wmin } else { self.g + (wmin - self.g) * self.release };
        // Averaging the last `delay` gains turns the step into a ramp that still reaches the
        // needed gain by the time the peak comes out.
        let k = self.n % self.delay;
        self.sum += self.g - self.gains[k];
        self.gains[k] = self.g;
        let gain = (self.sum / self.delay as f32).min(1.0);
        let (dl, dr) = self.frames[k];
        self.frames[k] = (l, r);
        self.n = self.n.wrapping_add(1);
        if self.n % (1 << 20) == 0 {
            // Re-sum now and then: the running sum must not drift.
            self.sum = self.gains.iter().sum();
        }
        (soft_clip(dl * gain), soft_clip(dr * gain))
    }
}

/// Background: music muffled to this cutoff and ducked to this gain, over these times.
const BG_HZ: f32 = 420.0;
const BG_GAIN: f32 = 0.6;
const BG_FADE_OUT: f32 = 0.6;
const BG_FADE_IN: f32 = 0.35;
/// Background mute: a slow fade, so it doesn't sound like the game crashed.
const MUTE_FADE_OUT: f32 = 1.5;

/// One 64-frame step of a log-frequency ramp towards `target`.
fn ramp_log(cur: f32, target: f32, step: f32) -> f32 {
    let next = (cur.ln() + step).exp();
    if step == 0.0 || (step > 0.0 && next >= target) || (step < 0.0 && next <= target) {
        target
    } else {
        next
    }
}

#[inline]
fn hermite(xm1: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c = (x1 - xm1) * 0.5;
    let v = x0 - x1;
    let w = c + v;
    let a = w + v + (x2 - x0) * 0.5;
    let b = w + a;
    (((a * t) - b) * t + c) * t + x0
}

impl MusicVoice {
    /// Render one frame, advancing position. Returns None when the voice ended.
    #[inline]
    fn next(&mut self, step_base: f64) -> Option<(f32, f32)> {
        let n = self.buf.frames() as f64;
        if let Some((ls, le)) = self.loop_region {
            if self.pos >= le {
                // Keep the fractional position: a prepared loop wraps sample-exactly.
                self.pos = if self.seamless && le > ls { ls + (self.pos - le) % (le - ls) } else { ls };
            }
        }
        if self.pos >= n {
            self.finished = true;
            return None;
        }
        let i = self.pos.floor() as isize;
        let t = (self.pos - i as f64) as f32;
        // Seamless loops interpolate across the wrap (the frames after the end are its start).
        let wrap = match (self.loop_region, self.seamless) {
            (Some((ls, le)), true) if le > ls => Some((ls as isize, le as isize)),
            _ => None,
        };
        let at = |k: isize| match wrap {
            Some((ls, le)) if k >= le => k - (le - ls),
            Some((ls, le)) if k < ls => k + (le - ls),
            _ => k,
        };
        let (lm, rm) = self.buf.frame(at(i - 1));
        let (l0, r0) = self.buf.frame(at(i));
        let (l1, r1) = self.buf.frame(at(i + 1));
        let (l2, r2) = self.buf.frame(at(i + 2));
        let mut l = hermite(lm, l0, l1, l2, t);
        let mut r = hermite(rm, r0, r1, r2, t);

        // Loop seam fades (not for prepared seamless loops).
        if let (Some((ls, le)), false) = (self.loop_region, self.seamless) {
            let sr = self.buf.rate as f64;
            let to_end = ((le - self.pos) / sr) as f32;
            let since = ((self.pos - ls) / sr) as f32;
            let env = (to_end / 1.2).clamp(0.0, 1.0).min((since / 0.6).clamp(0.0, 1.0));
            let env = env * env * (3.0 - 2.0 * env);
            l *= env;
            r *= env;
        }

        // Smooth parameter ramps.
        if self.rate != self.rate_target {
            self.rate += self.rate_step;
            if (self.rate_step > 0.0 && self.rate >= self.rate_target)
                || (self.rate_step < 0.0 && self.rate <= self.rate_target)
                || self.rate_step == 0.0
            {
                self.rate = self.rate_target;
            }
        }
        if self.gain != self.gain_target {
            self.gain += self.gain_step;
            if (self.gain_step > 0.0 && self.gain >= self.gain_target)
                || (self.gain_step < 0.0 && self.gain <= self.gain_target)
                || self.gain_step == 0.0
            {
                self.gain = self.gain_target;
            }
        }
        if self.stop_when_silent && self.gain <= 0.0001 {
            return None;
        }
        self.pos += step_base * self.rate;
        Some((l * self.gain, r * self.gain))
    }
}

impl Mixer {
    fn handle(&mut self, cmd: Cmd) {
        let sr = self.out_rate;
        match cmd {
            Cmd::PlayMusic { buf, start, opts, id } => {
                if let Some(mut old) = self.music.take() {
                    old.gain_target = 0.0;
                    old.gain_step = -(old.gain.max(0.001)) / (0.25 * sr as f32);
                    old.stop_when_silent = true;
                    self.fading_out.push(old);
                }
                let src = buf.rate as f64;
                let fade = opts.fade_in.max(0.0);
                let (gain, step) = if fade > 0.0 {
                    (0.0, opts.volume / (fade * sr as f32))
                } else {
                    (opts.volume, 0.0)
                };
                self.music = Some(MusicVoice {
                    pos: start.max(0.0) * src,
                    rate: opts.rate,
                    rate_target: opts.rate,
                    rate_step: 0.0,
                    gain,
                    gain_target: opts.volume,
                    gain_step: step,
                    stop_when_silent: false,
                    loop_region: opts.loop_region.map(|(a, b)| (a * src, b * src)),
                    seamless: opts.seamless,
                    id,
                    finished: false,
                    buf,
                });
                self.paused = false;
            }
            Cmd::StopMusic { fade } => {
                if let Some(mut old) = self.music.take() {
                    // Paused music is silent: it goes now (a fade would play it again).
                    if fade <= 0.0 || self.paused {
                        self.paused = false;
                        return;
                    }
                    old.gain_target = 0.0;
                    old.gain_step = -(old.gain.max(0.001)) / (fade * sr as f32);
                    old.stop_when_silent = true;
                    self.fading_out.push(old);
                }
            }
            Cmd::Pause(p) => self.paused = p,
            Cmd::Seek(t) => {
                if let Some(m) = &mut self.music {
                    m.pos = t.max(0.0) * m.buf.rate as f64;
                    m.finished = false;
                }
            }
            Cmd::Rate { rate, time } => {
                if let Some(m) = &mut self.music {
                    m.rate_target = rate;
                    if time <= 0.0 {
                        m.rate = rate;
                        m.rate_step = 0.0;
                    } else {
                        m.rate_step = (rate - m.rate) / (time as f64 * sr);
                    }
                }
            }
            Cmd::Gain { gain, time } => {
                if let Some(m) = &mut self.music {
                    m.gain_target = gain;
                    if time <= 0.0 {
                        m.gain = gain;
                        m.gain_step = 0.0;
                    } else {
                        m.gain_step = (gain - m.gain) / (time * sr as f32);
                    }
                }
            }
            Cmd::Lowpass { hz, time } => {
                self.lp_target = hz.clamp(60.0, 22000.0);
                if time <= 0.0 {
                    self.lp_hz = self.lp_target;
                    self.lp_step = 0.0;
                } else {
                    // Ramp in log-frequency space, per 64-frame block.
                    let blocks = (time * sr as f32 / 64.0).max(1.0);
                    self.lp_step = (self.lp_target.ln() - self.lp_hz.ln()) / blocks;
                }
            }
            Cmd::Background(on) => {
                let (hz, gain, time) = if on { (BG_HZ, BG_GAIN, BG_FADE_OUT) } else { (22000.0, 1.0, BG_FADE_IN) };
                let blocks = (time * sr as f32 / 64.0).max(1.0);
                self.bg_target = hz;
                self.bg_step = (hz.ln() - self.bg_hz.ln()) / blocks;
                self.bg_gain_target = gain;
                self.bg_gain_step = (gain - self.bg_gain) / blocks;
            }
            Cmd::BackgroundMute(on) => {
                let (gain, time) = if on { (0.0, MUTE_FADE_OUT) } else { (1.0, BG_FADE_IN) };
                let blocks = (time * sr as f32 / 64.0).max(1.0);
                self.mute_target = gain;
                self.mute_step = (gain - self.mute_gain) / blocks;
            }
            Cmd::Sfx { buf, vol, pan, rate } => {
                if self.sfx.len() >= 48 {
                    self.sfx.remove(0);
                }
                let pan = pan.clamp(-1.0, 1.0);
                let a = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
                let step = buf.rate as f64 / sr * rate as f64;
                self.sfx.push(SfxVoice { buf, pos: 0.0, step, gl: vol * a.cos() * 1.41, gr: vol * a.sin() * 1.41 });
            }
            Cmd::SfxAt { buf, vol, pan, at, id } => {
                if self.scheduled.len() < 32 {
                    self.scheduled.push((id, buf, vol, pan, at));
                }
            }
            Cmd::CancelSfx(id) => self.scheduled.retain(|s| s.0 != id),
            Cmd::Volumes { master, music, sfx } => {
                self.master = master;
                self.music_vol = music;
                self.sfx_vol = sfx;
            }
        }
    }

    fn render(&mut self, out: &mut [f32], latency: f64) {
        while let Ok(cmd) = self.rx.try_recv() {
            self.handle(cmd);
        }
        let frames = out.len() / 2;
        let sr = self.out_rate;

        // Record the clock *before* rendering: first sample of this block is heard at now+latency.
        let block_pos = self.music.as_ref().map(|m| m.pos / m.buf.rate as f64);
        let stamp = self.epoch.elapsed().as_secs_f64() + latency + self.limiter.latency(sr);

        let mut sum_sq = 0.0f32;
        for f in 0..frames {
            if f % 64 == 0 {
                if self.lp_hz != self.lp_target {
                    self.lp_hz = ramp_log(self.lp_hz, self.lp_target, self.lp_step);
                }
                if self.bg_hz != self.bg_target {
                    self.bg_hz = ramp_log(self.bg_hz, self.bg_target, self.bg_step);
                }
                if self.mute_gain != self.mute_target {
                    let next = self.mute_gain + self.mute_step;
                    let done = self.mute_step == 0.0 || (self.mute_step > 0.0 && next >= self.mute_target) || (self.mute_step < 0.0 && next <= self.mute_target);
                    self.mute_gain = if done { self.mute_target } else { next };
                }
                if self.bg_gain != self.bg_gain_target {
                    let next = self.bg_gain + self.bg_gain_step;
                    let done = self.bg_gain_step == 0.0 || (self.bg_gain_step > 0.0 && next >= self.bg_gain_target) || (self.bg_gain_step < 0.0 && next <= self.bg_gain_target);
                    self.bg_gain = if done { self.bg_gain_target } else { next };
                }
                let eff = self.lp_hz.min(self.bg_hz);
                if eff != self.lp_eff {
                    self.lp_eff = eff;
                    self.lp.set_lowpass(eff, sr as f32, 0.9);
                }
            }

            // Fire scheduled sounds exactly at their music position.
            if !self.scheduled.is_empty() {
                let now = self.music.as_ref().filter(|_| !self.paused).map(|m| m.pos / m.buf.rate as f64);
                if let Some(now) = now {
                    let mut k = 0;
                    while k < self.scheduled.len() {
                        if now >= self.scheduled[k].4 {
                            let (_, buf, vol, pan, at) = self.scheduled.swap_remove(k);
                            if now - at < 0.1 {
                                self.handle(Cmd::Sfx { buf, vol, pan, rate: 1.0 });
                            }
                        } else {
                            k += 1;
                        }
                    }
                } else if self.music.is_none() {
                    self.scheduled.clear();
                }
            }
            let mut ml = 0.0f32;
            let mut mr = 0.0f32;
            if !self.paused {
                if let Some(m) = &mut self.music {
                    let step = m.buf.rate as f64 / sr;
                    if let Some((l, r)) = m.next(step) {
                        ml += l;
                        mr += r;
                    }
                }
            }
            let mut i = 0;
            while i < self.fading_out.len() {
                let v = &mut self.fading_out[i];
                let step = v.buf.rate as f64 / sr;
                match v.next(step) {
                    Some((l, r)) => {
                        ml += l;
                        mr += r;
                        i += 1;
                    }
                    None => {
                        self.fading_out.swap_remove(i);
                    }
                }
            }
            if self.lp_eff < 19500.0 {
                ml = self.lp.process(0, ml);
                mr = self.lp.process(1, mr);
            }
            ml *= self.music_vol * self.bg_gain;
            mr *= self.music_vol * self.bg_gain;

            let mut sl = 0.0f32;
            let mut sr_ = 0.0f32;
            let mut k = 0;
            while k < self.sfx.len() {
                let v = &mut self.sfx[k];
                let i0 = v.pos.floor() as isize;
                if i0 as usize >= v.buf.frames() {
                    self.sfx.swap_remove(k);
                    continue;
                }
                let t = (v.pos - i0 as f64) as f32;
                let (a0, b0) = v.buf.frame(i0);
                let (a1, b1) = v.buf.frame(i0 + 1);
                sl += (a0 + (a1 - a0) * t) * v.gl;
                sr_ += (b0 + (b1 - b0) * t) * v.gr;
                v.pos += v.step;
                k += 1;
            }
            sl *= self.sfx_vol;
            sr_ *= self.sfx_vol;

            let g = self.master * self.mute_gain;
            let (l, r) = self.limiter.process((ml + sl) * g, (mr + sr_) * g);
            out[f * 2] = l;
            out[f * 2 + 1] = r;
            sum_sq += l * l + r * r;
        }
        let rms = (sum_sq / (frames.max(1) * 2) as f32).sqrt();
        self.level = self.level * 0.6 + rms * 0.4;

        if let Ok(mut s) = self.status.try_lock() {
            match &self.music {
                Some(m) => {
                    s.music_id = m.id;
                    s.has_music = true;
                    s.playing = !self.paused && !m.finished;
                    s.finished = m.finished;
                    s.pos = block_pos.unwrap_or(0.0);
                    s.stamp = stamp;
                    s.rate = m.rate;
                }
                None => {
                    s.has_music = false;
                    s.playing = false;
                    s.music_id = 0;
                }
            }
            s.level = self.level;
        }
    }
}

#[inline]
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a < 0.85 {
        x
    } else {
        let over = a - 0.85;
        x.signum() * (0.85 + 0.15 * (over / 0.15).tanh())
    }
}

/// The output devices by name, without the system's default (ALSA's "default" is that same
/// thing). Can take a moment (ALSA opens each one): `device_list` runs it off the main thread.
/// QA: `TOKI_QA_AUDIO_DEVICES="Speakers|Headphones"` lists made-up devices instead.
pub fn output_devices() -> Vec<String> {
    if let Ok(v) = std::env::var("TOKI_QA_AUDIO_DEVICES") {
        return v.split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    let mut out: Vec<String> = Vec::new();
    if let Ok(devs) = cpal::default_host().output_devices() {
        for d in devs {
            if let Ok(n) = d.name() {
                if n != "default" && !out.contains(&n) {
                    out.push(n);
                }
            }
        }
    }
    out
}

/// The name of the system's default output device right now.
pub fn default_device_name() -> Option<String> {
    if let Ok(v) = std::env::var("TOKI_QA_AUDIO_DEVICES") {
        return v.split('|').next().map(|s| s.trim().to_string());
    }
    cpal::default_host().default_output_device().and_then(|d| d.name().ok()).filter(|n| n != "default")
}

/// The device called `name` ("" = the default).
fn find_device(name: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if name.is_empty() {
        return host.default_output_device();
    }
    host.output_devices().ok()?.find(|d| d.name().is_ok_and(|n| n == name))
}

/// The devices (`output_devices`) and the default's name, listed on a worker thread and kept.
/// None until the first scan is done; `refresh` starts a new one (plugged-in headphones).
pub fn device_list(refresh: bool) -> Option<(Vec<String>, Option<String>)> {
    use std::sync::atomic::{AtomicBool, Ordering};
    type List = (Vec<String>, Option<String>);
    static LIST: Mutex<Option<List>> = Mutex::new(None);
    static SCANNING: AtomicBool = AtomicBool::new(false);
    let have = LIST.lock().map(|l| l.clone()).unwrap_or(None);
    if (have.is_none() || refresh) && !SCANNING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            let found = (output_devices(), default_device_name());
            if let Ok(mut l) = LIST.lock() {
                *l = Some(found);
            }
            SCANNING.store(false, Ordering::SeqCst);
        });
    }
    have
}

#[allow(clippy::type_complexity)]
fn start_stream(epoch: Instant, status: Arc<Mutex<Status>>, device: &str) -> Result<(cpal::Stream, Sender<Cmd>, u32, Arc<Mutex<Mixer>>, String), String> {
    // The chosen device, or the default when it's gone (unplugged headphones).
    let (dev, used) = match find_device(device) {
        Some(d) => (d, device.to_string()),
        None => {
            if !device.is_empty() {
                elog!("[audio] {device} isn't there, using the default output");
            }
            (cpal::default_host().default_output_device().ok_or("no default output device")?, String::new())
        }
    };
    let rate = dev.default_output_config().map_err(|e| e.to_string())?.config().sample_rate.0;
    let (tx, rx) = channel();
    let mixer = Arc::new(Mutex::new(Mixer::new(rx, status, epoch, rate)));
    let (stream, rate) = open_stream(&dev, mixer.clone())?;
    Ok((stream, tx, rate, mixer, used))
}

/// A playing stream on `device` that renders `mixer` (switched to the device's rate first).
fn open_stream(device: &cpal::Device, mixer: Arc<Mutex<Mixer>>) -> Result<(cpal::Stream, u32), String> {
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.config();
    let rate = config.sample_rate.0;
    if let Ok(mut m) = mixer.lock() {
        m.set_rate(rate);
    }
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(device, &config, mixer),
        cpal::SampleFormat::I16 => build::<i16>(device, &config, mixer),
        cpal::SampleFormat::U16 => build::<u16>(device, &config, mixer),
        cpal::SampleFormat::I32 => build::<i32>(device, &config, mixer),
        other => return Err(format!("unsupported sample format {other:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, rate))
}

impl Mixer {
    fn new(rx: Receiver<Cmd>, status: Arc<Mutex<Status>>, epoch: Instant, rate: u32) -> Mixer {
        let mut lp = Biquad::new();
        lp.set_lowpass(20000.0, rate as f32, 0.9);
        Mixer {
        rx,
        status,
        epoch,
        out_rate: rate as f64,
        music: None,
        fading_out: Vec::new(),
        paused: false,
        sfx: Vec::new(),
        scheduled: Vec::new(),
        master: 0.8,
        music_vol: 0.8,
        sfx_vol: 0.8,
        lp,
        lp_hz: 22000.0,
        lp_target: 22000.0,
        lp_step: 0.0,
        bg_hz: 22000.0,
        bg_target: 22000.0,
        bg_step: 0.0,
        bg_gain: 1.0,
        bg_gain_target: 1.0,
        bg_gain_step: 0.0,
        mute_gain: 1.0,
        mute_target: 1.0,
        mute_step: 0.0,
        lp_eff: 22000.0,
        level: 0.0,
        limiter: BusLimiter::new(rate as f64),
        }
    }

    /// The output moved to a device with another rate: sounds keep their pitch and the
    /// filter its cutoff.
    fn set_rate(&mut self, rate: u32) {
        let (old, new) = (self.out_rate, rate as f64);
        if old == new {
            return;
        }
        self.out_rate = new;
        for v in self.sfx.iter_mut() {
            v.step *= old / new;
        }
        self.lp.set_lowpass(self.lp_eff.min(rate as f32 * 0.45), rate as f32, 0.9);
        self.limiter = BusLimiter::new(new);
    }
}

#[cfg(test)]
mod background_tests {
    use super::*;

    #[test]
    fn background_muffles_and_ducks_then_recovers() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx, Arc::new(Mutex::new(Status::default())), Instant::now(), 48000);
        let mut out = vec![0.0f32; 48000 * 2]; // one second
        // A scene filter is on (song select muffles the preview at PLAY): it must survive.
        tx.send(Cmd::Lowpass { hz: 2000.0, time: 0.0 }).unwrap();
        tx.send(Cmd::Background(true)).unwrap();
        m.render(&mut out, 0.0);
        assert_eq!((m.bg_hz, m.bg_gain), (BG_HZ, BG_GAIN));
        assert_eq!(m.lp_eff, BG_HZ); // the lower cutoff wins
        tx.send(Cmd::Background(false)).unwrap();
        m.render(&mut out, 0.0);
        assert_eq!((m.bg_hz, m.bg_gain), (22000.0, 1.0));
        assert_eq!(m.lp_eff, 2000.0); // back to the scene's own filter
        assert_eq!(m.lp_target, 2000.0);
    }
}

fn build<T>(device: &cpal::Device, config: &cpal::StreamConfig, mixer: Arc<Mutex<Mixer>>) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
                let ts = info.timestamp();
                let latency = ts
                    .playback
                    .duration_since(&ts.callback)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0)
                    .clamp(0.0, 0.25);
                let frames = data.len() / channels.max(1);
                // Phones: the app is in the background. Silence, and the song doesn't move on
                // (the game pauses it when it comes back).
                if crate::mobile::app_paused() {
                    for s in data.iter_mut() {
                        *s = T::EQUILIBRIUM;
                    }
                    return;
                }
                if std::env::var("TOKI_AUDIO_DEBUG").is_ok() {
                    elog!("[audio] callback frames {frames} latency {:.1} ms", latency * 1000.0);
                }
                scratch.resize(frames * 2, 0.0);
                // Only this callback locks the mixer, but for a moment while the output moves
                // to another device (that block stays silent).
                match mixer.try_lock() {
                    Ok(mut m) => m.render(&mut scratch, latency),
                    Err(_) => scratch.iter_mut().for_each(|s| *s = 0.0),
                }
                for (i, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let l = scratch[i * 2];
                    let r = scratch[i * 2 + 1];
                    if channels == 1 {
                        frame[0] = T::from_sample((l + r) * 0.5);
                    } else {
                        for (c, s) in frame.iter_mut().enumerate() {
                            *s = T::from_sample(match c {
                                0 => l,
                                1 => r,
                                _ => 0.0,
                            });
                        }
                    }
                }
            },
            |e| elog!("[audio] stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

// ====================================================================== decoding

pub struct DecodedTags {
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// Decode any supported file (mp3/ogg/wav/flac) into a stereo buffer.
pub fn decode_file(path: &std::path::Path) -> Result<(SoundBuffer, DecodedTags), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let ext = path.extension().and_then(|e| e.to_str()).map(|s| s.to_lowercase());
    decode_bytes(bytes, ext.as_deref())
}

pub fn decode_bytes(bytes: Vec<u8>, ext: Option<&str>) -> Result<(SoundBuffer, DecodedTags), String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::{MetadataOptions, StandardTagKey};
    use symphonia::core::probe::Hint;

    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    if let Some(e) = ext {
        hint.with_extension(e);
    }
    let mut probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("unsupported audio: {e}"))?;

    let mut tags = DecodedTags { title: None, artist: None };
    let mut read_tags = |rev: &symphonia::core::meta::MetadataRevision| {
        for tag in rev.tags() {
            match tag.std_key {
                Some(StandardTagKey::TrackTitle) if tags.title.is_none() => {
                    tags.title = Some(tag.value.to_string())
                }
                Some(StandardTagKey::Artist) if tags.artist.is_none() => {
                    tags.artist = Some(tag.value.to_string())
                }
                _ => {}
            }
        }
    };
    if let Some(m) = probed.metadata.get() {
        if let Some(rev) = m.current() {
            read_tags(rev);
        }
    }
    let mut format = probed.format;
    if let Some(rev) = format.metadata().current() {
        read_tags(rev);
    }

    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("no audio track")?;
    let track_id = track.id;
    let mut rate = track.codec_params.sample_rate.unwrap_or(44100);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("codec: {e}"))?;

    let mut out: Vec<f32> = Vec::new();
    if let Some(n) = track.codec_params.n_frames {
        out.reserve(n as usize * 2);
    }
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(_)) => break,
            Err(Error::ResetRequired) => break,
            Err(e) => {
                if out.is_empty() {
                    return Err(format!("read: {e}"));
                }
                break;
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                rate = spec.rate;
                let ch = spec.channels.count().max(1);
                let need = decoded.capacity();
                if sbuf.as_ref().map(|b| b.capacity() < need * ch).unwrap_or(true) {
                    sbuf = Some(SampleBuffer::<f32>::new(need as u64, spec));
                }
                let b = sbuf.as_mut().unwrap();
                b.copy_interleaved_ref(decoded);
                let s = b.samples();
                if ch == 1 {
                    for &v in s {
                        out.push(v);
                        out.push(v);
                    }
                } else {
                    for f in s.chunks_exact(ch) {
                        out.push(f[0]);
                        out.push(f[1]);
                    }
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(Error::IoError(_)) => continue,
            Err(e) => {
                if out.is_empty() {
                    return Err(format!("decode: {e}"));
                }
                break;
            }
        }
    }
    if out.is_empty() {
        return Err("file contained no audio".into());
    }
    Ok((SoundBuffer { samples: out, rate }, tags))
}

/// Decode only `len` seconds starting near `start` (fast song previews).
/// Returns the buffer and the actual start time it begins at.
pub fn decode_segment(path: &std::path::Path, start: f64, len: f64) -> Result<(SoundBuffer, f64), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase());
    decode_segment_from(Box::new(file), ext.as_deref(), start, len)
}

/// `decode_segment` for audio already in memory (level packages).
pub fn decode_segment_bytes(bytes: Vec<u8>, ext: Option<&str>, start: f64, len: f64) -> Result<(SoundBuffer, f64), String> {
    decode_segment_from(Box::new(std::io::Cursor::new(bytes)), ext, start, len)
}

fn decode_segment_from(src: Box<dyn symphonia::core::io::MediaSource>, ext: Option<&str>, start: f64, len: f64) -> Result<(SoundBuffer, f64), String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::errors::Error;
    use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    use symphonia::core::units::Time;

    let mss = MediaSourceStream::new(src, Default::default());
    let mut hint = Hint::new();
    if let Some(e) = ext {
        hint.with_extension(e);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: false, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let mut format = probed.format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("no track")?;
    let track_id = track.id;
    let mut rate = track.codec_params.sample_rate.unwrap_or(44100);
    let tb = track.codec_params.time_base;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| e.to_string())?;
    let mut actual = 0.0;
    if start > 0.0 {
        if let Ok(seeked) = format.seek(SeekMode::Coarse, SeekTo::Time { time: Time::from(start), track_id: Some(track_id) }) {
            actual = match tb {
                Some(tb) => {
                    let t = tb.calc_time(seeked.actual_ts);
                    t.seconds as f64 + t.frac
                }
                None => seeked.actual_ts as f64 / rate as f64,
            };
            decoder.reset();
        }
    }
    let mut out: Vec<f32> = Vec::new();
    let want = (len * rate as f64) as usize * 2;
    while out.len() < want {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                rate = spec.rate;
                let ch = spec.channels.count().max(1);
                let mut b = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                b.copy_interleaved_ref(decoded);
                for f in b.samples().chunks_exact(ch) {
                    out.push(f[0]);
                    out.push(if ch > 1 { f[1] } else { f[0] });
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if out.is_empty() {
        return Err("empty segment".into());
    }
    Ok((SoundBuffer { samples: out, rate }, actual))
}

/// Short synthesized click used by the metronome / calibration.
pub fn synth_click(freq: f32, len: f32, rate: u32) -> SoundBuffer {
    let n = (len * rate as f32) as usize;
    let mut samples = Vec::with_capacity(n * 2);
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let env = (-t * 38.0).exp() * (1.0 - (-t * 2000.0).exp());
        let v = (t * freq * std::f32::consts::TAU).sin() * env * 0.55
            + (t * freq * 2.01 * std::f32::consts::TAU).sin() * env * 0.18;
        samples.push(v);
        samples.push(v);
    }
    SoundBuffer { samples, rate }
}

#[cfg(test)]
mod limiter_tests {
    use super::BusLimiter;

    #[test]
    fn limiter_holds_peaks_and_leaves_quiet_audio_alone() {
        let sr = 48000.0;
        let mut lim = BusLimiter::new(sr);
        let d = lim.delay;
        // Quiet audio comes out unchanged, `delay` frames later.
        let quiet: Vec<f32> = (0..2000).map(|i| 0.5 * (i as f32 * 0.05).sin()).collect();
        let out: Vec<f32> = quiet.iter().map(|&x| lim.process(x, x).0).collect();
        for i in d..quiet.len() {
            assert!((out[i] - quiet[i - d]).abs() < 1e-5, "frame {i}");
        }
        // A loud song plus a hit: never above the threshold, and no hard step.
        let mut peak = 0.0f32;
        for i in 0..48000 {
            let music = 0.75 * (i as f32 * 0.031).sin();
            let hit = if (24000..24400).contains(&i) { 0.6 * (i as f32 * 0.9).sin() } else { 0.0 };
            let (l, _) = lim.process(music + hit, music + hit);
            peak = peak.max(l.abs());
        }
        assert!(peak <= 0.931, "peak {peak}");
    }
}

/// Range of a volume fader: the bottom of the slider is this far down (dB) before it fades to
/// silence.
const FADER_DB: f32 = 48.0;

/// A volume slider position (0..1) as a gain: logarithmic (equal steps sound like equal
/// steps), -48 dB near the bottom, fading to silence in the last 5 %.
pub fn fader(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0 {
        return 0.0;
    }
    10f32.powf((v - 1.0) * FADER_DB / 20.0) * (v / 0.05).min(1.0)
}

/// The slider position for a gain (the inverse of `fader`, for converting old settings).
pub fn fader_pos(gain: f32) -> f32 {
    if gain <= 0.0 {
        return 0.0;
    }
    (1.0 + 20.0 * gain.min(1.0).log10() / FADER_DB).clamp(0.05, 1.0)
}

#[cfg(test)]
mod fader_tests {
    use super::*;

    #[test]
    fn faders_are_logarithmic_and_round_trip() {
        assert_eq!(fader(0.0), 0.0);
        assert!((fader(1.0) - 1.0).abs() < 1e-6);
        // Half way is about -24 dB, not half the gain.
        assert!((fader(0.5) - 0.063).abs() < 0.005);
        for g in [0.6f32, 0.8, 0.85, 0.3] {
            assert!((fader(fader_pos(g)) - g).abs() < 1e-3, "{g}");
        }
    }
}
