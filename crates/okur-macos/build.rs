fn main() {
    println!("cargo:rerun-if-changed=src/native.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/native.m")
            .flag("-fobjc-arc")
            .flag("-fobjc-exceptions")
            .compile("allaloud_macos");
        for framework in [
            "ApplicationServices",
            "CoreGraphics",
            "Foundation",
            "AVFoundation",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
