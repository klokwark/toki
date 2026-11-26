//! UNSEAL a level package back into a song folder (dev machines only): every entry of the
//! `.toki` is written into a new folder in the library's songs folder, so the Studio can edit
//! it like any song.
//!
//! Packages exist so their music isn't handed out as files: anyone can turn dev mode on (an
//! empty `dev-console` file), so dev mode alone isn't enough. Only someone who has the Toki
//! Editor's keys (`crate::level::editor_key_file()`, the file the editor seals with) and the
//! very key this package was sealed with may unseal it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::song::{Library, SongEntry};

/// The key ids in the Toki Editor's key file (read again at most every two seconds: the pane
/// asks every frame).
fn editor_kids() -> Vec<String> {
    static CACHE: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, kids)) = c.as_ref() {
        if at.elapsed() < Duration::from_secs(2) {
            return kids.clone();
        }
    }
    let kids: Vec<String> = std::fs::read_to_string(crate::level::editor_key_file())
        .ok()
        .and_then(|t| toki_level::Keyring::parse(&t).ok())
        .map(|r| r.0.into_iter().map(|k| k.kid).collect())
        .unwrap_or_default();
    *c = Some((Instant::now(), kids.clone()));
    kids
}

/// Whether this song is a package the person at this machine may unseal: a dev machine AND the
/// Toki Editor's key file holds the key the package was sealed with.
pub fn allowed(e: &SongEntry) -> bool {
    let Some(p) = &e.pkg else { return false };
    crate::dev::dev_machine() && editor_kids().iter().any(|k| *k == p.header().key.kid)
}

/// The first of `<id>`, `<id>-2`, `<id>-3`… with no folder in `root` and no song of that id.
fn free_name(root: &Path, id: &str, taken: &dyn Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| if n == 1 { id.to_string() } else { format!("{id}-{n}") })
        .find(|n| !root.join(n).exists() && !taken(n))
        .unwrap_or_else(|| id.to_string())
}

/// Writes every entry of the package into a new folder `root/name` (through a hidden temporary
/// folder, so a failure leaves nothing half-written); returns the folder.
fn write_folder(p: &crate::level::Unlocked, root: &Path, name: &str) -> Result<PathBuf, String> {
    let dest = root.join(name);
    let tmp = root.join(format!(".{name}.unsealing"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|err| format!("{}: {err}", tmp.display()))?;
    let write = || -> Result<(), String> {
        for n in p.header().names() {
            // Entry names are plain file names (the format refuses anything else); check anyway.
            if !toki_level::valid_name(n) {
                return Err(format!("unsafe entry name {n:?}"));
            }
            let data = p.read(n).map_err(|err| format!("{n}: {err}"))?;
            std::fs::write(tmp.join(n), data).map_err(|err| format!("{n}: {err}"))?;
        }
        Ok(())
    };
    if let Err(err) = write().and_then(|_| std::fs::rename(&tmp, &dest).map_err(|err| format!("{}: {err}", dest.display()))) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(err);
    }
    Ok(dest)
}

/// Unseals `e` into the library's songs folder and rescans; returns the new song's id. The
/// folder is `<id>` unless that name is taken (or the package would hide it from the
/// library), else `<id>-2`, `<id>-3`…
pub fn unseal(lib: &mut Library, e: &SongEntry) -> Result<String, String> {
    if !allowed(e) {
        return Err("not allowed on this machine".into());
    }
    let root = lib.import_root.clone();
    let Some(p) = &e.pkg else { return Err("not a level package".into()) };
    let name = free_name(&root, &e.id, &|n| n != e.id && lib.find(n).is_some());
    let dir = write_folder(p, &root, &name)?;
    elog!("[builder] unsealed {} into {}", e.id, dir.display());
    lib.rescan();
    let is_folder = |lib: &Library, id: &str| lib.find(id).is_some_and(|s| s.pkg.is_none() && s.dir == dir);
    if is_folder(lib, &name) {
        return Ok(name);
    }
    // The package (same id, read first) hides the folder: give the folder its own id.
    let other = free_name(&root, &e.id, &|n| lib.find(n).is_some());
    let moved = root.join(&other);
    std::fs::rename(&dir, &moved).map_err(|err| format!("{}: {err}", moved.display()))?;
    lib.rescan();
    if lib.find(&other).is_some_and(|s| s.pkg.is_none()) {
        Ok(other)
    } else {
        Err(format!("{} isn't in the library after the rescan", moved.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_names_count_up() {
        let dir = std::env::temp_dir().join(format!("toki-unseal-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(dir.join("song"));
        assert_eq!(free_name(&dir, "song", &|_| false), "song-2");
        assert_eq!(free_name(&dir, "other", &|_| false), "other");
        assert_eq!(free_name(&dir, "other", &|n| n == "other"), "other-2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A sealed package comes back out as the same files.
    #[test]
    fn unsealed_files_match_the_package() {
        let dir = std::env::temp_dir().join(format!("toki-unseal-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = toki_level::LevelKey::generate("t1").unwrap();
        let files = [("song.json", b"{\"title\":\"T\"}".to_vec()), ("audio.mp3", vec![7u8; 5000]), ("hard.json", b"{}".to_vec())];
        let mut b = toki_level::Builder::new("unseal-test", "test").unwrap();
        for (n, d) in &files {
            b.add(n, d.clone()).unwrap();
        }
        let pkg = dir.join("unseal-test.toki");
        b.write(&pkg, &key, 0).unwrap();
        let u = toki_level::Package::open(&pkg).unwrap().unlock(&toki_level::Keyring(vec![key])).unwrap();
        let out = write_folder(&u, &dir, "unseal-test").unwrap();
        for (n, d) in &files {
            assert_eq!(std::fs::read(out.join(n)).unwrap(), *d, "{n}");
        }
        assert!(!dir.join(".unseal-test.unsealing").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
