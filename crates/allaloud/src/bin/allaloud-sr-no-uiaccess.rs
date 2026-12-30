//! `allaloud-sr-no-uiaccess.exe`: the installed screen reader without UI Access
//! (`manifests/allaloud-sr-no-uiaccess.manifest`), which the installer puts in place of
//! `allaloud-sr.exe` where that one's signature does not verify. See [`allaloud::sr`].

#![cfg_attr(windows, windows_subsystem = "windows")]

#[tokio::main]
async fn main() {
    #[cfg(windows)]
    std::process::exit(allaloud::sr::main().await);
    #[cfg(not(windows))]
    std::process::exit(allaloud::not_on_this_system());
}
