//! Native macOS adapters for the shared AllAloud screen-reader runtime.
mod commands;
#[cfg(target_os = "macos")]
pub mod events;
#[cfg(target_os = "macos")]
pub mod keyboard;
#[cfg(any(target_os = "macos", test))]
mod model;
#[cfg(target_os = "macos")]
pub mod speech;
#[cfg(any(target_os = "macos", test))]
mod speech_queue;
#[cfg(target_os = "macos")]
pub use xa11y_macos::reader_accessibility_trusted;
