//! Compiles `native/play.c` (miniaudio playback shim) into the crate.

fn main() {
    println!("cargo:rerun-if-changed=native/play.c");
    println!("cargo:rerun-if-changed=third_party/miniaudio/miniaudio.h");

    cc::Build::new()
        .file("native/play.c")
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
