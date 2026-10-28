//! Links the Visual C++ runtime statically when STATIC_VCRUNTIME=true, as tauri-build does for the app.
//!
//! The Tauri CLI sets that variable for `tauri build`, so the installed app needs no Visual C++
//! Redistributable. This helper is built by a plain `cargo build` beside it (desktop-build), which sets the
//! same variable; without it the helper alone would ask for VCRUNTIME140.dll and fail to start on a machine
//! that does not have it. The universal CRT stays dynamic: it is part of Windows 10 and later. Dev and test
//! builds are left as they are, like the app's `tauri dev` build.
//!
//! The linker arguments and the empty msvcrt.lib are tauri-build's `static_vcruntime.rs`, which takes them
//! from <https://github.com/ChrisDenton/static_vcruntime/> (MIT).

use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=STATIC_VCRUNTIME");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|v| v == "msvc");
    if msvc && env::var("STATIC_VCRUNTIME").is_ok_and(|v| v == "true") {
        static_vcruntime();
    }
}

fn static_vcruntime() {
    override_msvcrt_lib();
    // The runtime libraries Rust does not name itself, which would otherwise come in by default.
    for lib in [
        "libvcruntimed.lib",
        "vcruntime.lib",
        "vcruntimed.lib",
        "libcmtd.lib",
        "msvcrt.lib",
        "msvcrtd.lib",
        "libucrt.lib",
        "libucrtd.lib",
    ] {
        println!("cargo:rustc-link-arg=/NODEFAULTLIB:{lib}");
    }
    // The static C and vcruntime libraries, and the import library of the universal CRT.
    for lib in ["libcmt.lib", "libvcruntime.lib", "ucrt.lib"] {
        println!("cargo:rustc-link-arg=/DEFAULTLIB:{lib}");
    }
}

/// Rust names msvcrt.lib on the linker's command line, where /NODEFAULTLIB cannot remove it, so an empty
/// library of that name in OUT_DIR, searched first, takes its place.
fn override_msvcrt_lib() {
    let machine: &[u8] = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => &[0x64, 0x86],
        Ok("x86") => &[0x4C, 0x01],
        _ => return,
    };
    let bytes: &[u8] = &[
        1, 0, 94, 3, 96, 98, 60, 0, 0, 0, 1, 0, 0, 0, 0, 0, 132, 1, 46, 100, 114, 101, 99, 116,
        118, 101, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 10, 16, 0, 46, 100, 114, 101, 99, 116, 118, 101, 0, 0, 0, 0, 1, 0, 0, 0, 3, 0, 4, 0,
        0, 0,
    ];
    let out_dir = env::var("OUT_DIR").expect("cargo sets OUT_DIR for a build script");
    let path = Path::new(&out_dir).join("msvcrt.lib");
    // Written once per OUT_DIR; a later run finds it there.
    if let Ok(mut file) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        file.write_all(machine).expect("write msvcrt.lib");
        file.write_all(bytes).expect("write msvcrt.lib");
    }
    println!("cargo:rustc-link-search=native={out_dir}");
}
