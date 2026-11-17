//! Command-line packer (the Toki Editor does the same from its Build menu):
//!
//! ```text
//! cargo run -p toki-level --example toki-pack -- keygen <kid>          # a new level key
//! cargo run -p toki-level --example toki-pack -- pack <song folder> [out.toki] [--id <level id>]
//! cargo run -p toki-level --example toki-pack -- info <level.toki>
//! ```
//!
//! `pack` seals with the key in `TOKI_LEVEL_KEY` (`<kid>:<base64>`), or else the first key in
//! the Toki Editor's key file (`<config dir>/Toki Editor/level-keys.txt`). Keys are secrets:
//! keep them out of repositories, chats and logs.

use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("keygen") => keygen(args.get(1).map(String::as_str).unwrap_or("k1")),
        Some("pack") if args.len() >= 2 => pack(&args[1..]),
        Some("info") if args.len() >= 2 => info(Path::new(&args[1])),
        _ => Err("usage: toki-pack keygen <kid> | pack <song folder> [out.toki] [--id <id>] | info <level.toki>".into()),
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn keygen(kid: &str) -> Result<(), String> {
    let k = toki_level::LevelKey::generate(kid).map_err(|e| e.to_string())?;
    println!("{}", k.to_text());
    eprintln!("(a new level key: add it to the TOKI_LEVEL_KEYS secret and the editor; never commit it)");
    Ok(())
}

fn key() -> Result<toki_level::LevelKey, String> {
    if let Ok(t) = std::env::var("TOKI_LEVEL_KEY") {
        return toki_level::LevelKey::parse(&t).map_err(|e| e.to_string());
    }
    let file = dirs_config().join("Toki Editor").join("level-keys.txt");
    let text = std::fs::read_to_string(&file).map_err(|_| format!("no key: set TOKI_LEVEL_KEY or create {}", file.display()))?;
    toki_level::Keyring::parse(&text).map_err(|e| e.to_string())?.0.into_iter().next().ok_or_else(|| "the key file is empty".to_string())
}

fn dirs_config() -> PathBuf {
    // Same places as `dirs::config_dir()` (kept dependency-free for this example).
    if cfg!(target_os = "macos") {
        std::env::var("HOME").map(|h| PathBuf::from(h).join("Library/Application Support")).unwrap_or_default()
    } else if cfg!(windows) {
        std::env::var("APPDATA").map(PathBuf::from).unwrap_or_default()
    } else {
        std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".config")).unwrap_or_default())
    }
}

fn pack(args: &[String]) -> Result<(), String> {
    let dir = PathBuf::from(&args[0]);
    let id = match args.iter().position(|a| a == "--id") {
        Some(i) => args.get(i + 1).cloned().ok_or("--id needs a value")?,
        None => dir.file_name().map(|n| n.to_string_lossy().to_lowercase()).ok_or("bad folder")?,
    };
    let out = args.get(1).filter(|a| !a.starts_with("--")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("{id}.toki")));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let k = key()?;
    let (h, rep) = toki_level::pack_folder(&dir, &id, &k, concat!("toki-pack ", env!("CARGO_PKG_VERSION")), now, &out).map_err(|e| e.to_string())?;
    toki_level::Package::open(&out).and_then(|p| p.unlock(&toki_level::Keyring(vec![k]))).and_then(|u| u.verify_all()).map_err(|e| format!("verify: {e}"))?;
    for (n, why) in &rep.skipped {
        eprintln!("  skipped {n}: {why}");
    }
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    println!("{} ({} files, {:.1} MB, package {}, key {})", out.display(), rep.included.len(), size as f64 / 1e6, h.package, h.key.kid);
    Ok(())
}

fn info(p: &Path) -> Result<(), String> {
    let pkg = toki_level::Package::open(p).map_err(|e| e.to_string())?;
    let h = &pkg.header;
    println!("{} - {}  [{}]", h.info.artist, h.info.title, h.id);
    println!("package {}  key {}  format {}  by {}", h.package, h.key.kid, h.format, h.generator);
    for e in &h.entries {
        println!("  {:<40} {:>10} bytes  ({:?})", e.name, e.plain, e.codec);
    }
    Ok(())
}
