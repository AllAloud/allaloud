//! Scope: native flat preferences renderer, AllAloud Control Center, and
//! isolated settings preview. Uses the shared dialog protocol; stays Off by
//! default until the user explicitly starts a session.
#[cfg(target_os = "macos")]
pub mod live_runtime;
pub mod preview;
pub mod wire;
