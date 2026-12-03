//! Native macOS adapters for the shared AllAloud screen-reader runtime.
#[cfg(target_os = "macos")]
pub mod actions;
mod commands;
#[cfg(target_os = "macos")]
pub mod events;
#[cfg(target_os = "macos")]
pub mod keyboard;
pub mod lab;
#[cfg(any(target_os = "macos", test))]
mod model;
#[cfg(target_os = "macos")]
pub mod speech;
#[cfg(any(target_os = "macos", test))]
mod speech_queue;
#[cfg(any(target_os = "macos", test))]
pub mod text;
#[cfg(target_os = "macos")]
pub use xa11y_macos::reader_accessibility_trusted;

#[cfg(target_os = "macos")]
pub fn lab_fixture_allowed(pid: i32) -> bool {
    extern "C" {
        fn aa_lab_fixture_allowed(pid: i32) -> bool;
    }
    unsafe { aa_lab_fixture_allowed(pid) }
}

#[cfg(target_os = "macos")]
pub fn lab_text_allowed(pid: i32) -> bool {
    extern "C" {
        fn aa_text_pilot_allowed(pid: i32) -> bool;
    }
    unsafe { aa_text_pilot_allowed(pid) }
}

#[cfg(target_os = "macos")]
pub fn lab_fixture_frontmost(pid: i32) -> bool {
    extern "C" {
        fn aa_lab_fixture_frontmost(pid: i32) -> bool;
    }
    unsafe { aa_lab_fixture_frontmost(pid) }
}
