//! Bounded AT-SPI2 tree read timing probe using the non-vendored `allaloud-linux`
//! pre-read-private adapter (`AtspiBusClient`).
//!
//! Usage: `atspi_read_speed <pid> [rounds]`

#[cfg(target_os = "linux")]
fn main() {
    use std::time::Instant;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(pid) = args.first().and_then(|s| s.parse::<u32>().ok()) else {
        eprintln!("usage: atspi_read_speed <pid> [rounds]");
        std::process::exit(2);
    };
    let rounds: usize = args.get(1).and_then(|r| r.parse().ok()).unwrap_or(3);
    let bus = match allaloud_linux::atspi_bus::AtspiBusClient::connect() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("atspi_read_speed: {e}");
            std::process::exit(1);
        }
    };
    let apps = match bus.find_apps_by_pid(pid) {
        Ok(apps) if !apps.is_empty() => apps,
        Ok(_) => {
            eprintln!("atspi_read_speed: PID {pid} not found on AT-SPI2 bus");
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("atspi_read_speed: {e}");
            std::process::exit(1);
        }
    };
    let Some(app) = apps.first() else {
        std::process::exit(1);
    };
    for round in 1..=rounds {
        let t0 = Instant::now();
        match bus.read_bounded_aom_tree(
            &app.bus_name,
            allaloud_linux::atspi_bus::APP_ROOT_PATH,
            app.pid,
            app.launch_epoch_ms,
            2_500,
        ) {
            Ok((_aom, visited, protected)) => {
                println!(
                    "pid={pid} round={round} ms={} visited={visited} protected_withheld={protected}",
                    t0.elapsed().as_millis()
                );
            }
            Err(e) => {
                eprintln!("round {round} failed: {e}");
                std::process::exit(1);
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}
