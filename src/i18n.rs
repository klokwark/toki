//! Languages: English, German, Russian, French, Spanish, Polish, Turkish, Japanese.
//!
//! Every text the game shows comes from `assets/lang/<area>/<code>.json`, looked up by key when
//! it's drawn, so switching the language changes everything at once (Settings → DISPLAY →
//! LANGUAGE; "" in settings.json = the system's language).
//!
//! * **Areas** split the strings so each part of the game owns its files: `core` (shared
//!   widgets, toasts, start-up, the language row), `menus` (title, song select, results,
//!   settings, friends, login, the pause menu, …) and `editor` (the Song Builder and the
//!   Studio). Keys start with their area: `menus.title.play`.
//! * **A file** is a flat JSON object: key → text, or key → `{"one": …, "few": …, "many": …,
//!   "other": …}` for counts (`tn!`, the language's own plural rules). `{name}` in a text is
//!   filled from the call's arguments (`t!(<key>, name = value)`; counts also get `{n}`).
//! * **English is complete**; a key missing in another language falls back to English, and a
//!   key missing everywhere shows as the key itself (and is logged once). Tests check that every
//!   key the code uses exists, that every language has every key, and that the `{…}` slots match.
//! * Texts shown in capitals are written in capitals in the files (Turkish `i` → `İ` is the
//!   translator's job, not `to_uppercase`'s).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

/// `t!("area.key")` → the text in the current language (`&'static str`);
/// `t!("area.key", name = value, …)` → a `String` with `{name}` filled in.
#[macro_export]
macro_rules! t {
    ($k:literal) => {
        $crate::i18n::tr($k)
    };
    ($k:literal, $($n:ident = $v:expr),+ $(,)?) => {
        $crate::i18n::trf($k, &[$((stringify!($n), ($v).to_string())),+])
    };
}

/// `tn!("area.key", count)` → the plural form for `count` (`{n}` is the count), with more
/// `name = value` arguments like `t!`.
#[macro_export]
macro_rules! tn {
    ($k:literal, $count:expr $(, $n:ident = $v:expr)* $(,)?) => {
        $crate::i18n::trn($k, ($count) as i64, &[("n", ($count).to_string()) $(, (stringify!($n), ($v).to_string()))*])
    };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    De,
    Ru,
    Fr,
    Es,
    Pl,
    Tr,
    Ja,
}

impl Lang {
    pub const ALL: [Lang; 8] = [Lang::En, Lang::De, Lang::Ru, Lang::Fr, Lang::Es, Lang::Pl, Lang::Tr, Lang::Ja];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
            Lang::Ru => "ru",
            Lang::Fr => "fr",
            Lang::Es => "es",
            Lang::Pl => "pl",
            Lang::Tr => "tr",
            Lang::Ja => "ja",
        }
    }

    /// The language's own name (the picker lists each language in itself).
    pub fn native(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::De => "Deutsch",
            Lang::Ru => "Русский",
            Lang::Fr => "Français",
            Lang::Es => "Español",
            Lang::Pl => "Polski",
            Lang::Tr => "Türkçe",
            Lang::Ja => "日本語",
        }
    }

    /// "de", "de-DE", "de_AT.UTF-8", "ja-JP", "jp" …
    pub fn from_code(c: &str) -> Option<Lang> {
        let base = c.split(['-', '_', '.', '@']).next().unwrap_or("").to_ascii_lowercase();
        let base = if base == "jp" { "ja".to_string() } else { base };
        Lang::ALL.into_iter().find(|l| l.code() == base)
    }

    fn index(self) -> usize {
        Lang::ALL.iter().position(|l| *l == self).unwrap_or(0)
    }

    /// Plural category of `n` in this language (CLDR rules for whole numbers).
    #[allow(dead_code)] // reached through `tn!`
    pub fn plural(self, n: i64) -> &'static str {
        let n = n.unsigned_abs();
        let (m10, m100) = (n % 10, n % 100);
        match self {
            Lang::Ja => "other",
            Lang::Fr => {
                if n <= 1 {
                    "one"
                } else {
                    "other"
                }
            }
            Lang::Ru => {
                if m10 == 1 && m100 != 11 {
                    "one"
                } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                    "few"
                } else {
                    "many"
                }
            }
            Lang::Pl => {
                if n == 1 {
                    "one"
                } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                    "few"
                } else {
                    "many"
                }
            }
            _ => {
                if n == 1 {
                    "one"
                } else {
                    "other"
                }
            }
        }
    }
}

// ---------------------------------------------------------------- the files

/// The areas, in lookup order (keys are unique across them).
pub const AREAS: [&str; 4] = ["core", "menus", "editor", "ui"];

macro_rules! area_files {
    ($area:literal) => {
        [
            include_str!(concat!("../assets/lang/", $area, "/en.json")),
            include_str!(concat!("../assets/lang/", $area, "/de.json")),
            include_str!(concat!("../assets/lang/", $area, "/ru.json")),
            include_str!(concat!("../assets/lang/", $area, "/fr.json")),
            include_str!(concat!("../assets/lang/", $area, "/es.json")),
            include_str!(concat!("../assets/lang/", $area, "/pl.json")),
            include_str!(concat!("../assets/lang/", $area, "/tr.json")),
            include_str!(concat!("../assets/lang/", $area, "/ja.json")),
        ]
    };
}

/// `FILES[area][language]` (Lang::ALL order), embedded in the binary.
pub const FILES: [[&str; 8]; 4] = [area_files!("core"), area_files!("menus"), area_files!("editor"), area_files!("ui")];

pub enum Entry {
    Text(&'static str),
    Plural(HashMap<&'static str, &'static str>),
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// One language's table, all areas merged. Parse errors are logged and skipped (tests keep
/// the files valid).
fn parse(l: Lang) -> HashMap<&'static str, Entry> {
    let mut out = HashMap::new();
    for (a, files) in AREAS.iter().zip(FILES.iter()) {
        let v: serde_json::Value = match serde_json::from_str(files[l.index()]) {
            Ok(v) => v,
            Err(e) => {
                elog!("[i18n] lang/{a}/{}.json: {e}", l.code());
                continue;
            }
        };
        for (k, v) in v.as_object().into_iter().flatten() {
            let e = match v {
                serde_json::Value::String(s) => Entry::Text(leak(s.clone())),
                serde_json::Value::Object(m) => Entry::Plural(m.iter().filter_map(|(f, s)| Some((leak(f.clone()), leak(s.as_str()?.to_string())))).collect()),
                _ => continue,
            };
            out.insert(leak(k.clone()), e);
        }
    }
    out
}

pub fn table(l: Lang) -> &'static HashMap<&'static str, Entry> {
    static TABLES: [OnceLock<HashMap<&'static str, Entry>>; 8] = [const { OnceLock::new() }; 8];
    TABLES[l.index()].get_or_init(|| parse(l))
}

// ---------------------------------------------------------------- the current language

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Lang {
    Lang::ALL[(CURRENT.load(Ordering::Relaxed) as usize).min(7)]
}

pub fn set(l: Lang) {
    CURRENT.store(l.index() as u8, Ordering::Relaxed);
}

/// The system's language when it's one of ours, else English.
pub fn detect() -> Lang {
    // QA: TOKI_LANG=ja shows the game in that language without touching settings.json.
    if let Some(l) = std::env::var("TOKI_LANG").ok().and_then(|c| Lang::from_code(&c)) {
        return l;
    }
    sys_locale::get_locales().find_map(|c| Lang::from_code(&c)).unwrap_or(Lang::En)
}

/// Apply the setting: a language code, or "" for the system's language.
pub fn apply(setting: &str) {
    let qa = std::env::var("TOKI_LANG").ok().and_then(|c| Lang::from_code(&c));
    set(qa.or_else(|| Lang::from_code(setting)).unwrap_or_else(detect));
}

/// Capitals the way the current language writes them: Turkish `i` → `İ`, `ı` → `I`. Use it
/// instead of `to_uppercase` on any text that came from `t!` or from the player.
#[allow(dead_code)] // used as the menus and the editor move to t!
pub fn upper(s: &str) -> String {
    upper_in(current(), s)
}

fn upper_in(l: Lang, s: &str) -> String {
    if l == Lang::Tr {
        s.chars().map(|c| match c {
            'i' => "İ".to_string(),
            'ı' => "I".to_string(),
            c => c.to_uppercase().to_string(),
        }).collect()
    } else {
        s.to_uppercase()
    }
}

/// Japanese is on: no letter case, no italics, no wide tracking, line breaks between any two
/// characters (text drawing checks this; layouts may too).
#[allow(dead_code)] // used by the text renderer and layouts as they learn Japanese
pub fn cjk() -> bool {
    current() == Lang::Ja
}

// ---------------------------------------------------------------- lookups

fn missing(key: &str) -> &'static str {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = seen.iter().find(|k| **k == key) {
        return k;
    }
    elog!("[i18n] missing text {key}");
    let k = leak(key.to_string());
    seen.push(k);
    k
}

fn text_in(l: Lang, key: &str) -> Option<&'static str> {
    match table(l).get(key)? {
        Entry::Text(s) => Some(s),
        Entry::Plural(m) => m.get("other").or_else(|| m.values().next()).copied(),
    }
}

/// The text for `key` in the current language (English when it has none).
pub fn tr(key: &str) -> &'static str {
    text_in(current(), key).or_else(|| text_in(Lang::En, key)).unwrap_or_else(|| missing(key))
}

#[allow(dead_code)] // reached through `t!(key, name = value)` and `tn!`
fn fill(text: &str, args: &[(&str, String)]) -> String {
    let mut s = text.to_string();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// `tr` with `{name}` slots filled.
#[allow(dead_code)] // reached through `t!(key, name = value)`
pub fn trf(key: &str, args: &[(&str, String)]) -> String {
    fill(tr(key), args)
}

/// The plural form of `key` for `n` (falls back to "other", then any form, then English).
#[allow(dead_code)] // reached through `tn!`
pub fn trn(key: &str, n: i64, args: &[(&str, String)]) -> String {
    let pick = |l: Lang| -> Option<&'static str> {
        match table(l).get(key)? {
            Entry::Text(s) => Some(*s),
            Entry::Plural(m) => m.get(l.plural(n)).or_else(|| m.get("other")).or_else(|| m.get("many")).or_else(|| m.values().next()).copied(),
        }
    };
    let text = pick(current()).or_else(|| pick(Lang::En)).unwrap_or_else(|| missing(key));
    fill(text, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(s: &str) -> Vec<String> {
        let mut v: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(a, _)| a.to_string())).collect();
        v.sort();
        v
    }

    fn texts(e: &Entry) -> Vec<&'static str> {
        match e {
            Entry::Text(s) => vec![*s],
            Entry::Plural(m) => m.values().copied().collect(),
        }
    }

    #[test]
    fn files_parse_and_match_english() {
        let en = table(Lang::En);
        for l in Lang::ALL {
            for (a, files) in AREAS.iter().zip(FILES.iter()) {
                let v: serde_json::Value = serde_json::from_str(files[l.index()]).unwrap_or_else(|e| panic!("lang/{a}/{}.json: {e}", l.code()));
                assert!(v.is_object(), "lang/{a}/{}.json is not an object", l.code());
                for k in v.as_object().unwrap().keys() {
                    assert!(k.starts_with(&format!("{a}.")), "lang/{a}/{}.json: {k} doesn't start with {a}.", l.code());
                }
            }
            for (k, e) in table(l) {
                let base = en.get(k).unwrap_or_else(|| panic!("{}: {k} isn't in English", l.code()));
                let want = slots(texts(base)[0]);
                for t in texts(e) {
                    let mut got = slots(t);
                    got.retain(|s| s != "n");
                    let mut w = want.clone();
                    w.retain(|s| s != "n");
                    assert_eq!(got, w, "{}: {k}: the {{…}} slots differ from English", l.code());
                }
            }
        }
    }

    #[test]
    fn every_language_is_complete() {
        let en = table(Lang::En);
        for l in Lang::ALL {
            let t = table(l);
            let missing: Vec<&&str> = en.keys().filter(|k| !t.contains_key(**k)).collect();
            assert!(missing.is_empty(), "{} is missing {} texts, e.g. {:?}", l.code(), missing.len(), &missing[..missing.len().min(5)]);
        }
    }

    #[test]
    fn every_key_the_code_uses_exists() {
        let en = table(Lang::En);
        let mut bad = Vec::new();
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap_or_default();
            for pat in ["t!(\"", "tn!(\"", "tr(\""] {
                for part in src.split(pat).skip(1) {
                    let key = part.split('"').next().unwrap_or("");
                    if AREAS.iter().any(|a| key.starts_with(&format!("{a}."))) && !en.contains_key(key) {
                        bad.push(format!("{}: {key}", f.display()));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "keys used in the code but not in English:\n{}", bad.join("\n"));
    }

    #[test]
    fn plural_rules() {
        assert_eq!(Lang::Ru.plural(1), "one");
        assert_eq!(Lang::Ru.plural(3), "few");
        assert_eq!(Lang::Ru.plural(5), "many");
        assert_eq!(Lang::Ru.plural(11), "many");
        assert_eq!(Lang::Ru.plural(21), "one");
        assert_eq!(Lang::Ru.plural(22), "few");
        assert_eq!(Lang::Pl.plural(1), "one");
        assert_eq!(Lang::Pl.plural(22), "few");
        assert_eq!(Lang::Pl.plural(21), "many");
        assert_eq!(Lang::Fr.plural(0), "one");
        assert_eq!(Lang::En.plural(0), "other");
        assert_eq!(Lang::Ja.plural(1), "other");
    }

    #[test]
    fn turkish_capitals() {
        assert_eq!(upper_in(Lang::Tr, "istanbul ılık"), "İSTANBUL ILIK");
        assert_eq!(upper_in(Lang::En, "istanbul"), "ISTANBUL");
    }

    #[test]
    fn codes() {
        assert_eq!(Lang::from_code("de_AT.UTF-8"), Some(Lang::De));
        assert_eq!(Lang::from_code("ja-JP"), Some(Lang::Ja));
        assert_eq!(Lang::from_code("jp"), Some(Lang::Ja));
        assert_eq!(Lang::from_code("pt-BR"), None);
    }
}
