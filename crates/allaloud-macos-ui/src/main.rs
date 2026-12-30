//! Standalone native helper with an explicit settings-only preview mode.
#[cfg(target_os = "macos")]
mod macos;

fn main() {
    #[cfg(target_os = "macos")]
    std::process::exit(macos::run());
    #[cfg(not(target_os = "macos"))]
    {
        eprintln!(
            "AllAloud macOS Control Center (allaloud-macos-ui) requires a native macOS desktop; no profile was opened."
        );
        std::process::exit(77);
    }
}
