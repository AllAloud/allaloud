//! Lock-free target authority gate checked directly inside WH_KEYBOARD_LL.
//! Ensures protected/password/unknown or out-of-scope targets fail open
//! immediately with zero character translation or retention.
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

/// Target authority mode for the native keyboard hook.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TargetAuthority {
    /// Legacy desktop-wide mode (no scoped target restriction).
    Unrestricted = 0,
    /// Scoped target is positively admitted and non-protected.
    Admitted = 1,
    /// Focus is protected (password/secure/unknown): fail open, no char translation.
    ProtectedFailOpen = 2,
    /// Focus is outside the admitted target scope: fail open, no char translation.
    UnrelatedFailOpen = 3,
}

impl TargetAuthority {
    fn from_u8(raw: u8) -> Self {
        match raw {
            0 => Self::Unrestricted,
            1 => Self::Admitted,
            2 => Self::ProtectedFailOpen,
            _ => Self::UnrelatedFailOpen,
        }
    }

    /// True iff the hook is permitted to translate printable characters or
    /// consume keys for the reader engine.
    pub fn allows_input(self) -> bool {
        matches!(self, Self::Unrestricted | Self::Admitted)
    }
}

static AUTHORITY: AtomicU8 = AtomicU8::new(TargetAuthority::Unrestricted as u8);
static GENERATION: AtomicU64 = AtomicU64::new(1);

/// Current lock-free target authority.
pub fn current() -> TargetAuthority {
    TargetAuthority::from_u8(AUTHORITY.load(Ordering::Acquire))
}

/// Current authority generation; advances whenever authority is revoked or changed.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Set the target authority state and advance generation on any transition.
pub fn set(next: TargetAuthority) -> u64 {
    let prev = AUTHORITY.swap(next as u8, Ordering::AcqRel);
    if prev != next as u8 {
        GENERATION.fetch_add(1, Ordering::AcqRel) + 1
    } else {
        GENERATION.load(Ordering::Acquire)
    }
}

/// Reset back to unrestricted (e.g. when a scoped session retires cleanly).
pub fn reset_unrestricted() {
    let _ = set(TargetAuthority::Unrestricted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_and_unrelated_fail_open_and_advance_generation() {
        let g0 = set(TargetAuthority::UnrelatedFailOpen);
        assert!(!current().allows_input());

        let g1 = set(TargetAuthority::Admitted);
        assert!(g1 > g0);
        assert!(current().allows_input());

        let g2 = set(TargetAuthority::ProtectedFailOpen);
        assert!(g2 > g1);
        assert!(!current().allows_input());

        // Repeating the same state does not spuriously bump generation.
        assert_eq!(set(TargetAuthority::ProtectedFailOpen), g2);

        reset_unrestricted();
        assert!(current().allows_input());
    }
}
