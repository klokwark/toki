//! Toki level packages (`.toki`): one file per level that the game can play offline and
//! players can pass around, with every entry (audio, charts, show, lyrics, cover) encrypted.
//! An archive tool, a hex editor or `strings` sees nothing usable. The full spec is in
//! `docs/LEVEL_FORMAT.md` of the game repo; in short:
//!
//! ```text
//!   offset  size  field
//!        0     8  magic  "TOKILVL" 0x1A
//!        8     2  format version (u16 LE) = 1
//!       10     2  flags (u16 LE) = 0
//!       12     4  header length H (u32 LE)
//!       16     H  header: UTF-8 JSON (id, package, info, key, entries)
//!     16+H     …  entry data: each entry's ciphertext + 16-byte tag, back to back
//! ```
//!
//! Every package gets a fresh random 256-bit content key. Each entry is sealed with it
//! (XChaCha20-Poly1305, random 24-byte nonce, the package id and entry name as associated
//! data, so entries can't be swapped or moved between packages). The content key itself is
//! sealed with a *level key* (`LevelKey`, identified by `kid`) that the game carries, which is
//! what lets any copy of the game open any package without going online.
//!
//! What this protects against, honestly: unzipping, hex editors, file carving, renaming the
//! file. What it can't stop: someone who reverse-engineers the game binary for the level key,
//! or records the sound card while the level plays. No offline scheme can.

pub mod doc;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

/// First bytes of every package. 0x1A (Ctrl-Z) ends `type`-style dumps; no archive tool
/// recognises the file.
pub const MAGIC: [u8; 8] = *b"TOKILVL\x1a";
/// The format version this crate writes and the newest it reads.
pub const FORMAT: u16 = 1;
/// File extension, without the dot.
pub const EXT: &str = "toki";

/// Upper bounds a reader enforces before allocating anything.
pub const MAX_HEADER: u32 = 4 << 20;
pub const MAX_ENTRIES: usize = 512;
pub const MAX_ENTRY: u64 = 1 << 30;

const PREFIX: u64 = 16;
const ENTRY_AAD: &[u8] = b"toki-level/1\0";
const KEY_AAD: &[u8] = b"toki-level-key/1\0";

// ------------------------------------------------------------------ errors

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The file doesn't start with the package magic.
    NotAPackage,
    /// Made by a newer editor than this reader understands.
    NewerFormat(u16),
    BadHeader(String),
    /// None of the level keys this build has fits the package (`kid`).
    NoKey(String),
    /// The level key with the package's id doesn't unseal it: the package wasn't sealed with
    /// that key (a forged or foreign package), or its key block was modified (`kid`).
    WrongKey(String),
    /// Authentication failed: the file is damaged / was modified.
    Damaged(String),
    NoEntry(String),
    Invalid(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::NotAPackage => write!(f, "not a Euphonia level package"),
            Error::NewerFormat(v) => write!(f, "made for a newer version of Euphonia (format {v}), update the game"),
            Error::BadHeader(s) => write!(f, "damaged level package ({s})"),
            Error::NoKey(kid) => write!(f, "this version of Euphonia can't open the level (key {kid}), update the game"),
            Error::WrongKey(kid) => write!(f, "invalid signature: the level wasn't sealed with Euphonia's key {kid}"),
            Error::Damaged(s) => write!(f, "damaged level package ({s})"),
            Error::NoEntry(s) => write!(f, "the level has no {s}"),
            Error::Invalid(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

// ------------------------------------------------------------------ header

/// What song select can show before anything is decrypted.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Info {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub bpm: f64,
    #[serde(default)]
    pub hue: f32,
    /// Lowercase difficulty names with a chart in the package ("easy" … "ultra").
    #[serde(default)]
    pub difficulties: Vec<String>,
    /// Per difficulty: what the chart is like (the song page's Notes / Density / Burst / Tech /
    /// Stamina), computed from the charts when the package is written. Older games ignore it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub attributes: std::collections::BTreeMap<String, Attributes>,
}

/// A chart's character, the same numbers the website's song page shows. Bars are 0..1.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attributes {
    pub notes: u32,
    pub notes_per_second: f64,
    /// The busiest 4 seconds.
    pub peak_notes_per_second: f64,
    /// notesPerSecond / 6, capped at 1.
    pub density: f64,
    /// peakNotesPerSecond / 10, capped at 1.
    pub burst: f64,
    /// Share of notes that aren't plain taps.
    pub tech: f64,
    /// Share of the song's 4-second stretches at or above the average density.
    pub stamina: f64,
    /// Note count per kind.
    pub kinds: std::collections::BTreeMap<String, u32>,
}

impl Attributes {
    /// From a chart file (`{"notes": [{"t": seconds, "kind": "tap"…}]}`) and the song's length.
    /// None when it isn't a chart or has no notes.
    pub fn of_chart(json: &[u8], duration: f64) -> Option<Attributes> {
        let v: serde_json::Value = serde_json::from_slice(json).ok()?;
        let notes = v["notes"].as_array()?;
        let mut ts: Vec<f64> = notes.iter().filter_map(|n| n["t"].as_f64()).collect();
        if ts.is_empty() {
            return None;
        }
        ts.sort_by(|a, b| a.total_cmp(b));
        let dur = if duration > 0.0 { duration } else { ts[ts.len() - 1] + 2.0 };
        let mut kinds = std::collections::BTreeMap::new();
        for n in notes {
            *kinds.entry(n["kind"].as_str().unwrap_or("tap").to_string()).or_insert(0u32) += 1;
        }
        let nps = ts.len() as f64 / dur;
        let (mut peak, mut j) = (0usize, 0usize);
        for i in 0..ts.len() {
            while ts[i] - ts[j] > 4.0 {
                j += 1;
            }
            peak = peak.max(i - j + 1);
        }
        let peak = peak as f64 / 4.0;
        let blocks = ((dur / 4.0) as usize).max(1);
        let busy = (0..(dur / 4.0) as usize).filter(|k| ts.iter().filter(|t| **t >= *k as f64 * 4.0 && **t < *k as f64 * 4.0 + 4.0).count() as f64 / 4.0 >= nps).count();
        let r2 = |x: f64| (x * 100.0).round() / 100.0;
        let taps = kinds.get("tap").copied().unwrap_or(0);
        Some(Attributes {
            notes: ts.len() as u32,
            notes_per_second: r2(nps),
            peak_notes_per_second: r2(peak),
            density: r2((nps / 6.0).min(1.0)),
            burst: r2((peak / 10.0).min(1.0)),
            tech: r2(1.0 - taps as f64 / ts.len() as f64),
            stamina: r2(busy as f64 / blocks as f64),
            kinds,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct KeyInfo {
    /// Always "xchacha20poly1305" in format 1.
    pub alg: String,
    /// Which level key sealed the content key.
    pub kid: String,
    pub nonce: String,
    /// The content key sealed with the level key (32 bytes + 16-byte tag), base64.
    pub wrapped: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    None,
    /// Raw DEFLATE (RFC 1951) before encryption.
    Deflate,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EntryInfo {
    pub name: String,
    /// Byte offset of the ciphertext, counted from the end of the header.
    pub offset: u64,
    /// Ciphertext length including the 16-byte tag.
    pub size: u64,
    /// Length after decryption and decompression.
    pub plain: u64,
    pub codec: Codec,
    pub nonce: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Header {
    pub format: u16,
    /// The level / song id (what scores are filed under): lowercase letters, digits, `-`, `_`, `.`.
    pub id: String,
    /// Random id of this build of the level (32 hex digits); a re-export gets a new one.
    pub package: String,
    /// Unix seconds.
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub generator: String,
    #[serde(default)]
    pub info: Info,
    pub key: KeyInfo,
    pub entries: Vec<EntryInfo>,
}

impl Header {
    pub fn entry(&self, name: &str) -> Option<&EntryInfo> {
        self.entries.iter().find(|e| e.name == name)
    }
    pub fn has(&self, name: &str) -> bool {
        self.entry(name).is_some()
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.name.as_str())
    }

    fn validate(&self, data_len: u64) -> Result<()> {
        let bad = |s: String| Err(Error::BadHeader(s));
        if self.format == 0 || self.format > FORMAT {
            return Err(Error::NewerFormat(self.format));
        }
        if !valid_id(&self.id) {
            return bad(format!("bad level id {:?}", self.id));
        }
        if self.package.len() != 32 || !self.package.bytes().all(|b| b.is_ascii_hexdigit()) {
            return bad("bad package id".into());
        }
        if self.key.alg != "xchacha20poly1305" {
            return bad(format!("unknown cipher {}", self.key.alg));
        }
        if !valid_kid(&self.key.kid) {
            return bad("bad key id".into());
        }
        if self.entries.len() > MAX_ENTRIES {
            return bad("too many entries".into());
        }
        let mut seen = std::collections::HashSet::new();
        for e in &self.entries {
            if !valid_name(&e.name) {
                return bad(format!("bad entry name {:?}", e.name));
            }
            if !seen.insert(e.name.as_str()) {
                return bad(format!("{} listed twice", e.name));
            }
            if e.size < 16 || e.plain > MAX_ENTRY || e.size > MAX_ENTRY + 16 {
                return bad(format!("{}: bad size", e.name));
            }
            if e.codec == Codec::None && e.size != e.plain + 16 {
                return bad(format!("{}: size mismatch", e.name));
            }
            match e.offset.checked_add(e.size) {
                Some(end) if end <= data_len => {}
                _ => return bad(format!("{}: past the end of the file (truncated download?)", e.name)),
            }
        }
        Ok(())
    }
}

/// Level ids: 1-100 of `a-z 0-9 - _ .`, not starting with a dot.
pub fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
}

/// Entry names are plain file names: nothing that could climb out of a folder.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && !s.starts_with('.') && !s.contains(['/', '\\', ':', '\0']) && !s.contains("..")
}

fn valid_kid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

// ------------------------------------------------------------------ keys

/// A 256-bit key that wipes itself when dropped.
#[derive(Clone)]
struct Secret([u8; 32]);

impl Drop for Secret {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            // Volatile so the compiler can't drop the wipe as a dead store.
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

/// A level key: what the game carries to open packages, and what the editor seals with.
/// Text form: `<kid>:<base64 of 32 bytes>` (e.g. for an environment variable).
#[derive(Clone)]
pub struct LevelKey {
    pub kid: String,
    key: Secret,
}

impl std::fmt::Debug for LevelKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LevelKey({}, …)", self.kid)
    }
}

impl LevelKey {
    pub fn new(kid: &str, key: [u8; 32]) -> Result<LevelKey> {
        if !valid_kid(kid) {
            return Err(Error::Invalid(format!("key id must be 1-32 of A-Z a-z 0-9 - _ (got {kid:?})")));
        }
        Ok(LevelKey { kid: kid.to_string(), key: Secret(key) })
    }

    /// A fresh random key.
    pub fn generate(kid: &str) -> Result<LevelKey> {
        LevelKey::new(kid, random32()?)
    }

    pub fn parse(text: &str) -> Result<LevelKey> {
        let (kid, b64) = text.trim().split_once(':').ok_or_else(|| Error::Invalid("level key must look like <kid>:<base64>".into()))?;
        let raw = B64.decode(b64.trim()).map_err(|_| Error::Invalid("level key: bad base64".into()))?;
        let key: [u8; 32] = raw.try_into().map_err(|_| Error::Invalid("level key must be 32 bytes".into()))?;
        LevelKey::new(kid.trim(), key)
    }

    /// `<kid>:<base64>`. This is the secret: keep it out of logs and repositories.
    pub fn to_text(&self) -> String {
        format!("{}:{}", self.kid, B64.encode(self.key.0))
    }

    /// The raw 32 bytes (for embedding into a build).
    pub fn bytes(&self) -> [u8; 32] {
        self.key.0
    }
}

/// The level keys a build knows, newest first (old ones stay so old packages keep opening).
#[derive(Clone, Debug, Default)]
pub struct Keyring(pub Vec<LevelKey>);

impl Keyring {
    pub fn find(&self, kid: &str) -> Option<&LevelKey> {
        self.0.iter().find(|k| k.kid == kid)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Several keys separated by commas, whitespace or newlines; `#` starts a comment.
    pub fn parse(text: &str) -> Result<Keyring> {
        text.lines()
            .map(|l| l.split('#').next().unwrap_or(""))
            .flat_map(|l| l.split(|c: char| c == ',' || c.is_whitespace()))
            .filter(|s| !s.is_empty())
            .map(LevelKey::parse)
            .collect::<Result<Vec<_>>>()
            .map(Keyring)
    }
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| Error::Invalid(format!("no randomness from the OS: {e}")))?;
    Ok(b)
}

fn random32() -> Result<[u8; 32]> {
    random::<32>()
}

fn aead(key: &[u8; 32]) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(Key::from_slice(key))
}

fn key_aad(package: &str) -> Vec<u8> {
    [KEY_AAD, package.as_bytes()].concat()
}

fn entry_aad(package: &str, name: &str) -> Vec<u8> {
    [ENTRY_AAD, package.as_bytes(), b"\0", name.as_bytes()].concat()
}

fn b64_24(s: &str, what: &str) -> Result<[u8; 24]> {
    B64.decode(s).ok().and_then(|v| v.try_into().ok()).ok_or_else(|| Error::BadHeader(format!("bad nonce ({what})")))
}

// ------------------------------------------------------------------ reading

/// An opened package: the header is read and checked, nothing is decrypted yet.
#[derive(Clone, Debug)]
pub struct Package {
    path: std::path::PathBuf,
    pub header: Header,
    data_start: u64,
}

/// Quick check without parsing: does the file start with the package magic?
pub fn is_package(path: &Path) -> bool {
    let mut m = [0u8; 8];
    File::open(path).and_then(|mut f| f.read_exact(&mut m)).map(|_| m == MAGIC).unwrap_or(false)
}

/// Same check for bytes in memory (dropped files).
pub fn is_package_bytes(b: &[u8]) -> bool {
    b.len() >= 8 && b[..8] == MAGIC
}

impl Package {
    pub fn open(path: &Path) -> Result<Package> {
        let mut f = File::open(path)?;
        let len = f.metadata()?.len();
        let header = read_header(&mut f, len)?;
        let data_start = f.stream_position()?;
        Ok(Package { path: path.to_path_buf(), header, data_start })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn id(&self) -> &str {
        &self.header.id
    }

    /// Unseal the content key with the matching level key.
    pub fn unlock(&self, keys: &Keyring) -> Result<Unlocked> {
        let k = &self.header.key;
        let kek = keys.find(&k.kid).ok_or_else(|| Error::NoKey(k.kid.clone()))?;
        let nonce = b64_24(&k.nonce, "key")?;
        let wrapped = B64.decode(&k.wrapped).map_err(|_| Error::BadHeader("bad wrapped key".into()))?;
        let aad = key_aad(&self.header.package);
        let raw = aead(&kek.key.0)
            .decrypt(XNonce::from_slice(&nonce), Payload { msg: &wrapped, aad: &aad })
            .map_err(|_| Error::WrongKey(k.kid.clone()))?;
        let key: [u8; 32] = raw.try_into().map_err(|_| Error::Damaged("bad content key".into()))?;
        Ok(Unlocked { pkg: self.clone(), key: Secret(key) })
    }
}

fn read_header<R: Read + Seek>(f: &mut R, file_len: u64) -> Result<Header> {
    let mut pre = [0u8; PREFIX as usize];
    if f.read_exact(&mut pre).is_err() || pre[..8] != MAGIC {
        return Err(Error::NotAPackage);
    }
    let format = u16::from_le_bytes([pre[8], pre[9]]);
    if format == 0 || format > FORMAT {
        return Err(Error::NewerFormat(format));
    }
    let hlen = u32::from_le_bytes([pre[12], pre[13], pre[14], pre[15]]);
    if hlen > MAX_HEADER || PREFIX + hlen as u64 > file_len {
        return Err(Error::BadHeader("header length".into()));
    }
    let mut raw = vec![0u8; hlen as usize];
    f.read_exact(&mut raw)?;
    let header: Header = serde_json::from_slice(&raw).map_err(|e| Error::BadHeader(e.to_string()))?;
    if header.format != format {
        return Err(Error::BadHeader("format mismatch".into()));
    }
    header.validate(file_len - PREFIX - hlen as u64)?;
    Ok(header)
}

/// A package with its content key: entries can be read. Holds the key in memory only.
pub struct Unlocked {
    pkg: Package,
    key: Secret,
}

impl Unlocked {
    pub fn header(&self) -> &Header {
        &self.pkg.header
    }
    pub fn package(&self) -> &Package {
        &self.pkg
    }

    /// Decrypt (and inflate) one entry.
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let e = self.pkg.header.entry(name).ok_or_else(|| Error::NoEntry(name.to_string()))?;
        let mut f = File::open(&self.pkg.path)?;
        f.seek(SeekFrom::Start(self.pkg.data_start + e.offset))?;
        let mut ct = vec![0u8; e.size as usize];
        f.read_exact(&mut ct)?;
        self.open_entry(e, &ct)
    }

    pub fn read_string(&self, name: &str) -> Result<String> {
        String::from_utf8(self.read(name)?).map_err(|_| Error::Damaged(format!("{name} isn't UTF-8")))
    }

    fn open_entry(&self, e: &EntryInfo, ct: &[u8]) -> Result<Vec<u8>> {
        let nonce = b64_24(&e.nonce, &e.name)?;
        let aad = entry_aad(&self.pkg.header.package, &e.name);
        let data = aead(&self.key.0)
            .decrypt(XNonce::from_slice(&nonce), Payload { msg: ct, aad: &aad })
            .map_err(|_| Error::Damaged(format!("{} doesn't decrypt", e.name)))?;
        let out = match e.codec {
            Codec::None => data,
            Codec::Deflate => miniz_oxide::inflate::decompress_to_vec_with_limit(&data, e.plain as usize)
                .map_err(|_| Error::Damaged(format!("{} doesn't inflate", e.name)))?,
        };
        if out.len() as u64 != e.plain {
            return Err(Error::Damaged(format!("{}: wrong length", e.name)));
        }
        Ok(out)
    }

    /// Check every entry (the editor does this right after writing a package).
    pub fn verify_all(&self) -> Result<()> {
        for e in &self.pkg.header.entries {
            self.read(&e.name)?;
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ writing

/// Collects a level's files and writes them as a package.
pub struct Builder {
    id: String,
    generator: String,
    info: Info,
    entries: Vec<(String, Vec<u8>)>,
}

/// Text-like files compress well; media is already compressed.
fn codec_for(name: &str, data: &[u8]) -> Codec {
    let lower = name.to_ascii_lowercase();
    let texty = [".json", ".lrc", ".txt", ".csv", ".svg"].iter().any(|e| lower.ends_with(e));
    if texty && data.len() > 64 {
        Codec::Deflate
    } else {
        Codec::None
    }
}

impl Builder {
    pub fn new(id: &str, generator: &str) -> Result<Builder> {
        if !valid_id(id) {
            return Err(Error::Invalid(format!("level id {id:?}: use lowercase letters, digits, - _ . (max 100)")));
        }
        Ok(Builder { id: id.to_string(), generator: generator.to_string(), info: Info::default(), entries: Vec::new() })
    }

    pub fn info(&mut self, info: Info) -> &mut Builder {
        self.info = info;
        self
    }

    pub fn add(&mut self, name: &str, data: Vec<u8>) -> Result<&mut Builder> {
        if !valid_name(name) {
            return Err(Error::Invalid(format!("file name {name:?} can't go into a package")));
        }
        if data.len() as u64 > MAX_ENTRY {
            return Err(Error::Invalid(format!("{name} is too big")));
        }
        if self.entries.iter().any(|(n, _)| n == name) {
            return Err(Error::Invalid(format!("{name} added twice")));
        }
        if self.entries.len() >= MAX_ENTRIES {
            return Err(Error::Invalid("too many files".into()));
        }
        self.entries.push((name.to_string(), data));
        Ok(self)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(n, _)| n.as_str())
    }

    /// Encrypt everything with a fresh content key sealed by `key`, write the package to
    /// `path` (atomically: a temporary file renamed into place) and return its header.
    pub fn write(&self, path: &Path, key: &LevelKey, created: u64) -> Result<Header> {
        let package: String = random::<16>()?.iter().map(|b| format!("{b:02x}")).collect();
        let content = Secret(random32()?);
        let cipher = aead(&content.0);

        let mut info = self.info.clone();
        if info.difficulties.is_empty() {
            for d in ["easy", "normal", "hard", "expert", "ultra"] {
                if self.entries.iter().any(|(n, _)| *n == format!("{d}.json")) {
                    info.difficulties.push(d.to_string());
                }
            }
        }
        if info.attributes.is_empty() {
            for d in ["easy", "normal", "hard", "expert", "ultra"] {
                let file = format!("{d}.json");
                if let Some(a) = self.entries.iter().find(|(n, _)| *n == file).and_then(|(_, data)| Attributes::of_chart(data, info.duration)) {
                    info.attributes.insert(d.to_string(), a);
                }
            }
        }

        let mut entries = Vec::with_capacity(self.entries.len());
        let mut blobs: Vec<Vec<u8>> = Vec::with_capacity(self.entries.len());
        let mut offset = 0u64;
        for (name, data) in &self.entries {
            let codec = codec_for(name, data);
            let body = match codec {
                Codec::None => data.clone(),
                Codec::Deflate => miniz_oxide::deflate::compress_to_vec(data, 9),
            };
            let nonce = random::<24>()?;
            let aad = entry_aad(&package, name);
            let ct = cipher
                .encrypt(XNonce::from_slice(&nonce), Payload { msg: &body, aad: &aad })
                .map_err(|_| Error::Invalid(format!("couldn't encrypt {name}")))?;
            entries.push(EntryInfo { name: name.clone(), offset, size: ct.len() as u64, plain: data.len() as u64, codec, nonce: B64.encode(nonce) });
            offset += ct.len() as u64;
            blobs.push(ct);
        }

        let knonce = random::<24>()?;
        let wrapped = aead(&key.key.0)
            .encrypt(XNonce::from_slice(&knonce), Payload { msg: &content.0, aad: &key_aad(&package) })
            .map_err(|_| Error::Invalid("couldn't seal the content key".into()))?;
        let header = Header {
            format: FORMAT,
            id: self.id.clone(),
            package,
            created,
            generator: self.generator.clone(),
            info,
            key: KeyInfo { alg: "xchacha20poly1305".into(), kid: key.kid.clone(), nonce: B64.encode(knonce), wrapped: B64.encode(wrapped) },
            entries,
        };
        let hjson = serde_json::to_vec(&header).map_err(|e| Error::Invalid(e.to_string()))?;
        if hjson.len() as u64 > MAX_HEADER as u64 {
            return Err(Error::Invalid("header too big".into()));
        }

        let tmp = path.with_extension("toki.tmp");
        {
            let mut out = std::io::BufWriter::new(File::create(&tmp)?);
            out.write_all(&MAGIC)?;
            out.write_all(&FORMAT.to_le_bytes())?;
            out.write_all(&0u16.to_le_bytes())?;
            out.write_all(&(hjson.len() as u32).to_le_bytes())?;
            out.write_all(&hjson)?;
            for b in &blobs {
                out.write_all(b)?;
            }
            out.flush()?;
            out.get_ref().sync_all()?;
        }
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        Ok(header)
    }
}

// ------------------------------------------------------------------ song folders

/// What [`pack_folder`] put in and left out.
#[derive(Debug, Default, Clone)]
pub struct PackReport {
    pub included: Vec<String>,
    /// Files in the folder a package doesn't carry (with the reason).
    pub skipped: Vec<(String, &'static str)>,
}

/// The files of a Toki song folder that go into a level package. Everything else (videos,
/// notes, publishing ids, caches) stays out.
pub fn packable(name: &str, audio: &str) -> std::result::Result<(), &'static str> {
    let lower = name.to_ascii_lowercase();
    if name.starts_with('.') || lower.ends_with(".part") || lower.ends_with(".tmp") {
        return Err("temporary / hidden file");
    }
    if name == audio {
        return Ok(());
    }
    const KNOWN: [&str; 16] = [
        "song.json", "easy.json", "normal.json", "hard.json", "expert.json", "ultra.json", "tutorial.json", "show.json",
        "lyrics.words.json", "cover.png", "cover.jpg", "loop.ogg", "credits.txt", doc::DOC_FILE,
        // A level script and its signatures (the game runs it only when both Toki keys signed it).
        "script.wasm", "script.sig",
    ];
    if KNOWN.contains(&name) || lower.ends_with(".lrc") {
        return Ok(());
    }
    // Pictures the level document's image layers show (anything else in the folder that is a
    // picture travels too: the editor lets you pick any of them).
    if [".png", ".jpg", ".jpeg"].iter().any(|e| lower.ends_with(e)) {
        return Ok(());
    }
    if [".mp4", ".mov", ".webm", ".mkv"].iter().any(|e| lower.ends_with(e)) {
        return Err("background videos aren't supported in packages yet");
    }
    Err("not used by the game")
}

/// Package a Toki song folder (song.json + the files the game reads) as `out`.
pub fn pack_folder(dir: &Path, id: &str, key: &LevelKey, generator: &str, created: u64, out: &Path) -> Result<(Header, PackReport)> {
    let song: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("song.json"))?).map_err(|e| Error::Invalid(format!("song.json: {e}")))?;
    let audio = song["audio"].as_str().filter(|a| valid_name(a)).ok_or_else(|| Error::Invalid("song.json names no audio file".into()))?.to_string();
    if !dir.join(&audio).is_file() {
        return Err(Error::Invalid(format!("the audio file {audio} is missing")));
    }
    let mut b = Builder::new(id, generator)?;
    b.info(Info {
        title: song["title"].as_str().unwrap_or_default().to_string(),
        artist: song["artist"].as_str().unwrap_or_default().to_string(),
        duration: song["duration"].as_f64().unwrap_or(0.0),
        bpm: song["bpm"].as_f64().unwrap_or(0.0),
        hue: song["hue"].as_f64().unwrap_or(0.0) as f32,
        difficulties: Vec::new(),
        ..Default::default()
    });
    let mut names: Vec<String> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
    names.sort();
    let mut report = PackReport::default();
    for name in names {
        match packable(&name, &audio) {
            Ok(()) if valid_name(&name) => {
                b.add(&name, std::fs::read(dir.join(&name))?)?;
                report.included.push(name);
            }
            Ok(()) => report.skipped.push((name, "file name can't go into a package")),
            Err(why) => report.skipped.push((name, why)),
        }
    }
    if !report.included.iter().any(|n| n.ends_with(".json") && ["easy", "normal", "hard", "expert", "ultra"].iter().any(|d| *n == format!("{d}.json"))) {
        return Err(Error::Invalid("the level has no chart".into()));
    }
    let header = b.write(out, key, created)?;
    Ok((header, report))
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("toki-level-test-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d.join("level.toki")
    }

    fn sample() -> Builder {
        let mut b = Builder::new("south-arcade-splitscreen", "test").unwrap();
        b.info(Info { title: "SplitScreen".into(), artist: "South Arcade".into(), ..Default::default() });
        let audio: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        b.add("audio.mp3", audio).unwrap();
        b.add("song.json", br#"{"title":"SplitScreen","artist":"South Arcade","audio":"audio.mp3","bpm":126.25,"offset":0.3875}"#.repeat(3)).unwrap();
        b.add("easy.json", br#"{"difficulty":"easy","notes":[{"t":1.0,"x":0.0}]}"#.to_vec()).unwrap();
        b.add("ultra.json", Vec::new()).unwrap();
        b
    }

    #[test]
    fn round_trip() {
        let key = LevelKey::generate("k1").unwrap();
        let p = tmp("rt");
        let b = sample();
        let h = b.write(&p, &key, 1).unwrap();
        assert_eq!(h.info.difficulties, vec!["easy", "ultra"]);
        assert!(is_package(&p));
        let pkg = Package::open(&p).unwrap();
        assert_eq!(pkg.header, h);
        let u = pkg.unlock(&Keyring(vec![LevelKey::generate("old").unwrap(), key.clone()])).unwrap();
        for (name, data) in &b.entries {
            assert_eq!(&u.read(name).unwrap(), data, "{name}");
        }
        assert_eq!(pkg.header.entry("song.json").unwrap().codec, Codec::Deflate);
        assert_eq!(pkg.header.entry("audio.mp3").unwrap().codec, Codec::None);
        u.verify_all().unwrap();
        assert!(matches!(u.read("missing.json"), Err(Error::NoEntry(_))));
    }

    #[test]
    fn plaintext_never_lands_in_the_file() {
        let key = LevelKey::generate("k1").unwrap();
        let p = tmp("plain");
        sample().write(&p, &key, 1).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        let data_start = 16 + u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let audio = &sample().entries[0].1;
        // No 32-byte run of the audio appears anywhere in the file.
        for w in audio.chunks(4096) {
            assert!(!bytes.windows(32).any(|x| x == &w[..32]));
        }
        assert!(!String::from_utf8_lossy(&bytes[data_start..]).contains("bpm"));
        assert!(!String::from_utf8_lossy(&bytes).contains(&key.to_text()));
    }

    #[test]
    fn wrong_key_and_tampering_fail() {
        let key = LevelKey::generate("k1").unwrap();
        let p = tmp("tamper");
        sample().write(&p, &key, 1).unwrap();
        let other = LevelKey::new("k1", [7u8; 32]).unwrap();
        assert!(matches!(Package::open(&p).unwrap().unlock(&Keyring(vec![other])), Err(Error::WrongKey(_))));
        assert!(matches!(Package::open(&p).unwrap().unlock(&Keyring(vec![LevelKey::generate("k2").unwrap()])), Err(Error::NoKey(_))));

        // Flip one byte of the audio ciphertext.
        let mut bytes = std::fs::read(&p).unwrap();
        let pkg = Package::open(&p).unwrap();
        let e = pkg.header.entry("audio.mp3").unwrap();
        let at = (pkg.data_start + e.offset + 100) as usize;
        bytes[at] ^= 1;
        std::fs::write(&p, &bytes).unwrap();
        let u = Package::open(&p).unwrap().unlock(&Keyring(vec![key.clone()])).unwrap();
        assert!(matches!(u.read("audio.mp3"), Err(Error::Damaged(_))));
        assert!(u.read("song.json").is_ok());
    }

    #[test]
    fn entries_cant_be_swapped() {
        let key = LevelKey::generate("k1").unwrap();
        let p = tmp("swap");
        sample().write(&p, &key, 1).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        let hlen = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let mut h: Header = serde_json::from_slice(&bytes[16..16 + hlen]).unwrap();
        // Point easy.json at song.json's data: authentication must catch it.
        let (a, b) = (h.entries.iter().position(|e| e.name == "easy.json").unwrap(), h.entries.iter().position(|e| e.name == "song.json").unwrap());
        let src = h.entries[b].clone();
        h.entries[a] = EntryInfo { name: "easy.json".into(), ..src };
        let hj = serde_json::to_vec(&h).unwrap();
        let mut out = bytes[..12].to_vec();
        out.extend_from_slice(&(hj.len() as u32).to_le_bytes());
        out.extend_from_slice(&hj);
        out.extend_from_slice(&bytes[16 + hlen..]);
        std::fs::write(&p, &out).unwrap();
        let u = Package::open(&p).unwrap().unlock(&Keyring(vec![key])).unwrap();
        assert!(matches!(u.read("easy.json"), Err(Error::Damaged(_))));
    }

    #[test]
    fn rejects_non_packages_and_bad_headers() {
        let p = tmp("zip");
        std::fs::write(&p, b"PK\x03\x04 definitely a zip").unwrap();
        assert!(matches!(Package::open(&p), Err(Error::NotAPackage)));
        assert!(!is_package(&p));

        let mut v = MAGIC.to_vec();
        v.extend_from_slice(&9u16.to_le_bytes());
        v.extend_from_slice(&[0, 0, 2, 0, 0, 0]);
        v.extend_from_slice(b"{}");
        std::fs::write(&p, &v).unwrap();
        assert!(matches!(Package::open(&p), Err(Error::NewerFormat(9))));

        let mut v = MAGIC.to_vec();
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&[0, 0, 0xff, 0xff, 0xff, 0x7f]);
        std::fs::write(&p, &v).unwrap();
        assert!(matches!(Package::open(&p), Err(Error::BadHeader(_))));

        // A truncated download: entries run past the end.
        let key = LevelKey::generate("k1").unwrap();
        let p2 = tmp("trunc");
        sample().write(&p2, &key, 1).unwrap();
        let bytes = std::fs::read(&p2).unwrap();
        std::fs::write(&p2, &bytes[..bytes.len() - 10]).unwrap();
        assert!(matches!(Package::open(&p2), Err(Error::BadHeader(_))));
    }

    #[test]
    fn packs_a_song_folder() {
        let dir = std::env::temp_dir().join(format!("toki-level-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("song.json"), r#"{"title":"T","artist":"A","audio":"audio.ogg","bpm":120.0,"offset":0.0,"hue":0.5}"#).unwrap();
        std::fs::write(dir.join("audio.ogg"), vec![1u8; 5000]).unwrap();
        std::fs::write(dir.join("hard.json"), r#"{"difficulty":"hard","notes":[]}"#).unwrap();
        std::fs::write(dir.join("Someone - Song.lrc"), "[00:01.00] hi").unwrap();
        std::fs::write(dir.join("video.mp4"), b"x").unwrap();
        std::fs::write(dir.join(".generated-cover-1.png"), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        let key = LevelKey::generate("k1").unwrap();
        let out = dir.join("out.toki");
        let (h, rep) = pack_folder(&dir, "a-t", &key, "test", 5, &out).unwrap();
        assert_eq!(rep.included, vec!["Someone - Song.lrc", "audio.ogg", "hard.json", "song.json"]);
        assert_eq!(rep.skipped.len(), 3);
        assert_eq!(h.info.difficulties, vec!["hard"]);
        assert_eq!(h.info.title, "T");
        let u = Package::open(&out).unwrap().unlock(&Keyring(vec![key])).unwrap();
        assert_eq!(u.read("audio.ogg").unwrap(), vec![1u8; 5000]);

        std::fs::remove_file(dir.join("hard.json")).unwrap();
        assert!(pack_folder(&dir, "a-t", &LevelKey::generate("k1").unwrap(), "t", 5, &out).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn packs_the_level_document_and_its_pictures() {
        let dir = std::env::temp_dir().join(format!("toki-level-doc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("song.json"), r#"{"title":"T","artist":"A","audio":"audio.ogg","bpm":120.0,"offset":0.0}"#).unwrap();
        std::fs::write(dir.join("audio.ogg"), vec![3u8; 3000]).unwrap();
        std::fs::write(dir.join("easy.json"), r#"{"difficulty":"easy","notes":[]}"#).unwrap();
        let mut d = doc::LevelDoc::new();
        d.layers.push(doc::Layer { id: "l1".into(), kind: doc::LayerKind::Image, asset: "Sky Art.png".into(), ..Default::default() });
        std::fs::write(dir.join(doc::DOC_FILE), d.to_json()).unwrap();
        // Not a real PNG, just bytes that must come back exactly.
        let png: Vec<u8> = (0..4000u32).map(|i| (i * 31 % 251) as u8).collect();
        std::fs::write(dir.join("Sky Art.png"), &png).unwrap();
        std::fs::write(dir.join("logo.JPG"), b"jpeg").unwrap();
        std::fs::write(dir.join(".cache.png"), b"x").unwrap();
        let key = LevelKey::generate("k1").unwrap();
        let out = dir.join("out.toki");
        let (_, rep) = pack_folder(&dir, "a-t", &key, "test", 5, &out).unwrap();
        assert_eq!(rep.included, vec!["Sky Art.png", "audio.ogg", "easy.json", "level.json", "logo.JPG", "song.json"]);
        assert_eq!(rep.skipped.len(), 1);
        let u = Package::open(&out).unwrap().unlock(&Keyring(vec![key])).unwrap();
        let back = doc::LevelDoc::parse(&u.read_string(doc::DOC_FILE).unwrap()).unwrap();
        assert_eq!(back, d);
        assert_eq!(u.read(&back.layers[0].asset).unwrap(), png);
        assert_eq!(u.header().entry("Sky Art.png").unwrap().codec, Codec::None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_ids_and_keys() {
        for bad in ["", "../x", "a/b", "a\\b", ".hidden", "c:x", "a..b"] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert!(valid_name("South Arcade - SplitScreen.lrc"));
        assert!(valid_id("south-arcade-splitscreen") && !valid_id("Bad Id") && !valid_id("../x"));
        assert!(Builder::new("UPPER", "t").is_err());
        let mut b = Builder::new("ok", "t").unwrap();
        assert!(b.add("../evil", vec![]).is_err());
        b.add("a.json", vec![]).unwrap();
        assert!(b.add("a.json", vec![]).is_err());

        let k = LevelKey::generate("rel-2026").unwrap();
        let back = LevelKey::parse(&k.to_text()).unwrap();
        assert_eq!(back.bytes(), k.bytes());
        assert_eq!(back.kid, "rel-2026");
        assert!(LevelKey::parse("nocolon").is_err());
        assert!(LevelKey::parse("k:AAAA").is_err());
        let ring = Keyring::parse(&format!("# level keys\n{}, {}  # newest first\n", k.to_text(), LevelKey::generate("b").unwrap().to_text())).unwrap();
        assert_eq!(ring.0.len(), 2);
        assert!(ring.find("b").is_some());
        assert!(!format!("{k:?}").contains(&k.to_text()[10..]));
    }

    #[test]
    fn header_carries_chart_attributes() {
        let notes: Vec<String> = (0..40).map(|i| format!(r#"{{"t":{},"kind":"{}"}}"#, i as f64 * 0.5, if i % 4 == 0 { "smash" } else { "tap" })).collect();
        let chart = format!(r#"{{"notes":[{}]}}"#, notes.join(","));
        let a = Attributes::of_chart(chart.as_bytes(), 20.0).unwrap();
        assert_eq!(a.notes, 40);
        assert_eq!(a.notes_per_second, 2.0);
        assert_eq!(a.peak_notes_per_second, 2.25);
        assert_eq!(a.tech, 0.25);
        assert_eq!(a.kinds["smash"], 10);
        let json = serde_json::to_value(&a).unwrap();
        assert!(json.get("notesPerSecond").is_some() && json.get("stamina").is_some());
        assert!(Attributes::of_chart(b"{}", 10.0).is_none());
    }
}
