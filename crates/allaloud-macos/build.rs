fn main() {
    println!("cargo:rerun-if-changed=src/native.m");
    println!("cargo:rerun-if-changed=src/speech.m");
    println!("cargo:rerun-if-changed=src/reader_native.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/native.m")
            .file("src/speech.m")
            .file("src/reader_native.m")
            .flag("-fobjc-arc")
            .flag("-fobjc-exceptions")
            .compile("allaloud_macos_fixture");
        for framework in [
            "ApplicationServices",
            "CoreAudio",
            "CoreGraphics",
            "Foundation",
            "AppKit",
            "Carbon",
            "AVFoundation",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
