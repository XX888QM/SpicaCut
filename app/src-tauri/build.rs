fn main() {
    #[cfg(all(debug_assertions, feature = "shots"))]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/shots.m");
        cc::Build::new()
            .file("src/shots.m")
            .flag("-fobjc-arc")
            .flag("-fobjc-arc-exceptions")
            .compile("window_shots");
        println!("cargo:rustc-link-lib=framework=Metal");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
    tauri_build::build()
}
