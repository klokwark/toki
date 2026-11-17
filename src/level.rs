//! Level packages (`.toki`, format in `crates/toki-level`, docs/LEVEL_FORMAT.md) in the game.
//!
//! A package holds a whole level (audio, charts, show, lyrics, cover) encrypted; this build
//! carries the level key(s) to open it, so packages play offline and can be passed around
//! (drop one on the window, or put it in a songs folder). The decrypted media only ever lives
//! in memory: nothing in the game writes it back to disk (recording refuses packages, the Song
//! Builder doesn't list them).
//!
//! Where the keys come from:
//!   * baked in at build time from `TOKI_LEVEL_KEYS` (build.rs; CI sets it from a secret);
//!   * on the dev machine only, also the Toki Editor's key file
//!     (`<config dir>/Toki Editor/level-keys.txt`), so local builds open freshly exported
//!     packages without rebuilding with the variable.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub use toki_level::{Error, Keyring, LevelKey, Package, Unlocked, EXT};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/level_keys.rs"));
}

/// The level keys this build can use (computed once).
pub fn keyring() -> &'static Keyring {
    static RING: OnceLock<Keyring> = OnceLock::new();
    RING.get_or_init(|| {
        let mut keys = Vec::new();
        for (kid, masked, mask) in embedded::LEVEL_KEYS {
            let mut k = [0u8; 32];
            for i in 0..32 {
                k[i] = masked[31 - i] ^ mask[i];
            }
            if let Ok(key) = LevelKey::new(kid, k) {
                keys.push(key);
            }
        }
        if crate::dev::dev_machine() {
            if let Ok(text) = std::fs::read_to_string(editor_key_file()) {
                match Keyring::parse(&text) {
                    Ok(r) => {
                        for k in r.0 {
                            if !keys.iter().any(|e: &LevelKey| e.kid == k.kid) {
                                keys.push(k);
                            }
                        }
                    }
                    Err(e) => elog!("[levels] editor key file: {e}"),
                }
            }
        }
        if keys.is_empty() {
            elog!("[levels] this build has no level key: .toki packages can't be opened");
        }
        Keyring(keys)
    })
}

/// Where the Toki Editor keeps the level keys it seals packages with.
pub fn editor_key_file() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Toki Editor").join("level-keys.txt")
}

/// Can this build open packages sealed with `kid`? (The song sync skips levels it can't.)
pub fn can_open(kid: &str) -> bool {
    keyring().find(kid).is_some()
}

/// Downloaded and imported packages: `<data>/levels/<id>.toki`.
pub fn levels_dir() -> PathBuf {
    let d = crate::song::data_dir().join("levels");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Per-level scratch folder (generated cover art etc.; never media).
pub fn cache_dir(id: &str) -> PathBuf {
    crate::song::data_dir().join("levels").join("cache").join(id)
}

pub fn is_package_path(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXT)) && p.is_file()
}

static FORBIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Recording mode (`--record`) writes the game's audio to a file, so packages are off limits
/// for the whole run: they don't even show up in the library.
pub fn forbid_packages() {
    FORBIDDEN.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Open and unlock a package (header + content key; entries are read on demand).
pub fn open(path: &Path) -> Result<Unlocked, Error> {
    if FORBIDDEN.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(Error::Invalid("level packages can't be used while recording".into()));
    }
    Package::open(path)?.unlock(keyring())
}

/// Why song select shows a package greyed out instead of playing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Made for a newer Toki: a newer format, or sealed with a level key this build doesn't carry.
    Update,
    /// Damaged, modified, or missing parts.
    Damaged,
}

impl Lock {
    pub fn message(self) -> &'static str {
        match self {
            Lock::Update => "UPDATE TOKI TO PLAY THIS LEVEL",
            Lock::Damaged => "THIS LEVEL FILE IS DAMAGED",
        }
    }
}

/// For a package this build couldn't load: why, its level id and what the (unencrypted) header
/// says about it. None for files that aren't level packages at all, and while recording.
pub fn diagnose(path: &Path) -> Option<(Lock, String, toki_level::Info)> {
    if FORBIDDEN.load(std::sync::atomic::Ordering::SeqCst) {
        return None;
    }
    match Package::open(path) {
        Ok(p) => {
            let lock = match p.unlock(keyring()) {
                Err(Error::NoKey(_)) | Err(Error::NewerFormat(_)) => Lock::Update,
                // Unlocks, but the level inside is incomplete (load_package said why).
                _ => Lock::Damaged,
            };
            Some((lock, p.header.id.clone(), p.header.info.clone()))
        }
        Err(Error::NewerFormat(_)) => {
            // The header may have changed shape too: go by the file name.
            let stem = path.file_stem()?.to_string_lossy().to_string();
            Some((Lock::Update, stem.clone(), toki_level::Info { title: stem, ..Default::default() }))
        }
        Err(_) => None,
    }
}

/// The package id inside `path`, without unlocking (cheap: reads the header only).
pub fn package_id(path: &Path) -> Option<String> {
    Package::open(path).ok().map(|p| p.header.package)
}

/// A level someone handed over (dropped on the window / opened with the game): check it opens,
/// then copy it to `<data>/levels/<id>.toki` (replacing an older build of the same level).
/// Returns "Artist - Title".
pub fn import_file(src: &Path) -> Result<String, String> {
    let u = open(src).map_err(|e| e.to_string())?;
    let h = u.header();
    let label = format!("{} - {}", h.info.artist, h.info.title);
    let dest = levels_dir().join(format!("{}.{EXT}", h.id));
    if std::fs::canonicalize(src).ok() == std::fs::canonicalize(&dest).ok() {
        return Ok(label);
    }
    if package_id(&dest).as_deref() == Some(h.package.as_str()) {
        return Ok(label);
    }
    let tmp = dest.with_extension("toki.part");
    std::fs::copy(src, &tmp).map_err(|e| format!("can't copy the level: {e}"))?;
    std::fs::rename(&tmp, &dest).map_err(|e| format!("can't copy the level: {e}"))?;
    Ok(label)
}

/// Same for a dropped file that only arrived as bytes (some platforms don't give a path).
pub fn import_bytes(name: &str, bytes: &[u8]) -> Result<String, String> {
    if !toki_level::is_package_bytes(bytes) {
        return Err(format!("{name} is not a Toki level"));
    }
    let tmp = levels_dir().join(format!(".incoming-{}.{EXT}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    let r = import_file(&tmp);
    let _ = std::fs::remove_file(&tmp);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_keys_unmask() {
        // Whatever the build has, every embedded key must come back as a valid key.
        assert_eq!(keyring().0.len() >= embedded::LEVEL_KEYS.len(), true);
    }
}
