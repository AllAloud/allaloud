//! Where AllAloud keeps its files on each system.

use std::path::PathBuf;

fn env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

/// The user's settings folder: `%APPDATA%\AllAloud` on Windows,
/// `~/Library/Application Support/AllAloud` on macOS, and `$XDG_CONFIG_HOME/allaloud` (else
/// `~/.config/allaloud`) elsewhere.
pub fn settings() -> Option<PathBuf> {
    Some(if cfg!(windows) {
        env("APPDATA")?.join("AllAloud")
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support/AllAloud")
    } else {
        env("XDG_CONFIG_HOME")
            .or_else(|| env("HOME").map(|home| home.join(".config")))?
            .join("allaloud")
    })
}

/// The installed reader's own log: `%LOCALAPPDATA%\AllAloud\allaloud.log` on Windows (the package's
/// own folder when AllAloud comes from the Store), `~/Library/Logs/AllAloud/allaloud.log` on macOS,
/// `$XDG_STATE_HOME/allaloud/allaloud.log` (else `~/.local/state`) elsewhere.
pub fn kept_log() -> Option<PathBuf> {
    let folder = if cfg!(windows) {
        env("LOCALAPPDATA")?.join("AllAloud")
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Logs/AllAloud")
    } else {
        env("XDG_STATE_HOME")
            .or_else(|| env("HOME").map(|home| home.join(".local/state")))?
            .join("allaloud")
    };
    Some(folder.join("allaloud.log"))
}
