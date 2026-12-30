//! `AllAloud.exe`: the screen reader's console program ([`allaloud::cli`]).

#[tokio::main]
async fn main() {
    #[cfg(any(windows, target_os = "linux"))]
    std::process::exit(allaloud::cli::main().await);
    #[cfg(not(any(windows, target_os = "linux")))]
    std::process::exit(allaloud::not_on_this_system());
}
