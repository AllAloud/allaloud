//! Application-owned macOS compatibility seam under ADR 001.
//! An opt-in fixture checkpoint, not an ordinary screen reader.
pub mod catalog;
pub mod commands;
pub mod fixture_plan;
pub mod model;
pub mod session;
pub mod speech_probe;
pub mod speech_queue;
pub mod tap_policy;
pub mod text;
pub mod web_tree;
pub mod window;

#[cfg(target_os = "macos")]
pub mod native;
#[cfg(target_os = "macos")]
pub mod reader_native;
#[cfg(target_os = "macos")]
pub mod runtime_adapter;
