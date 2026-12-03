//! Windows: `.toki` files and `euphonia://` links open with this Euphonia.exe (double-click,
//! "Open with", the website's "Play in Euphonia" buttons).
//!
//! Registered per user under HKCU\Software\Classes (no admin rights), checked at every start so
//! it follows the exe when it's moved. Windows then starts `Euphonia.exe "<file or link>"`, and
//! the game imports the level on its first frame / takes the link (main.rs, links.rs). Release
//! builds only: a debug build would point them at target\debug. The ProgId stays `Toki.Level`
//! (an internal name; changing it would leave the old one behind in every player's registry).

/// (key, value name (None = the key's default value), value).
const ENTRIES: [(&str, Option<&str>, Value); 8] = [
    (r"Software\Classes\.toki", None, Value::ProgId),
    (r"Software\Classes\Toki.Level", None, Value::Name),
    (r"Software\Classes\Toki.Level\DefaultIcon", None, Value::Icon),
    (r"Software\Classes\Toki.Level\shell\open\command", None, Value::Open),
    (r"Software\Classes\euphonia", None, Value::UrlName),
    (r"Software\Classes\euphonia", Some("URL Protocol"), Value::Empty),
    (r"Software\Classes\euphonia\DefaultIcon", None, Value::Icon),
    (r"Software\Classes\euphonia\shell\open\command", None, Value::Open),
];

#[derive(Clone, Copy)]
enum Value {
    ProgId,
    Name,
    Icon,
    Open,
    UrlName,
    Empty,
}

impl Value {
    fn text(self, exe: &str) -> String {
        match self {
            Value::ProgId => "Toki.Level".into(),
            Value::Name => "Euphonia level".into(),
            Value::Icon => format!("\"{exe}\",0"),
            Value::Open => format!("\"{exe}\" \"%1\""),
            Value::UrlName => "URL:Euphonia".into(),
            Value::Empty => String::new(),
        }
    }
}

#[cfg(windows)]
pub fn register() {
    if cfg!(debug_assertions) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy().to_string();
    let mut changed = false;
    for (key, name, value) in ENTRIES {
        let want = value.text(&exe);
        if reg::get(key, name).as_deref() != Some(want.as_str()) {
            if reg::set(key, name, &want) {
                changed = true;
            } else {
                elog!("[files] couldn't register .toki files ({key})");
                return;
            }
        }
    }
    if changed {
        reg::notify_changed();
        elog!("[files] .toki files now open with {exe}");
    }
}

#[cfg(windows)]
mod reg {
    use std::ffi::c_void;

    type Hkey = isize;
    // (HKEY)(ULONG_PTR)(LONG)0x80000001, sign-extended like the Windows headers do.
    const HKEY_CURRENT_USER: Hkey = 0x8000_0001u32 as i32 as isize;
    const REG_SZ: u32 = 1;
    const RRF_RT_REG_SZ: u32 = 0x2;
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegSetKeyValueW(key: Hkey, sub: *const u16, name: *const u16, kind: u32, data: *const c_void, len: u32) -> i32;
        fn RegGetValueW(key: Hkey, sub: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, a: *const c_void, b: *const c_void);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// A value of the key (`None`: its default value), if it's a string.
    pub fn get(key: &str, name: Option<&str>) -> Option<String> {
        let k = wide(key);
        let nm = name.map(wide);
        let np = nm.as_ref().map_or(std::ptr::null(), |n| n.as_ptr());
        let mut buf = vec![0u16; 2048];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: `buf` has `len` bytes; the API writes at most that and returns the size.
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), np, RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len) };
        if r != 0 {
            return None;
        }
        let n = (len as usize / 2).min(buf.len());
        let end = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    /// Set a value of the key (`None`: its default value), creating the key. True when it worked.
    pub fn set(key: &str, name: Option<&str>, value: &str) -> bool {
        let k = wide(key);
        let v = wide(value);
        let nm = name.map(wide);
        let np = nm.as_ref().map_or(std::ptr::null(), |n| n.as_ptr());
        // SAFETY: both strings are NUL-terminated UTF-16; the length is in bytes, NUL included.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), np, REG_SZ, v.as_ptr() as *const c_void, (v.len() * 2) as u32) == 0 }
    }

    /// Tell Explorer file types changed (icons and "Open with" refresh).
    pub fn notify_changed() {
        // SAFETY: documented call with no items (SHCNF_IDLIST = 0).
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
    }
}
