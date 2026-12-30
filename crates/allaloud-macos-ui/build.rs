fn main() {
    println!("cargo:rerun-if-changed=src/appkit.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/appkit.m")
            .flag("-fobjc-arc")
            .flag("-fobjc-exceptions")
            .compile("allaloud_macos_ui");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=ApplicationServices");
        println!("cargo:rustc-link-lib=framework=AVFAudio");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
