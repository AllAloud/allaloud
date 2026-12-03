//! `okur.exe`: the screen reader's console program ([`okur::cli`]).

#[cfg(not(target_os = "macos"))]
#[tokio::main]
async fn main() {
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    std::process::exit(okur::cli::main().await);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    std::process::exit(okur::not_on_this_system());
}

#[cfg(target_os = "macos")]
fn main() {
    let code = okur_macos::on_main_run_loop(|| {
        match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime.block_on(okur::cli::main()),
            Err(error) => {
                eprintln!("AllAloud runtime initialization failed: {error}");
                1
            }
        }
    });
    std::process::exit(code);
}
