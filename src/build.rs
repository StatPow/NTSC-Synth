//! (v0.8.148) The build script: on Windows, the program's icon built into the .exe.
//!
//! `assets/logo/NTSC_Synth.ico` (the owner's logo package: the app icon at 16, 20, 24, 32, 40, 48,
//! 64, 96, 128 and 256 px) becomes the .exe's first icon resource, which Explorer, shortcuts,
//! Start and the taskbar show; the running program also gives its windows these icons at their
//! DPI's sizes (`logo::win_icons`). The Windows build is cross-compiled with MinGW: its `windres`
//! compiles a one-line resource script to an object file linked into `ntsc_synth.exe`. Other
//! targets: nothing to do.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/logo/NTSC_Synth.ico");
    println!("cargo:rerun-if-changed=src/build.rs");
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("apple-darwin") {
        if let Ok(dir) = std::env::var("DEP_SYPHON_FRAMEWORK_DIR") {
            println!("cargo:rustc-link-search=framework={dir}");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
        }
        println!("cargo:rustc-link-search=framework=/Library/Frameworks");
        println!("cargo:rustc-link-arg=-Wl,-rpath,/Library/Frameworks");
        for path in ["/usr/local/lib", "/Library/NDI SDK for Apple/lib/macOS"] {
            if std::path::Path::new(path).exists() {
                println!("cargo:rustc-link-arg=-Wl,-rpath,{path}");
            }
        }
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        println!("cargo:rustc-link-arg=-Wl,-rpath,@loader_path/../Frameworks");
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path");
        println!("cargo:rustc-link-arg=-Wl,-rpath,@loader_path");
    }
    if !target.contains("windows") {
        return;
    }
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let ico = root.join("assets").join("logo").join("NTSC_Synth.ico");
    // the resource script: icon 1 (the lowest id: the one Windows shows for the .exe)
    let rc = out.join("ntsc_synth.rc");
    let ico_path = ico.display().to_string().replace('\\', "/");
    std::fs::write(&rc, format!("1 ICON \"{ico_path}\"\n")).expect("write ntsc_synth.rc");
    let res = out.join("ntsc_synth_res.o");
    // MinGW's windres: the cross one (x86_64-w64-mingw32-windres) on Linux, `windres` on Windows
    let tools: &[&str] = if cfg!(windows) { &["windres", "x86_64-w64-mingw32-windres"] } else { &["x86_64-w64-mingw32-windres", "windres"] };
    for tool in tools {
        let ok = Command::new(tool).arg("-O").arg("coff").arg("-i").arg(&rc).arg("-o").arg(&res).status().map(|s| s.success()).unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg-bin=ntsc_synth={}", res.display());
            return;
        }
    }
    println!("cargo:warning=windres not found: ntsc_synth.exe is built without its icon");
}
