// The UI files are embedded into the executable (src/assets.rs). They are produced by
// `npm run build`; fail early with a clear message instead of a cryptic include_bytes! error,
// and refuse a web/dist that is partial or differs from what it is copied from (a stale or hand-edited copy).
use std::path::Path;

/// (source, file in web/dist): the same list as scripts/copy-assets.mjs.
const FILES: &[(&str, &str)] = &[
    ("node_modules/@xterm/xterm/lib/xterm.js", "xterm.js"),
    ("node_modules/@xterm/xterm/css/xterm.css", "xterm.css"),
    ("node_modules/@xterm/addon-fit/lib/addon-fit.js", "addon-fit.js"),
    ("node_modules/@xterm/addon-serialize/lib/addon-serialize.js", "addon-serialize.js"),
    ("node_modules/@xterm/addon-unicode11/lib/addon-unicode11.js", "addon-unicode11.js"),
    ("node_modules/@xterm/addon-unicode-graphemes/lib/addon-unicode-graphemes.js", "addon-unicode-graphemes.js"),
    ("web/index.html", "index.html"),
    ("web/app.js", "app.js"),
];

/// The application manifest: runs as the user who starts it (never asks for elevation), declares Windows 10/11, per-monitor DPI
/// awareness (v2) and long paths.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity type="win32" name="HUDshell" version="0.0.0.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>
"#;

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// One node of a version resource: length, value length, type, key, then the value and the children, each 4-byte aligned.
fn ver_node(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    v.extend(value_len.to_le_bytes());
    v.extend(u16::from(text).to_le_bytes());
    v.extend(utf16z(key));
    pad4(&mut v);
    v.extend(value);
    for c in children {
        pad4(&mut v);
        v.extend(c);
    }
    let len = v.len() as u16;
    v[0..2].copy_from_slice(&len.to_le_bytes());
    v
}

fn ver_string(key: &str, val: &str) -> Vec<u8> {
    let bytes = utf16z(val);
    ver_node(key, &bytes, (bytes.len() / 2) as u16, true, &[])
}

/// One entry of a .res file (type and name as numeric ids, US English).
fn res_entry(kind: u16, id: u16, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend((data.len() as u32).to_le_bytes());
    v.extend(32u32.to_le_bytes());
    v.extend([0xFF, 0xFF]);
    v.extend(kind.to_le_bytes());
    v.extend([0xFF, 0xFF]);
    v.extend(id.to_le_bytes());
    v.extend(0u32.to_le_bytes()); // data version
    v.extend(0x1030u16.to_le_bytes()); // moveable, pure, discardable
    v.extend(0x0409u16.to_le_bytes());
    v.extend(0u32.to_le_bytes()); // version
    v.extend(0u32.to_le_bytes()); // characteristics
    v.extend(data);
    pad4(&mut v);
    v
}

/// A compiled resource file with the version information and the manifest, written without the resource compiler (which is not always
/// on the PATH), and handed to the linker.
fn write_resources() {
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let n: Vec<u16> = ver.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let (a, b, c) = (n.first().copied().unwrap_or(0), n.get(1).copied().unwrap_or(0), n.get(2).copied().unwrap_or(0));
    let ms = (u32::from(a) << 16) | u32::from(b);
    let ls = u32::from(c) << 16;
    let mut fixed = Vec::new();
    for d in [0xFEEF_04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend(d.to_le_bytes());
    }
    let dotted = format!("{a}.{b}.{c}.0");
    let strings = [
        ("CompanyName", "HUDshell"),
        ("FileDescription", "HUDshell - always-on-top PowerShell 7 terminal"),
        ("FileVersion", dotted.as_str()),
        ("InternalName", "hudshell"),
        ("LegalCopyright", "MIT licence; third-party notices are in the tray menu"),
        ("OriginalFilename", "hudshell.exe"),
        ("ProductName", "HUDshell"),
        ("ProductVersion", ver.as_str()),
    ];
    let table: Vec<Vec<u8>> = strings.iter().map(|(k, v)| ver_string(k, v)).collect();
    let string_info = ver_node("StringFileInfo", &[], 0, true, &[ver_node("040904B0", &[], 0, true, &table)]);
    let var_info = ver_node("VarFileInfo", &[], 0, true, &[ver_node("Translation", &0x04B0_0409u32.to_le_bytes(), 4, false, &[])]);
    let version = ver_node("VS_VERSION_INFO", &fixed, fixed.len() as u16, false, &[string_info, var_info]);
    // the empty first entry every .res file starts with: no data, a 32-byte header, type and name 0, everything else 0
    let mut res: Vec<u8> = vec![0, 0, 0, 0, 32, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0];
    res.extend([0u8; 16]);
    res.extend(res_entry(16, 1, &version)); // RT_VERSION
    res.extend(res_entry(24, 1, MANIFEST.as_bytes())); // RT_MANIFEST, CREATEPROCESS_MANIFEST_RESOURCE_ID
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("hudshell.res");
    std::fs::write(&out, res).expect("writing the resource file");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

fn main() {
    // The exe's own imports (dwmapi.dll and the others) are looked up in System32 only (LOAD_LIBRARY_SEARCH_SYSTEM32), so a DLL of the
    // same name next to hudshell.exe is never loaded. Windows 10 1607 and later honour it.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // Compatible with CET shadow stacks (hardware-enforced return addresses) where the CPU and Windows offer them.
    println!("cargo:rustc-link-arg-bins=/CETCOMPAT");
    write_resources();
    println!("cargo:rerun-if-changed=web/dist");
    println!("cargo:rerun-if-changed=package-lock.json");
    let dist = Path::new("web").join("dist");
    if !dist.join("notices.txt").exists() {
        panic!("web/dist/notices.txt is missing: run `npm run build` before `cargo build`");
    }
    for (src, name) in FILES {
        println!("cargo:rerun-if-changed={src}");
        let Ok(copy) = std::fs::read(dist.join(name)) else {
            panic!("web/dist/{name} is missing: run `npm ci` and `npm run build` before `cargo build`");
        };
        // a source that is not there (no node_modules on this machine) cannot be compared; one that is must match
        if let Ok(orig) = std::fs::read(src)
            && orig != copy
        {
            panic!("web/dist/{name} differs from {src}: run `npm run build` (after `npm ci` if the lock changed) before `cargo build`");
        }
    }
}
