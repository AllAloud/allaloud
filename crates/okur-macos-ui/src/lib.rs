//! Scope: native flat preferences renderer and explicit settings-only preview.
//! Uses the shared dialog protocol; never starts a reader or queries desktop
//! content. The real reader remains the owner of live settings.
pub mod preview;
pub mod wire;
