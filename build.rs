//! Native code and embedded data. Every path is resolved here, from the
//! package root, and handed to the compilers; source files name only the
//! file they need:
//!
//! - C: `third_party/miniaudio/` goes on the include path, so
//!   `native/play.c` does `#include "miniaudio.h"`.
//! - Rust: `CALLIOPE_DEFAULT_SF2` holds the absolute path of the built-in
//!   SoundFont, for `include_bytes!(env!("CALLIOPE_DEFAULT_SF2"))`.

use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let shim = root.join("native").join("play.c");
    let miniaudio = root.join("third_party").join("miniaudio");
    let sf2 = root.join("third_party").join("soundfonts").join("GeneralUser-GS.sf2");

    for path in [&shim, &miniaudio.join("miniaudio.h"), &sf2] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rustc-env=CALLIOPE_DEFAULT_SF2={}", sf2.display());

    cc::Build::new()
        .file(&shim)
        .include(&miniaudio)
        // miniaudio is third-party code; its warnings are not ours to fix.
        .warnings(false)
        // Debug builds of the shim still play smoothly; keep it optimized.
        .opt_level(2)
        .compile("calliope_play");

    // miniaudio loads audio backends at run time; it needs only the
    // threading, math and dynamic-loading libraries on Unix.
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    match os.as_str() {
        "linux" | "freebsd" | "netbsd" | "openbsd" | "dragonfly" => {
            for lib in ["pthread", "m", "dl"] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
        "macos" | "ios" => {
            for fw in ["CoreFoundation", "CoreAudio", "AudioToolbox"] {
                println!("cargo:rustc-link-lib=framework={fw}");
            }
        }
        _ => {} // Windows: miniaudio loads everything itself.
    }
}
