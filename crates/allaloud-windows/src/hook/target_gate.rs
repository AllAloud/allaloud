//! Coherent target/focused-control authority gate checked directly inside WH_KEYBOARD_LL.
//! Publishes `(authority, pid, creation_time_100ns, fg_hwnd, focus_hwnd, generation)`
//! atomically as a single coherent snapshot (no torn reads across separate atomics).
//! Hook verification is strictly nonblocking (`try_lock` fails open on contention)
//! and checks live foreground HWND, focused child HWND, PID/incarnation, protection
//! status, and generation before any character translation or key consumption.
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

thread_local! {
    /// Exact generation verified by `verify_live_target` on the WH_KEYBOARD_LL
    /// thread for the currently executing hook callback. Zero locks, zero TOCTOU.
    static HOOK_VERIFIED_GEN: Cell<u64> = const { Cell::new(0) };
}

/// Bind the verified generation for the duration of one hook callback on this thread.
pub fn set_hook_thread_generation(gen: u64) {
    HOOK_VERIFIED_GEN.with(|cell| cell.set(gen));
}

/// Read the exact generation verified by the hook boundary on this thread without
/// acquiring any mutex. Returns `None` if no verified generation is active.
pub fn hook_thread_generation() -> Option<u64> {
    let gen = HOOK_VERIFIED_GEN.with(Cell::get);
    (gen != 0).then_some(gen)
}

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
    pub fn allows_input(self) -> bool {
        matches!(self, Self::Unrestricted | Self::Admitted)
    }
}

/// Coherently published native target and focused-control identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VerifiedTarget {
    pub authority: TargetAuthority,
    pub pid: u32,
    pub creation_time_100ns: u64,
    pub fg_hwnd: isize,
    pub focus_hwnd: isize,
    pub generation: u64,
}

impl VerifiedTarget {
    const fn unrestricted() -> Self {
        Self {
            authority: TargetAuthority::Unrestricted,
            pid: 0,
            creation_time_100ns: 0,
            fg_hwnd: 0,
            focus_hwnd: 0,
            generation: 1,
        }
    }
}

static SCOPED_MODE: AtomicBool = AtomicBool::new(false);
static BROWSE_MODE: AtomicBool = AtomicBool::new(false);
static FORMS_MODE: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<VerifiedTarget> = Mutex::new(VerifiedTarget::unrestricted());

/// Fast lock-free check for whether scoped target authority is active.
pub fn is_scoped() -> bool {
    SCOPED_MODE.load(Ordering::Acquire)
}

/// Fast lock-free check for whether the active scoped target is in web browse mode.
pub fn is_browse_mode() -> bool {
    BROWSE_MODE.load(Ordering::Acquire)
}

/// Fast lock-free check for whether the active scoped target is in web forms mode.
pub fn is_forms_mode() -> bool {
    FORMS_MODE.load(Ordering::Acquire)
}

/// Publish current web browse/forms mode (automatically cleared on revoke).
pub fn set_web_mode(browse: bool, forms: bool) {
    if current() == TargetAuthority::Admitted {
        BROWSE_MODE.store(browse && !forms, Ordering::Release);
        FORMS_MODE.store(forms, Ordering::Release);
    } else {
        BROWSE_MODE.store(false, Ordering::Release);
        FORMS_MODE.store(false, Ordering::Release);
    }
}

/// Current coherent target snapshot (fails closed if poisoned).
pub fn snapshot() -> VerifiedTarget {
    match STATE.lock() {
        Ok(guard) => *guard,
        Err(poisoned) => *poisoned.into_inner(),
    }
}

pub fn current() -> TargetAuthority {
    snapshot().authority
}

pub fn generation() -> u64 {
    snapshot().generation
}

/// Coherently publish a positively verified target + focused-control identity.
/// Rejects any zero/unknown field by revoking to `ProtectedFailOpen`.
pub fn admit_target(
    pid: u32,
    creation_time_100ns: u64,
    fg_hwnd: isize,
    focus_hwnd: isize,
) -> VerifiedTarget {
    if pid == 0 || creation_time_100ns == 0 || fg_hwnd == 0 || focus_hwnd == 0 {
        let _ = revoke(TargetAuthority::ProtectedFailOpen);
        return snapshot();
    }
    let mut guard = match STATE.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let changed = guard.authority != TargetAuthority::Admitted
        || guard.pid != pid
        || guard.creation_time_100ns != creation_time_100ns
        || guard.fg_hwnd != fg_hwnd
        || guard.focus_hwnd != focus_hwnd;
    let next_gen = if changed {
        guard.generation.saturating_add(1)
    } else {
        guard.generation
    };
    *guard = VerifiedTarget {
        authority: TargetAuthority::Admitted,
        pid,
        creation_time_100ns,
        fg_hwnd,
        focus_hwnd,
        generation: next_gen,
    };
    SCOPED_MODE.store(true, Ordering::Release);
    *guard
}

/// Coherently revoke scoped authority, clearing the admitted target identity
/// and advancing generation so in-flight/queued commands are rejected.
pub fn revoke(reason: TargetAuthority) -> u64 {
    let safe_reason = if reason == TargetAuthority::Admitted {
        TargetAuthority::ProtectedFailOpen
    } else {
        reason
    };
    let mut guard = match STATE.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let changed = guard.authority != safe_reason || guard.pid != 0 || guard.focus_hwnd != 0;
    let next_gen = if changed {
        guard.generation.saturating_add(1)
    } else {
        guard.generation
    };
    *guard = VerifiedTarget {
        authority: safe_reason,
        pid: 0,
        creation_time_100ns: 0,
        fg_hwnd: 0,
        focus_hwnd: 0,
        generation: next_gen,
    };
    SCOPED_MODE.store(
        safe_reason != TargetAuthority::Unrestricted,
        Ordering::Release,
    );
    BROWSE_MODE.store(false, Ordering::Release);
    FORMS_MODE.store(false, Ordering::Release);
    next_gen
}

/// Nonblocking verification called directly inside `WH_KEYBOARD_LL`.
/// Verifies foreground HWND, focused child HWND, PID, process incarnation,
/// and protection status against the coherently published target snapshot.
/// Returns `Some(generation)` ONLY when every field matches; fails open (`None`)
/// on any mismatch, unknown focus, protected field, or lock contention.
pub fn verify_live_target(
    live_fg_hwnd: isize,
    live_focus_hwnd: isize,
    live_pid: u32,
    live_creation_time_100ns: u64,
    live_text_allowed: bool,
) -> Option<u64> {
    let guard = STATE.try_lock().ok()?;
    match guard.authority {
        TargetAuthority::Unrestricted => Some(guard.generation),
        TargetAuthority::Admitted => {
            if live_text_allowed
                && live_fg_hwnd != 0
                && live_focus_hwnd != 0
                && live_pid != 0
                && live_creation_time_100ns != 0
                && live_fg_hwnd == guard.fg_hwnd
                && live_focus_hwnd == guard.focus_hwnd
                && live_pid == guard.pid
                && live_creation_time_100ns == guard.creation_time_100ns
            {
                Some(guard.generation)
            } else {
                None
            }
        }
        TargetAuthority::ProtectedFailOpen | TargetAuthority::UnrelatedFailOpen => None,
    }
}

/// Fast nonblocking check used by `WH_KEYBOARD_LL` when `GetGUIThreadInfo`
/// returns a null `hwndFocus` (typical of Chromium/Edge, UWP/XAML, and Windows
/// Start Menu single-HWND surfaces): returns `true` ONLY when `observe_live_interactive_focus`
/// positively verified a non-protected UIA target and admitted `focus_hwnd == fg_hwnd`.
pub fn allows_fg_as_focus(live_fg_hwnd: isize) -> bool {
    let Ok(guard) = STATE.try_lock() else {
        return false;
    };
    guard.authority == TargetAuthority::Admitted
        && live_fg_hwnd != 0
        && guard.fg_hwnd == live_fg_hwnd
        && guard.focus_hwnd == live_fg_hwnd
}

/// Nonblocking generation check before executing a queued interactive command.
pub fn verify_generation(expected_generation: u64) -> bool {
    let Ok(guard) = STATE.try_lock() else {
        return false;
    };
    guard.authority == TargetAuthority::Admitted && guard.generation == expected_generation
}

/// Reset back to unrestricted (when a scoped session retires cleanly).
pub fn reset_unrestricted() {
    let _ = revoke(TargetAuthority::Unrestricted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coherent_target_binding_blocks_same_window_focus_protected_incarnation_and_stale_gen() {
        let g0 = revoke(TargetAuthority::UnrelatedFailOpen);
        assert!(is_scoped());
        assert_eq!(verify_live_target(100, 200, 42, 9001, true), None);

        // Unknown focus (focus_hwnd == 0) or missing incarnation cannot be admitted.
        let bad = admit_target(42, 9001, 100, 0);
        assert_eq!(bad.authority, TargetAuthority::ProtectedFailOpen);
        assert_eq!(verify_live_target(100, 200, 42, 9001, true), None);

        // Admit ordinary edit control (fg=100, focus=200, pid=42, inc=9001).
        let ok = admit_target(42, 9001, 100, 200);
        assert!(ok.generation > g0);
        assert_eq!(
            verify_live_target(100, 200, 42, 9001, true),
            Some(ok.generation)
        );
        assert!(verify_generation(ok.generation));

        // Same-window transition to a password/protected child HWND (201) fails open immediately!
        assert_eq!(verify_live_target(100, 201, 42, 9001, true), None);
        // Same HWND but dynamic protection denied fails open immediately!
        assert_eq!(verify_live_target(100, 200, 42, 9001, false), None);
        // Cross-window foreground switch fails open immediately!
        assert_eq!(verify_live_target(101, 200, 42, 9001, true), None);
        // PID reuse (different process incarnation timestamp) fails open immediately!
        assert_eq!(verify_live_target(100, 200, 42, 9002, true), None);

        // Moving focus to another admitted control advances generation, invalidating old queued commands.
        let ok2 = admit_target(42, 9001, 100, 202);
        assert!(ok2.generation > ok.generation);
        assert!(!verify_generation(ok.generation));
        assert!(verify_generation(ok2.generation));

        // Revocation clears target and advances generation.
        let g_rev = revoke(TargetAuthority::ProtectedFailOpen);
        assert!(g_rev > ok2.generation);
        assert!(!verify_generation(ok2.generation));
        assert_eq!(verify_live_target(100, 202, 42, 9001, true), None);

        reset_unrestricted();
        assert!(!is_scoped());
        assert!(verify_live_target(100, 200, 42, 9001, true).is_some());
    }

    #[test]
    fn hook_thread_generation_carries_original_verified_generation_without_locking() {
        assert_eq!(hook_thread_generation(), None);
        let ok = admit_target(42, 9001, 100, 200);
        let Some(verified_gen) = verify_live_target(100, 200, 42, 9001, true) else {
            assert!(verify_live_target(100, 200, 42, 9001, true).is_some());
            return;
        };
        set_hook_thread_generation(verified_gen);
        assert_eq!(hook_thread_generation(), Some(ok.generation));

        // Even if focus moves concurrently and advances STATE's generation, the
        // hook callback carries the ORIGINAL verified generation (which is then
        // rejected at execution time by verify_generation!).
        let next = admit_target(42, 9001, 100, 201);
        assert!(next.generation > verified_gen);
        assert_eq!(hook_thread_generation(), Some(verified_gen));
        assert!(!verify_generation(verified_gen));

        set_hook_thread_generation(0);
        assert_eq!(hook_thread_generation(), None);
        reset_unrestricted();
    }

    #[test]
    fn allows_fg_as_focus_only_for_positively_admitted_single_hwnd_targets() {
        let _ = revoke(TargetAuthority::UnrelatedFailOpen);
        assert!(!allows_fg_as_focus(100));

        // Distinct child HWND (100 != 200): must NOT treat fg as focus.
        let _ = admit_target(42, 9001, 100, 200);
        assert!(!allows_fg_as_focus(100));

        // Single-HWND UIA-verified target (fg == focus == 300): allowed only for 300.
        let _ = admit_target(42, 9001, 300, 300);
        assert!(allows_fg_as_focus(300));
        assert!(!allows_fg_as_focus(301));
        assert!(!allows_fg_as_focus(0));

        // Revoking immediately disallows fg-as-focus.
        let _ = revoke(TargetAuthority::ProtectedFailOpen);
        assert!(!allows_fg_as_focus(300));
        reset_unrestricted();
    }
}
