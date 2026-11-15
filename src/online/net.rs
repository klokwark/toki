//! Background jobs and the image cache. Nothing here blocks the frame: work runs on threads,
//! the frame loop polls channels.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

use macroquad::prelude::*;

/// A value being computed on a worker thread.
pub struct Job<T> {
    rx: Receiver<T>,
}

pub fn spawn<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Job<T> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    Job { rx }
}

/// Take the result of `slot`'s job if it's done (and clear the slot).
pub fn poll<T>(slot: &mut Option<Job<T>>) -> Option<T> {
    let r = slot.as_ref()?.rx.try_recv();
    match r {
        Ok(v) => {
            *slot = None;
            Some(v)
        }
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => {
            *slot = None;
            None
        }
    }
}

// ---------------------------------------------------------------- images

const MAX_INFLIGHT: usize = 4;
/// Longest side after decoding (covers / avatars are drawn small).
const MAX_SIDE: u32 = 384;

enum Img {
    Queued,
    Loading,
    Ready(Texture2D),
    Failed,
}

type Decoded = Result<(u16, u16, Vec<u8>), String>;

/// Remote images (covers, avatars): disk cache in `<data>/cache/images`, textures in memory.
pub struct Images {
    map: HashMap<String, Img>,
    queue: VecDeque<String>,
    inflight: usize,
    tx: Sender<(String, Decoded)>,
    rx: Receiver<(String, Decoded)>,
}

fn cache_dir() -> PathBuf {
    crate::song::data_dir().join("cache").join("images")
}

impl Images {
    pub fn new() -> Images {
        let (tx, rx) = channel();
        Images { map: HashMap::new(), queue: VecDeque::new(), inflight: 0, tx, rx }
    }

    /// The texture for a site-relative or absolute image URL, once loaded (starts loading).
    pub fn get(&mut self, path: &str) -> Option<Texture2D> {
        if path.trim().is_empty() {
            return None;
        }
        match self.map.get(path) {
            Some(Img::Ready(t)) => Some(t.clone()),
            Some(_) => None,
            None => {
                self.map.insert(path.to_string(), Img::Queued);
                self.queue.push_back(path.to_string());
                None
            }
        }
    }

    /// Per frame: start downloads, turn finished decodes into textures (a few per frame).
    pub fn poll(&mut self) {
        let mut made = 0;
        while made < 3 {
            let Ok((path, r)) = self.rx.try_recv() else { break };
            self.inflight = self.inflight.saturating_sub(1);
            let img = match r {
                Ok((w, h, rgba)) => {
                    let t = Texture2D::from_rgba8(w, h, &rgba);
                    t.set_filter(FilterMode::Linear);
                    made += 1;
                    Img::Ready(t)
                }
                Err(e) => {
                    eprintln!("[images] {path}: {e}");
                    Img::Failed
                }
            };
            self.map.insert(path, img);
        }
        while self.inflight < MAX_INFLIGHT {
            let Some(path) = self.queue.pop_front() else { break };
            self.map.insert(path.clone(), Img::Loading);
            self.inflight += 1;
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let r = fetch_image(&path);
                let _ = tx.send((path, r));
            });
        }
    }
}

fn fetch_image(path: &str) -> Decoded {
    let url = super::api::absolute(path);
    let file = cache_dir().join(format!("{:016x}", crate::util::hash_str(&url)));
    let bytes = match std::fs::read(&file) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            let b = download(&url)?;
            let _ = std::fs::create_dir_all(cache_dir());
            let tmp = file.with_extension("part");
            if std::fs::write(&tmp, &b).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
            b
        }
    };
    decode(&bytes)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    use std::time::Duration;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .user_agent(super::api::user_agent())
        .tls_config(super::api::tls())
        .build()
        .into();
    let mut r = agent.get(url).call().map_err(|e| e.to_string())?;
    if r.status().as_u16() != 200 {
        return Err(format!("HTTP {}", r.status().as_u16()));
    }
    r.body_mut().with_config().limit(8 << 20).read_to_vec().map_err(|e| e.to_string())
}

/// PNG / JPEG / WebP -> RGBA8, at most MAX_SIDE px on the long side.
pub fn decode(bytes: &[u8]) -> Decoded {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let img = if img.width().max(img.height()) > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img };
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width().min(u16::MAX as u32) as u16, rgba.height().min(u16::MAX as u32) as u16);
    Ok((w, h, rgba.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_png_and_shrinks() {
        let mut buf = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(800, 400, image::Rgba([255, 0, 0, 255])).write_to(&mut buf, image::ImageOutputFormat::Png).unwrap();
        let (w, h, px) = decode(buf.get_ref()).unwrap();
        assert_eq!((w, h), (384, 192));
        assert_eq!(px.len(), 384 * 192 * 4);
        assert!(decode(b"not an image").is_err());
    }

    #[test]
    fn job_poll() {
        let mut j = Some(spawn(|| 41 + 1));
        let mut got = None;
        for _ in 0..200 {
            if let Some(v) = poll(&mut j) {
                got = Some(v);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(got, Some(42));
        assert!(j.is_none());
    }
}
