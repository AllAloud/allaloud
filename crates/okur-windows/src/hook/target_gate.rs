//! Scoped target/focus authority gate checked directly inside WH_KEYBOARD_LL.
//! Binds keyboard admission to a verified `(pid, fg_hwnd, focus_hwnd, generation)`
//! identity rather than a bare poll-lagged boolean/enum. Any foreground switch,
//! protected focus, or unknown focus fails open immediately with zero character
//! translation or retention.
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};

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

    pub fn allows_input(self) -> bool {
        matches!(self, Self::Unrestricted | Self::Admitted)
    }
}

/// Verified native target identity bound to a monotonic generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VerifiedTarget {
    pub pid: u32,
    pub fg_hwnd: isize,
    pub focus_hwnd: isize,
    pub generation: u64,
}

static AUTHORITY: AtomicU8 = AtomicU8::new(TargetAuthority::Unrestricted as u8);
static GENERATION: AtomicU64 = AtomicU64::new(1);
static ADMITTED_PID: AtomicU32 = AtomicU32::new(0);
static ADMITTED_FG_HWND: AtomicIsize = AtomicIsize::new(0);
static ADMITTED_FOCUS_HWND: AtomicIsize = AtomicIsize::new(0);

/// Current lock-free target authority.
pub fn current() -> TargetAuthority {
    TargetAuthority::from_u8(AUTHORITY.load(Ordering::Acquire))
}

/// Current authority generation; advances whenever authority is revoked or changed.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Publish a positively verified target identity and admit scoped input.
pub fn admit_target(pid: u32, fg_hwnd: isize, focus_hwnd: isize) -> VerifiedTarget {
    if pid == 0 || fg_hwnd == 0 || focus_hwnd == 0 {
        let gen = revoke(TargetAuthority::ProtectedFailOpen);
        return VerifiedTarget {
            pid: 0,
            fg_hwnd: 0,
            focus_hwnd: 0,
            generation: gen,
        };
    }
    let prev_fg = ADMITTED_FG_HWND.swap(fg_hwnd, Ordering::AcqRel);
    let prev_focus = ADMITTED_FOCUS_HWND.swap(focus_hwnd, Ordering::AcqRel);
    let prev_pid = ADMITTED_PID.swap(pid, Ordering::AcqRel);
    let prev_state = AUTHORITY.swap(TargetAuthority::Admitted as u8, Ordering::AcqRel);
    let gen = if prev_pid != pid
        || prev_fg != fg_hwnd
        || prev_focus != focus_hwnd
        || prev_state != TargetAuthority::Admitted as u8
    {
        GENERATION.fetch_add(1, Ordering::AcqRel) + 1
    } else {
        GENERATION.load(Ordering::Acquire)
    };
    VerifiedTarget {
        pid,
        fg_hwnd,
        focus_hwnd,
        generation: gen,
    }
}

/// Revoke scoped authority immediately, clearing the admitted target identity
/// and advancing generation so in-flight/queued commands are rejected.
pub fn revoke(reason: TargetAuthority) -> u64 {
    let safe_reason = if reason == TargetAuthority::Admitted {
        TargetAuthority::ProtectedFailOpen
    } else {
        reason
    };
    ADMITTED_PID.store(0, Ordering::Release);
    ADMITTED_FG_HWND.store(0, Ordering::Release);
    ADMITTED_FOCUS_HWND.store(0, Ordering::Release);
    let prev = AUTHORITY.swap(safe_reason as u8, Ordering::AcqRel);
    if prev != safe_reason as u8 {
        GENERATION.fetch_add(1, Ordering::AcqRel) + 1
    } else {
        GENERATION.load(Ordering::Acquire)
    }
}

/// Check whether input is admitted for the live foreground HWND observed at the
/// hook boundary. Returns `Some(generation)` only when unrestricted or when
/// `live_fg_hwnd` matches the currently admitted foreground HWND.
pub fn check_live_foreground(live_fg_hwnd: isize) -> Option<u64> {
    match current() {
        TargetAuthority::Unrestricted => Some(generation()),
        TargetAuthority::Admitted => {
            let fg = ADMITTED_FG_HWND.load(Ordering::Acquire);
            let focus = ADMITTED_FOCUS_HWND.load(Ordering::Acquire);
            let pid = ADMITTED_PID.load(Ordering::Acquire);
            if live_fg_hwnd != 0 && fg != 0 && focus != 0 && pid != 0 && live_fg_hwnd == fg {
                Some(generation())
            } else {
                None
            }
        }
        TargetAuthority::ProtectedFailOpen | TargetAuthority::UnrelatedFailOpen => None,
    }
}

/// Reset back to unrestricted (when a scoped session retires cleanly).
pub fn reset_unrestricted() {
    let _ = revoke(TargetAuthority::Unrestricted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_binding_rejects_cross_window_unknown_and_protected_focus() {
        let g0 = revoke(TargetAuthority::UnrelatedFailOpen);
        assert_eq!(check_live_foreground(100), None);

        // Zero HWND / unknown focus cannot be admitted.
        let bad = admit_target(42, 100, 0);
        assert_eq!(bad.focus_hwnd, 0);
        assert_eq!(current(), TargetAuthority::ProtectedFailOpen);
        assert_eq!(check_live_foreground(100), None);

        // Valid target admits only its exact foreground HWND.
        let ok = admit_target(42, 100, 200);
        assert!(ok.generation > g0);
        assert_eq!(check_live_foreground(100), Some(ok.generation));
        assert_eq!(check_live_foreground(999), None); // cross-window switch fails open immediately
        assert_eq!(check_live_foreground(0), None);

        // Same-window focus change advances generation.
        let ok2 = admit_target(42, 100, 201);
        assert!(ok2.generation > ok.generation);

        // Password/protected revocation clears identity and advances generation.
        let g_rev = revoke(TargetAuthority::ProtectedFailOpen);
        assert!(g_rev > ok2.generation);
        assert_eq!(check_live_foreground(100), None);

        reset_unrestricted();
        assert!(check_live_foreground(123).is_some());
    }
}
