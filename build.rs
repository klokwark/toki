//! Windows: embed the icon and version info into Toki.exe (other targets: nothing to do).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon/toki.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let core = version.split(['-', '+']).next().unwrap_or("0.0.0").to_string();
    let mut n: Vec<u32> = core.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    n.resize(3, 0);
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let ico = std::path::Path::new(&manifest).join("assets").join("icon").join("toki.ico");
    let ico = ico.to_string_lossy().replace('\\', "\\\\");
    let rc = format!(
        r#"1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "klokwark"
      VALUE "FileDescription", "Toki"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "toki"
      VALUE "LegalCopyright", "(c) 2026 Liliya - klokwark.com"
      VALUE "OriginalFilename", "Toki.exe"
      VALUE "ProductName", "Toki"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        a = n[0],
        b = n[1],
        c = n[2],
    );
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("toki.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap();
}
