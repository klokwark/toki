//! Background videos: an MP4 (H.264) file decoded on a worker thread with
//! OpenH264, uploaded as Y/U/V planes and converted to colour on the GPU.
//!
//! Playback follows an external clock (the song), loops when the video is
//! shorter than the song, and seeks when the clock jumps.
// Phones have no decoder (worker): the MP4 reading is unused there.
#![cfg_attr(target_os = "android", allow(dead_code))]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, TryRecvError};

use macroquad::miniquad::{self, TextureFormat, TextureParams, TextureWrap};
use macroquad::prelude::*;

/// Video files a song folder may carry.
pub const EXTS: [&str; 3] = ["mp4", "m4v", "mov"];

/// The video that belongs to a song folder (`video.mp4`, or the first video file found).
pub fn find_in(dir: &Path) -> Option<PathBuf> {
    if cfg!(target_os = "android") {
        return None;
    }
    for e in EXTS {
        let p = dir.join(format!("video.{e}"));
        if p.is_file() {
            return Some(p);
        }
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|x| x.to_str()).map(|x| EXTS.contains(&x.to_lowercase().as_str())).unwrap_or(false))
        .collect();
    v.sort();
    v.into_iter().next()
}

/// Check that a file is a playable video: (width, height, seconds).
pub fn probe(path: &Path) -> Result<(usize, usize, f64), String> {
    let src = open_source(path)?;
    Ok((src.w, src.h, src.duration))
}

struct Frame {
    /// Virtual time (seconds, keeps growing across loops).
    t: f64,
    w: usize,
    h: usize,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

enum Cmd {
    Seek(f64),
}

pub struct Video {
    pub path: PathBuf,
    rx: Receiver<Frame>,
    cmd: Sender<Cmd>,
    /// The worker's verdict on opening the file (an error ends the video).
    info_rx: Receiver<Result<(), String>>,
    pub error: Option<String>,
    planes: Option<[Texture2D; 3]>,
    shown: Option<f64>,
    pending: Option<Frame>,
    last_want: f64,
}

impl Video {
    /// Open a video and start decoding at `start` seconds.
    pub fn open(path: &Path, start: f64) -> Video {
        let (tx, rx) = sync_channel::<Frame>(3);
        let (ctx_, crx) = channel::<Cmd>();
        let (itx, irx) = channel();
        let p = path.to_path_buf();
        std::thread::Builder::new()
            .name("toki-video".into())
            .spawn(move || {
                if let Err(e) = worker(&p, start, &tx, &crx, &itx) {
                    let _ = itx.send(Err(e));
                }
            })
            .ok();
        Video {
            path: path.to_path_buf(),
            rx,
            cmd: ctx_,
            info_rx: irx,
            error: None,
            planes: None,
            shown: None,
            pending: None,
            last_want: start,
        }
    }

    pub fn ready(&self) -> bool {
        self.planes.is_some()
    }

    /// Advance to the frame for clock time `want` (seconds) and upload it.
    pub fn update(&mut self, want: f64) {
        match self.info_rx.try_recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                elog!("video {}: {e}", self.path.display());
                self.error = Some(e);
            }
            Err(_) => {}
        }
        let want = want.max(0.0);
        // Clock jumped (restart / seek): ask the worker to reposition.
        if (want - self.last_want).abs() > 1.0 {
            let _ = self.cmd.send(Cmd::Seek(want));
            self.pending = None;
            while self.rx.try_recv().is_ok() {}
        }
        self.last_want = want;
        let mut best: Option<Frame> = None;
        loop {
            let f = match self.pending.take() {
                Some(f) => f,
                None => match self.rx.try_recv() {
                    Ok(f) => f,
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
                },
            };
            if f.t <= want + 0.004 || self.shown.is_none() && best.is_none() {
                best = Some(f);
            } else {
                self.pending = Some(f);
                break;
            }
        }
        if let Some(f) = best {
            self.upload(&f);
            self.shown = Some(f.t);
        }
    }

    fn upload(&mut self, f: &Frame) {
        let size_ok = self.planes.as_ref().map(|p| p[0].width() as usize == f.w && p[0].height() as usize == f.h).unwrap_or(false);
        if !size_ok {
            self.release();
            let mk = |w: usize, h: usize, bytes: &[u8]| {
                let ctx = unsafe { get_internal_gl().quad_context };
                let id = ctx.new_texture_from_data_and_format(
                    bytes,
                    TextureParams {
                        width: w as u32,
                        height: h as u32,
                        format: TextureFormat::Alpha,
                        wrap: TextureWrap::Clamp,
                        min_filter: miniquad::FilterMode::Linear,
                        mag_filter: miniquad::FilterMode::Linear,
                        ..Default::default()
                    },
                );
                Texture2D::from_miniquad_texture(id)
            };
            self.planes = Some([mk(f.w, f.h, &f.y), mk(f.w / 2, f.h / 2, &f.u), mk(f.w / 2, f.h / 2, &f.v)]);
            return;
        }
        if let Some(p) = &self.planes {
            p[0].update_from_bytes(f.w as u32, f.h as u32, &f.y);
            p[1].update_from_bytes((f.w / 2) as u32, (f.h / 2) as u32, &f.u);
            p[2].update_from_bytes((f.w / 2) as u32, (f.h / 2) as u32, &f.v);
        }
    }

    fn release(&mut self) {
        if let Some(p) = self.planes.take() {
            let ctx = unsafe { get_internal_gl().quad_context };
            for t in p {
                ctx.delete_texture(t.raw_miniquad_id());
            }
        }
    }

    /// Draw covering `r` (cropping to keep the aspect), darkened by `dim`, tinted toward `tint`.
    pub fn draw(&self, mat: &Material, r: Rect, dim: f32, tint: Color, alpha: f32) {
        let Some(p) = &self.planes else { return };
        let (w, h) = (p[0].width(), p[0].height());
        let (ra, va) = (r.w / r.h, w / h);
        let (mut sw, mut sh) = (w, h);
        if va > ra {
            sw = h * ra;
        } else {
            sh = w / ra;
        }
        let src = Rect::new((w - sw) / 2.0, (h - sh) / 2.0, sw, sh);
        gl_use_material(mat);
        mat.set_texture("tex_u", p[1].clone());
        mat.set_texture("tex_v", p[2].clone());
        mat.set_uniform("dim", dim);
        mat.set_uniform("tint", vec4(tint.r, tint.g, tint.b, 0.12));
        mat.set_uniform("bt709", if h >= 700.0 { 1.0f32 } else { 0.0 });
        draw_texture_ex(&p[0], r.x, r.y, Color::new(1.0, 1.0, 1.0, alpha), DrawTextureParams { dest_size: Some(vec2(r.w, r.h)), source: Some(src), ..Default::default() });
        gl_use_default_material();
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.release();
    }
}

/// Fragment shader body: BT.709 / BT.601 limited-range YUV -> RGB.
pub const SHADER: &str = r#"
uniform sampler2D tex_u;
uniform sampler2D tex_v;
uniform float dim;
uniform vec4 tint;
uniform float bt709;
void main() {
    float y = (texture2D(Texture, uv).a - 0.0625) * 1.164;
    float u = texture2D(tex_u, uv).a - 0.5;
    float v = texture2D(tex_v, uv).a - 0.5;
    vec3 c709 = vec3(y + 1.793 * v, y - 0.213 * u - 0.533 * v, y + 2.112 * u);
    vec3 c601 = vec3(y + 1.596 * v, y - 0.392 * u - 0.813 * v, y + 2.017 * u);
    vec3 c = clamp(mix(c601, c709, bt709), 0.0, 1.0);
    float l = dot(c, vec3(0.299, 0.587, 0.114));
    c = mix(c, l * tint.rgb * 1.6, tint.a);
    c *= 1.0 - dim;
    gl_FragColor = vec4(c, color.a);
}
"#;

#[cfg(test)]
mod tests {
    /// `TOKI_VIDEO_TEST=<file.mp4> cargo test --release video` decodes, checks timing, seeks and loops.
    #[test]
    fn decodes_seeks_and_loops() {
        let Ok(p) = std::env::var("TOKI_VIDEO_TEST") else { return };
        let path = std::path::PathBuf::from(p);
        let (w, h, dur) = super::probe(&path).expect("probe");
        println!("video {w}x{h} {dur:.2}s");
        let (tx, rx) = std::sync::mpsc::sync_channel(3);
        let (ctx_, crx) = std::sync::mpsc::channel();
        let (itx, _irx) = std::sync::mpsc::channel();
        let t0 = std::time::Instant::now();
        std::thread::spawn(move || super::worker(&path, 0.0, &tx, &crx, &itx).unwrap());
        let mut last = -1.0;
        let mut n = 0;
        while n < 60 {
            let f = rx.recv().unwrap();
            assert!(f.t > last, "frame times must increase");
            assert_eq!(f.y.len(), f.w * f.h);
            last = f.t;
            n += 1;
        }
        let el = t0.elapsed().as_secs_f64();
        println!("decoded 60 frames in {:.2}s ({:.0} fps), last t {:.3}", el, 60.0 / el, last);
        ctx_.send(super::Cmd::Seek(dur * 1.5)).unwrap();
        // Drain stale frames, then expect the loop-2 timeline.
        let mut f = rx.recv().unwrap();
        while f.t < dur {
            f = rx.recv().unwrap();
        }
        println!("after seek: t {:.3} (want ~{:.3})", f.t, dur * 1.5);
        assert!((f.t - dur * 1.5).abs() < 0.2);
    }
}

// ---------------------------------------------------------------- worker

// MP4 demuxing (own parser): plain files (stbl tables) and fragmented / DASH files
// (moof + trun, e.g. YouTube downloads) both become one flat sample index.

struct Sample {
    off: u64,
    size: u32,
    sync: bool,
}

struct Source {
    file: File,
    samples: Vec<Sample>,
    fps: f64,
    duration: f64,
    w: usize,
    h: usize,
    length_size: usize,
    sps: Vec<Vec<u8>>,
    pps: Vec<Vec<u8>>,
}

fn be16(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as u32).unwrap_or(0)
}
fn be32(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}
fn be64(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 8).map(|s| u64::from_be_bytes(s.try_into().unwrap())).unwrap_or(0)
}

/// Child boxes of a payload: (type, payload).
fn children(b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 8 <= b.len() {
        let mut size = be32(b, i) as usize;
        let typ = [b[i + 4], b[i + 5], b[i + 6], b[i + 7]];
        let mut hdr = 8;
        if size == 1 {
            size = be64(b, i + 8) as usize;
            hdr = 16;
        } else if size == 0 {
            size = b.len() - i;
        }
        if size < hdr || i + size > b.len() {
            break;
        }
        out.push((typ, &b[i + hdr..i + size]));
        i += size;
    }
    out
}

fn child<'a>(b: &'a [u8], typ: &[u8; 4]) -> Option<&'a [u8]> {
    children(b).into_iter().find(|(t, _)| t == typ).map(|(_, p)| p)
}

fn path<'a>(b: &'a [u8], p: &[&[u8; 4]]) -> Option<&'a [u8]> {
    let mut cur = b;
    for t in p {
        cur = child(cur, t)?;
    }
    Some(cur)
}

fn open_source(path_: &Path) -> Result<Source, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = File::open(path_).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    // Top level: keep moov and every moof (small), skip mdat.
    let mut moov = Vec::new();
    let mut moofs: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut pos = 0u64;
    let mut hdr = [0u8; 16];
    while pos + 8 <= len {
        file.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let n = file.read(&mut hdr).map_err(|e| e.to_string())?;
        if n < 8 {
            break;
        }
        let mut size = be32(&hdr, 0) as u64;
        let typ = [hdr[4], hdr[5], hdr[6], hdr[7]];
        let mut h = 8u64;
        if size == 1 {
            size = be64(&hdr, 8);
            h = 16;
        } else if size == 0 {
            size = len - pos;
        }
        if size < h {
            break;
        }
        if &typ == b"moov" || &typ == b"moof" {
            let mut buf = vec![0u8; (size - h) as usize];
            file.seek(SeekFrom::Start(pos + h)).map_err(|e| e.to_string())?;
            file.read_exact(&mut buf).map_err(|e| e.to_string())?;
            if &typ == b"moov" {
                moov = buf;
            } else {
                moofs.push((pos, buf));
            }
        }
        pos += size;
    }
    if moov.is_empty() {
        return Err("not an MP4 file".into());
    }
    // The video track.
    let trak = children(&moov)
        .into_iter()
        .filter(|(t, _)| t == b"trak")
        .map(|(_, p)| p)
        .find(|t| path(t, &[b"mdia", b"hdlr"]).map(|h| h.get(8..12) == Some(b"vide")).unwrap_or(false))
        .ok_or("no video track")?;
    let tkhd = child(trak, b"tkhd").ok_or("broken track")?;
    let track_id = if tkhd[0] == 1 { be32(tkhd, 20) } else { be32(tkhd, 12) };
    let (w, h) = ((be32(tkhd, tkhd.len() - 8) >> 16) as usize, (be32(tkhd, tkhd.len() - 4) >> 16) as usize);
    let mdhd = path(trak, &[b"mdia", b"mdhd"]).ok_or("broken track")?;
    let (timescale, mdur) = if mdhd[0] == 1 { (be32(mdhd, 20), be64(mdhd, 24)) } else { (be32(mdhd, 12), be32(mdhd, 16) as u64) };
    let timescale = timescale.max(1) as f64;
    let stbl = path(trak, &[b"mdia", b"minf", b"stbl"]).ok_or("broken track")?;
    let stsd = child(stbl, b"stsd").ok_or("broken track")?;
    let entry = children(stsd.get(8..).unwrap_or(&[])).into_iter().next().ok_or("no sample description")?;
    if &entry.0 != b"avc1" && &entry.0 != b"avc3" {
        return Err(format!("video codec {} is not H.264 (re-export as H.264 MP4)", String::from_utf8_lossy(&entry.0)));
    }
    let avcc = child(entry.1.get(78..).unwrap_or(&[]), b"avcC").ok_or("missing avcC")?;
    let length_size = (avcc.get(4).copied().unwrap_or(3) & 3) as usize + 1;
    let mut i = 5;
    let mut sps = Vec::new();
    let mut pps = Vec::new();
    let nsps = avcc.get(i).copied().unwrap_or(0) & 31;
    i += 1;
    for _ in 0..nsps {
        let l = be16(avcc, i) as usize;
        sps.push(avcc.get(i + 2..i + 2 + l).unwrap_or(&[]).to_vec());
        i += 2 + l;
    }
    let npps = avcc.get(i).copied().unwrap_or(0);
    i += 1;
    for _ in 0..npps {
        let l = be16(avcc, i) as usize;
        pps.push(avcc.get(i + 2..i + 2 + l).unwrap_or(&[]).to_vec());
        i += 2 + l;
    }

    let mut samples = Vec::new();
    let mut durs: Vec<u32> = Vec::new();
    // Plain sample tables.
    if let (Some(stsz), Some(stsc)) = (child(stbl, b"stsz"), child(stbl, b"stsc")) {
        let fixed = be32(stsz, 4);
        let count = be32(stsz, 8) as usize;
        let size_of = |k: usize| if fixed != 0 { fixed } else { be32(stsz, 12 + 4 * k) };
        let offs: Vec<u64> = if let Some(co) = child(stbl, b"stco") {
            (0..be32(co, 4) as usize).map(|k| be32(co, 8 + 4 * k) as u64).collect()
        } else if let Some(co) = child(stbl, b"co64") {
            (0..be32(co, 4) as usize).map(|k| be64(co, 8 + 8 * k)).collect()
        } else {
            Vec::new()
        };
        let runs: Vec<(usize, usize)> = (0..be32(stsc, 4) as usize).map(|k| (be32(stsc, 8 + 12 * k) as usize, be32(stsc, 12 + 12 * k) as usize)).collect();
        let mut s = 0usize;
        for (c, off) in offs.iter().enumerate() {
            let chunk = c + 1;
            let per = runs.iter().rev().find(|r| r.0 <= chunk).map(|r| r.1).unwrap_or(1);
            let mut o = *off;
            for _ in 0..per {
                if s >= count {
                    break;
                }
                let sz = size_of(s);
                samples.push(Sample { off: o, size: sz, sync: true });
                o += sz as u64;
                s += 1;
            }
        }
        if let Some(stss) = child(stbl, b"stss") {
            for smp in samples.iter_mut() {
                smp.sync = false;
            }
            for k in 0..be32(stss, 4) as usize {
                let idx = be32(stss, 8 + 4 * k) as usize;
                if idx >= 1 && idx <= samples.len() {
                    samples[idx - 1].sync = true;
                }
            }
        }
        if let Some(stts) = child(stbl, b"stts") {
            for k in 0..be32(stts, 4) as usize {
                let (n, d) = (be32(stts, 8 + 8 * k), be32(stts, 12 + 8 * k));
                durs.extend(std::iter::repeat(d).take(n.min(1_000_000) as usize));
            }
        }
    }
    // Fragments.
    let trex = children(path(&moov, &[b"mvex"]).unwrap_or(&[]))
        .into_iter()
        .filter(|(t, _)| t == b"trex")
        .map(|(_, p)| p)
        .find(|p| be32(p, 4) == track_id);
    let (tx_dur, tx_size, tx_flags) = trex.map(|p| (be32(p, 12), be32(p, 16), be32(p, 20))).unwrap_or((0, 0, 0));
    for (moof_pos, moof) in &moofs {
        for (t, traf) in children(moof) {
            if &t != b"traf" {
                continue;
            }
            let Some(tfhd) = child(traf, b"tfhd") else { continue };
            let fl = be32(tfhd, 0) & 0xff_ffff;
            if be32(tfhd, 4) != track_id {
                continue;
            }
            let mut k = 8;
            let mut base = *moof_pos;
            if fl & 0x1 != 0 {
                base = be64(tfhd, k);
                k += 8;
            }
            if fl & 0x2 != 0 {
                k += 4;
            }
            let mut d_dur = tx_dur;
            let mut d_size = tx_size;
            let mut d_flags = tx_flags;
            if fl & 0x8 != 0 {
                d_dur = be32(tfhd, k);
                k += 4;
            }
            if fl & 0x10 != 0 {
                d_size = be32(tfhd, k);
                k += 4;
            }
            if fl & 0x20 != 0 {
                d_flags = be32(tfhd, k);
            }
            let mut next_off: Option<u64> = None;
            for (tt, trun) in children(traf) {
                if &tt != b"trun" {
                    continue;
                }
                let tf = be32(trun, 0) & 0xff_ffff;
                let n = be32(trun, 4) as usize;
                let mut k = 8;
                let mut off = next_off.unwrap_or(base);
                if tf & 0x1 != 0 {
                    off = (base as i64 + be32(trun, k) as i32 as i64) as u64;
                    k += 4;
                }
                let mut first_flags = None;
                if tf & 0x4 != 0 {
                    first_flags = Some(be32(trun, k));
                    k += 4;
                }
                for j in 0..n {
                    let mut dur = d_dur;
                    let mut size = d_size;
                    let mut flags = if j == 0 { first_flags.unwrap_or(d_flags) } else { d_flags };
                    if tf & 0x100 != 0 {
                        dur = be32(trun, k);
                        k += 4;
                    }
                    if tf & 0x200 != 0 {
                        size = be32(trun, k);
                        k += 4;
                    }
                    if tf & 0x400 != 0 {
                        flags = be32(trun, k);
                        k += 4;
                    }
                    if tf & 0x800 != 0 {
                        k += 4;
                    }
                    samples.push(Sample { off, size, sync: flags & 0x1_0000 == 0 });
                    durs.push(dur);
                    off += size as u64;
                }
                next_off = Some(off);
            }
        }
    }
    if samples.is_empty() {
        return Err("no video frames found".into());
    }
    let total: f64 = durs.iter().map(|d| *d as f64).sum();
    let duration = if total > 0.0 { total / timescale } else { mdur as f64 / timescale }.max(0.1);
    let mut sorted = durs.clone();
    sorted.sort_unstable();
    let med = sorted.get(sorted.len() / 2).copied().unwrap_or(0) as f64;
    let fps = if med > 0.0 { timescale / med } else { samples.len() as f64 / duration };
    Ok(Source { file, samples, fps, duration, w, h, length_size, sps, pps })
}

impl Source {
    /// Last keyframe at or before sample index `s` (0-based).
    fn sync_before(&self, s: usize) -> usize {
        (0..=s.min(self.samples.len() - 1)).rev().find(|&k| self.samples[k].sync).unwrap_or(0)
    }

    fn read(&mut self, i: usize, out: &mut Vec<u8>) -> Result<bool, String> {
        use std::io::{Read, Seek, SeekFrom};
        let s = &self.samples[i];
        out.resize(s.size as usize, 0);
        self.file.seek(SeekFrom::Start(s.off)).map_err(|e| e.to_string())?;
        self.file.read_exact(out).map_err(|e| e.to_string())?;
        Ok(s.sync)
    }

    /// Length-prefixed NAL units -> Annex B, with SPS/PPS in front of keyframes.
    fn packet(&self, sample: &[u8], key: bool, out: &mut Vec<u8>) {
        out.clear();
        if key {
            for p in self.sps.iter().chain(self.pps.iter()) {
                out.extend_from_slice(&[0, 0, 0, 1]);
                out.extend_from_slice(p);
            }
        }
        let mut s = sample;
        while s.len() > self.length_size {
            let mut n = 0usize;
            for b in &s[..self.length_size] {
                n = (n << 8) | *b as usize;
            }
            s = &s[self.length_size..];
            if n == 0 || n > s.len() {
                break;
            }
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&s[..n]);
            s = &s[n..];
        }
    }
}

#[cfg(not(target_os = "android"))]
fn copy_plane(src: &[u8], stride: usize, w: usize, h: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h);
    for row in 0..h {
        let a = row * stride;
        v.extend_from_slice(&src[a..a + w]);
    }
    v
}

/// Phones: no H.264 decoder in the build (OpenH264 is desktop only), so no background videos.
#[cfg(target_os = "android")]
fn worker(_path: &Path, _start: f64, _tx: &std::sync::mpsc::SyncSender<Frame>, _cmd: &Receiver<Cmd>, info: &Sender<Result<(), String>>) -> Result<(), String> {
    let e = "background videos aren't supported on phones yet".to_string();
    let _ = info.send(Err(e.clone()));
    Err(e)
}

#[cfg(not(target_os = "android"))]
fn worker(path: &Path, start: f64, tx: &std::sync::mpsc::SyncSender<Frame>, cmd: &Receiver<Cmd>, info: &Sender<Result<(), String>>) -> Result<(), String> {
    use openh264::decoder::{Decoder, DecoderConfig, Flush};
    use openh264::formats::YUVSource;
    let mut src = open_source(path)?;
    let _ = info.send(Ok(()));
    let mut seek_to = Some(start);
    let mut base = 0.0f64; // virtual time of this loop's t=0
    let mut buf = Vec::new();
    'outer: loop {
        // (Re)position: decode from the keyframe before the wanted time.
        let target = seek_to.take().unwrap_or(base);
        let loops = (target / src.duration).floor().max(0.0);
        base = loops * src.duration;
        let local = target - base;
        let want_sample = ((local * src.fps) as usize).min(src.samples.len() - 1);
        let first = src.sync_before(want_sample);
        let mut dec = Decoder::with_api_config(openh264::OpenH264API::from_source(), DecoderConfig::new().flush_after_decode(Flush::NoFlush)).map_err(|e| e.to_string())?;
        let mut out_idx = first as u64;
        let mut i = first;
        let mut raw = Vec::new();
        while i < src.samples.len() {
            match cmd.try_recv() {
                Ok(Cmd::Seek(t)) => {
                    seek_to = Some(t);
                    continue 'outer;
                }
                Err(TryRecvError::Disconnected) => return Ok(()),
                Err(TryRecvError::Empty) => {}
            }
            let key = src.read(i, &mut raw)?;
            src.packet(&raw, key, &mut buf);
            i += 1;
            let frame = match dec.decode(&buf) {
                Ok(Some(img)) => {
                    let t_local = out_idx as f64 / src.fps;
                    out_idx += 1;
                    if t_local + 1.5 / src.fps < local {
                        continue; // decoding up to the seek point
                    }
                    let (w, h) = img.dimensions();
                    let (sy, su, sv) = img.strides();
                    Frame {
                        t: base + t_local,
                        w,
                        h,
                        y: copy_plane(img.y(), sy, w, h),
                        u: copy_plane(img.u(), su, w / 2, h / 2),
                        v: copy_plane(img.v(), sv, w / 2, h / 2),
                    }
                }
                _ => continue,
            };
            // Blocks while the player has enough frames queued; watch for seeks meanwhile.
            let mut f = Some(frame);
            while let Some(fr) = f.take() {
                match tx.try_send(fr) {
                    Ok(()) => {}
                    Err(std::sync::mpsc::TrySendError::Full(fr)) => {
                        match cmd.recv_timeout(std::time::Duration::from_millis(4)) {
                            Ok(Cmd::Seek(t)) => {
                                seek_to = Some(t);
                                continue 'outer;
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        }
                        f = Some(fr);
                    }
                    Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return Ok(()),
                }
            }
        }
        // End of file: loop seamlessly.
        base += src.duration;
        seek_to = Some(base);
    }
}
