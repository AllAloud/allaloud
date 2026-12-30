//! AllAloud's Linux native driver: direct pre-read-private AT-SPI2 adapters
//! alongside unmodified published `xa11y-linux = 0.17.2`, focus-bound fail-open
//! X11 keyboard safety (`x11_safety`), modernized Speech Dispatcher / SSIP
//! single speech owner (`speech_ssip`), read-only Wayland capability assessment
//! (`wayland_probe`), and unified `NativeReaderRuntime` adapters (`runtime_adapter`).
//! Built on Linux alone; elsewhere the crate is empty.
#![cfg(target_os = "linux")]

pub mod actions;
pub mod atspi_bus;
pub mod atspi_events;
pub mod clock;
pub mod events;
pub mod keyboard;
pub mod runtime_adapter;
pub mod speech;
pub mod speech_ssip;
pub mod ui;
pub mod wayland_probe;
pub mod x11_safety;

pub use allaloud_linux_model::ssip;
