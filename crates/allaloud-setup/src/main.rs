//! `allaloud-setup.exe install | uninstall`: see [`allaloud_setup::args`] for the command line, and
//! `allaloud_setup::program` for what it does. It runs on Windows alone.

#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    std::process::exit(allaloud_setup::program::run());
    #[cfg(not(windows))]
    {
        eprintln!("AllAloud's setup runs on Windows.");
        std::process::exit(1);
    }
}
