//! `allaloud-sr.exe`: the installed screen reader, with UI Access in its manifest
//! (`manifests/allaloud-sr.manifest`, embedded by `build.rs`). See [`allaloud::sr`].

#![cfg_attr(windows, windows_subsystem = "windows")]

#[tokio::main]
async fn main() {
    #[cfg(windows)]
    std::process::exit(allaloud::sr::main().await);
    #[cfg(not(windows))]
    std::process::exit(allaloud::not_on_this_system());
}
