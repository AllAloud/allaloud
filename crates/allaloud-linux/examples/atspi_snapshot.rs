//! Pre-read-private AT-SPI2 tree probe using published `xa11y-linux = 0.17.2`
//! and `allaloud-linux::atspi_bus`.
//!
//! Usage: `atspi_snapshot <pid>`

#[cfg(target_os = "linux")]
fn main() {
    let Some(pid) = std::env::args().nth(1).and_then(|s| s.parse::<u32>().ok()) else {
        eprintln!("usage: atspi_snapshot <pid>");
        std::process::exit(2);
    };
    let probe = allaloud_linux::atspi_bus::verify_published_xa11y_linux(pid);
    if let Ok(json) = serde_json::to_string_pretty(&probe) {
        println!("{json}");
    }
    if !probe.target_app_found {
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}
