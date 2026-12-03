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

/// Levels a player handed over (opened with the game, dropped on the window): player levels,
/// listed with the player maps. Official levels sit in `levels_dir` itself, where the official
/// catalog downloads them.
pub fn imported_dir() -> PathBuf {
    let d = levels_dir().join("imported");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Is the level `id` one the player handed over (in `imported_dir`)? Those aren't on
/// tokigame.com under that id: their scores stay local.
pub fn is_imported(id: &str) -> bool {
    toki_level::valid_id(id) && levels_dir().join("imported").join(format!("{id}.{EXT}")).is_file()
}

/// Per-level scratch folder (generated cover art etc.; never media).
pub fn cache_dir(id: &str) -> PathBuf {
    crate::song::data_dir().join("levels").join("cache").join(id)
}

pub fn is_package_path(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXT)) && p.is_file()
}

/// Files the OS asked the game to open (double-click, "Open with", the command line). The
/// game imports them on its next frame, with a message (`App::take_dropped_levels`).
static OPENED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

pub fn queue_open(p: PathBuf) {
    OPENED.lock().unwrap_or_else(|e| e.into_inner()).push(p);
}

pub fn take_opened() -> Vec<PathBuf> {
    std::mem::take(&mut *OPENED.lock().unwrap_or_else(|e| e.into_inner()))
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
        return Err(Error::Invalid(t!("core.level.recording").into()));
    }
    Package::open(path)?.unlock(keyring())
}

/// Why song select shows a package greyed out instead of playing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Made for a newer Toki: a newer format, or sealed with a level key this build doesn't carry.
    Update,
    /// Claims one of our level keys but doesn't open with it: forged, or made by someone else.
    Invalid,
    /// Damaged, modified, or missing parts.
    Damaged,
}

impl Lock {
    /// As song select shows it (capitals).
    pub fn message(self) -> &'static str {
        match self {
            Lock::Update => t!("core.level.lock_update"),
            Lock::Invalid => t!("core.level.lock_invalid"),
            Lock::Damaged => t!("core.level.lock_damaged"),
        }
    }

    /// The same inside a sentence ("… can't be played: <reason>").
    pub fn reason(self) -> &'static str {
        match self {
            Lock::Update => t!("core.level.why_update"),
            Lock::Invalid => t!("core.level.why_invalid"),
            Lock::Damaged => t!("core.level.why_damaged"),
        }
    }

    /// Why `unlock` failed, as song select shows it.
    fn of(e: &Error) -> Lock {
        match e {
            Error::NoKey(_) | Error::NewerFormat(_) => Lock::Update,
            Error::WrongKey(_) => Lock::Invalid,
            _ => Lock::Damaged,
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
                Err(e) => Lock::of(&e),
                // Unlocks, but the level inside is incomplete (load_package said why).
                Ok(_) => Lock::Damaged,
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

/// A level someone handed over (dropped on the window, opened with the game, double-clicked).
pub struct Imported {
    /// "Artist - Title".
    pub label: String,
    /// Set when it went into the library but can't be played (shown greyed out, with why).
    pub lock: Option<Lock>,
}

/// Copy a level someone handed over into the library, replacing an older build of the same
/// level. It's a player level (`<data>/levels/imported/<id>.toki`, listed with the player maps)
/// unless the official catalog lists its id (`official`: what tokigame.com's catalog says, None
/// while it isn't loaded); then it goes with the official levels (`<data>/levels/<id>.toki`).
/// A real package this build can't open (newer key, invalid signature, damaged) still goes in,
/// greyed out with the reason, unless it would replace a copy that plays.
pub fn import_file(src: &Path, official: &dyn Fn(&str) -> Option<bool>) -> Result<Imported, String> {
    if FORBIDDEN.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(t!("core.level.recording").into());
    }
    let p = Package::open(src).map_err(|e| e.to_string())?;
    // A package the player hands over always goes in, whatever song it is: the song lists
    // (unlicensed / test-build songs, testbuild.rs) only limit what Toki itself ships and offers.
    let h = &p.header;
    let lock = p.unlock(keyring()).err().map(|e| Lock::of(&e));
    let label = format!("{} - {}", h.info.artist, h.info.title);
    let file = format!("{}.{EXT}", h.id);
    let is_official = official(&h.id);
    let dest = if is_official == Some(true) { levels_dir().join(&file) } else { imported_dir().join(&file) };
    if lock.is_some() && dest.is_file() && open(&dest).is_ok() {
        return Err(t!("core.level.already_have", level = &label, reason = lock.map(|l| l.reason()).unwrap_or_default()));
    }
    // Before imports had their own folder they went in with the official levels, where the
    // library lists them as official. A copy there the catalog doesn't confirm goes: if it was
    // an official download after all, the next catalog sync brings it back.
    if is_official != Some(true) {
        let old = levels_dir().join(&file);
        if old.is_file() && std::fs::canonicalize(&old).ok() != std::fs::canonicalize(src).ok() {
            let _ = std::fs::remove_file(&old);
        }
    }
    let done = Imported { label, lock };
    if std::fs::canonicalize(src).ok() == std::fs::canonicalize(&dest).ok() {
        return Ok(done);
    }
    if package_id(&dest).as_deref() == Some(h.package.as_str()) {
        return Ok(done);
    }
    let tmp = dest.with_extension("toki.part");
    std::fs::copy(src, &tmp).map_err(|e| t!("core.level.cant_copy", error = e))?;
    std::fs::rename(&tmp, &dest).map_err(|e| t!("core.level.cant_copy", error = e))?;
    Ok(done)
}

/// Same for a dropped file that only arrived as bytes (some platforms don't give a path).
pub fn import_bytes(name: &str, bytes: &[u8], official: &dyn Fn(&str) -> Option<bool>) -> Result<Imported, String> {
    if !toki_level::is_package_bytes(bytes) {
        return Err(t!("core.level.not_a_level", file = name));
    }
    let tmp = levels_dir().join(format!(".incoming-{}.{EXT}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    let r = import_file(&tmp, official);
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
