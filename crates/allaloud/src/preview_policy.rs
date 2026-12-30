//! Content-free admission policy for the supervised, benign preview preflight.
//! The readiness frame is necessary framing, not authentication or evidence
//! that an external supervisor owns the child process.
use std::io::Read;

const FRAME_PREFIX: &str = "AllAloud-supervised-preview-check-v1";
const SESSION_FRAME_PREFIX: &str = "AllAloud-supervised-session-v1";
const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";
pub(crate) const MAX_HOLD_MS: u64 = 10_000;
pub(crate) const MAX_SESSION_HOLD_MS: u64 = 60_000;

pub(crate) fn valid_hold(ms: u64) -> bool {
    (1..=MAX_HOLD_MS).contains(&ms)
}

pub(crate) fn valid_session_hold(ms: u64) -> bool {
    (1..=MAX_SESSION_HOLD_MS).contains(&ms)
}

/// A lease ID is caller-generated, unique to one supervised child. It is
/// not an authentication secret but prevents accidental stop of another
/// preview after our bounded lease has expired.
pub(crate) fn valid_lease_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

pub(crate) fn frame_for(id: &str) -> Option<Vec<u8>> {
    valid_lease_id(id).then(|| format!("{FRAME_PREFIX} {id}\n").into_bytes())
}

pub(crate) fn session_frame_for(id: &str) -> Option<Vec<u8>> {
    valid_lease_id(id).then(|| format!("{SESSION_FRAME_PREFIX} {id}\n").into_bytes())
}

pub(crate) fn stop_name(id: &str) -> Option<String> {
    valid_lease_id(id).then(|| format!(r"Local\AllAloud-supervised-preview-stop-{id}"))
}

pub(crate) fn verify_frame(input: impl Read, expected: &[u8]) -> bool {
    // Read at most exact frame + one known BOM + one trailing byte.
    // EOF is required, so a prefix or extra input is never admission.
    let mut observed = Vec::with_capacity(UTF8_BOM.len() + expected.len() + 1);
    input
        .take((UTF8_BOM.len() + expected.len() + 1) as u64)
        .read_to_end(&mut observed)
        .is_ok()
        && (observed == expected || observed.strip_prefix(UTF8_BOM) == Some(expected))
}

/// No native handle or user content is admitted here. Unknown facts refuse
/// the preflight. Only ordinary medium-integrity interactive users are in scope.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Facts<'a> {
    pub session: Option<u32>,
    pub token_session: Option<u32>,
    pub sid: Option<&'a str>,
    pub integrity: Option<u32>,
    pub elevated: Option<bool>,
    pub ui_access: Option<bool>,
    pub station: Option<&'a str>,
    pub thread_desktop: Option<&'a str>,
    pub input_desktop: Option<&'a str>,
}

impl Facts<'_> {
    pub(crate) fn admit(self, require_active_input: bool) -> Result<(), &'static str> {
        if !self.session.is_some_and(|id| id != 0) || self.token_session != self.session {
            return Err("session");
        }
        if !self.sid.is_some_and(|sid| {
            !sid.is_empty() && !matches!(sid, "S-1-5-18" | "S-1-5-19" | "S-1-5-20")
        }) || self.integrity != Some(0x2000)
            || self.elevated != Some(false)
            || self.ui_access != Some(false)
        {
            return Err("token");
        }
        if !self
            .station
            .is_some_and(|name| name.eq_ignore_ascii_case("WinSta0"))
            || !self
                .thread_desktop
                .is_some_and(|name| name.eq_ignore_ascii_case("Default"))
        {
            return Err("desktop");
        }
        if require_active_input
            && !self
                .input_desktop
                .is_some_and(|name| name.eq_ignore_ascii_case("Default"))
        {
            return Err("input-desktop");
        }
        Ok(())
    }
}

/// Native resources are structurally owned in retirement order: stop endpoint
/// first, then desktop lock. A failed subsequent admission drops the lock.
pub(crate) struct OrderedLease<S, L> {
    _stop: S,
    _desktop_lock: L,
}

/// There is deliberately no takeover callback in this interface. Admission is
/// checked both before and after attempting the exclusive lock. Only then can
/// the independent stop endpoint be established.
pub(crate) fn acquire_ordered<S, L>(
    mut admit: impl FnMut() -> Result<(), &'static str>,
    lock: impl FnOnce() -> Result<L, &'static str>,
    stop: impl FnOnce() -> Result<S, &'static str>,
) -> Result<OrderedLease<S, L>, &'static str> {
    admit()?;
    let lock = lock()?;
    admit()?;
    let stop = stop()?;
    Ok(OrderedLease {
        _stop: stop,
        _desktop_lock: lock,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordinary() -> Facts<'static> {
        Facts {
            session: Some(3),
            token_session: Some(3),
            sid: Some("S-1-5-21-fixture"),
            integrity: Some(0x2000),
            elevated: Some(false),
            ui_access: Some(false),
            station: Some("WinSta0"),
            thread_desktop: Some("Default"),
            input_desktop: Some("Default"),
        }
    }

    #[test]
    fn readiness_frame_requires_exact_eof_and_matching_lease() -> Result<(), &'static str> {
        let id = "0123456789abcdef0123456789abcdef";
        let ready = frame_for(id).ok_or("valid lease")?;
        assert!(verify_frame(ready.as_slice(), &ready));
        let session_ready = session_frame_for(id).ok_or("valid session lease")?;
        assert!(verify_frame(session_ready.as_slice(), &session_ready));
        assert!(!verify_frame(ready.as_slice(), &session_ready));
        assert!(session_frame_for("invalid").is_none());
        let bom = [UTF8_BOM, ready.as_slice()].concat();
        assert!(verify_frame(bom.as_slice(), &ready));
        let trailing = [ready.as_slice(), b"x"].concat();
        let twice_bom = [UTF8_BOM, UTF8_BOM, ready.as_slice()].concat();
        let mismatched = frame_for("ffffffffffffffffffffffffffffffff").ok_or("valid lease")?;
        for invalid in [
            b"".as_slice(),
            b"AllAloud-supervised-preview-check-v1".as_slice(),
            b"AllAloud-supervised-preview-check-v1\r\n".as_slice(),
            b"AllAloud-portable-supervised-v1\n".as_slice(),
            b"AllAloud-native-reading-supervised-v1\n".as_slice(),
            trailing.as_slice(),
            twice_bom.as_slice(),
            mismatched.as_slice(),
        ] {
            assert!(!verify_frame(invalid, &ready));
        }
        assert!(!verify_frame(std::io::repeat(b'x'), &ready));
        Ok(())
    }

    #[test]
    fn independent_stop_name_cannot_be_reused_for_another_lease_or_namespace() {
        let a = "0123456789abcdef0123456789abcdef";
        let b = "ffffffffffffffffffffffffffffffff";
        assert!(valid_lease_id(a));
        assert!(valid_lease_id(b));
        assert_ne!(stop_name(a), stop_name(b));
        assert_eq!(
            stop_name(a).as_deref(),
            Some(r"Local\AllAloud-supervised-preview-stop-0123456789abcdef0123456789abcdef")
        );
        for invalid in [
            "",
            "ffffffff",
            "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
            r"Global\AllAloud-stop-Default",
            "000000000000000000000000000000000",
            "0000000000000000000000000000000z",
        ] {
            assert!(!valid_lease_id(invalid));
            assert!(stop_name(invalid).is_none());
            assert!(frame_for(invalid).is_none());
        }
    }

    #[test]
    fn preview_refuses_unknown_privileged_noninteractive_and_secure_contexts() {
        let good = ordinary();
        assert_eq!(good.admit(true), Ok(()));
        for (facts, reason) in [
            (
                Facts {
                    session: None,
                    ..good
                },
                "session",
            ),
            (
                Facts {
                    session: Some(0),
                    token_session: Some(0),
                    ..good
                },
                "session",
            ),
            (
                Facts {
                    token_session: Some(4),
                    ..good
                },
                "session",
            ),
            (
                Facts {
                    token_session: None,
                    ..good
                },
                "session",
            ),
            (Facts { sid: None, ..good }, "token"),
            (
                Facts {
                    sid: Some(""),
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    sid: Some("S-1-5-18"),
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    sid: Some("S-1-5-19"),
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    sid: Some("S-1-5-20"),
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    integrity: None,
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    integrity: Some(0x1000),
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    integrity: Some(0x3000),
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    elevated: None,
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    elevated: Some(true),
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    ui_access: None,
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    ui_access: Some(true),
                    ..good
                },
                "token",
            ),
            (
                Facts {
                    station: None,
                    ..good
                },
                "desktop",
            ),
            (
                Facts {
                    station: Some("Service"),
                    ..good
                },
                "desktop",
            ),
            (
                Facts {
                    thread_desktop: None,
                    ..good
                },
                "desktop",
            ),
            (
                Facts {
                    thread_desktop: Some("Winlogon"),
                    ..good
                },
                "desktop",
            ),
            (
                Facts {
                    input_desktop: None,
                    ..good
                },
                "input-desktop",
            ),
            (
                Facts {
                    input_desktop: Some("Winlogon"),
                    ..good
                },
                "input-desktop",
            ),
        ] {
            assert_eq!(facts.admit(true), Err(reason));
        }
    }

    #[test]
    fn stop_target_remains_local_even_when_input_desktop_switches() {
        let good = ordinary();
        for input_desktop in [None, Some("Winlogon")] {
            let changed = Facts {
                input_desktop,
                ..good
            };
            // Starts refuse. A stop helper already on Default may still signal
            // the isolated preview event while the active input desktop changes.
            assert!(changed.admit(true).is_err());
            assert_eq!(changed.admit(false), Ok(()));
        }
        assert!(Facts {
            thread_desktop: Some("Winlogon"),
            ..good
        }
        .admit(false)
        .is_err());
    }

    #[test]
    fn ordered_lease_never_takes_over_and_rolls_back_on_each_failure() {
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;
        struct Resource {
            name: &'static str,
            trace: Rc<RefCell<Vec<&'static str>>>,
        }
        impl Drop for Resource {
            fn drop(&mut self) {
                self.trace.borrow_mut().push(self.name);
            }
        }
        // Failure stages 1: initial admission; 2: incumbent lock; 3: post-lock
        // admission; 4: independent stop creation; 5: success.
        for stage in 1..=5 {
            let trace = Rc::new(RefCell::new(Vec::new()));
            let admissions = Cell::new(0u8);
            let result = acquire_ordered(
                || {
                    trace.borrow_mut().push("admit");
                    let n = admissions.get() + 1;
                    admissions.set(n);
                    if stage == 1 || (stage == 3 && n == 2) {
                        Err("admission")
                    } else {
                        Ok(())
                    }
                },
                || {
                    trace.borrow_mut().push("lock");
                    if stage == 2 {
                        Err("desktop-owned")
                    } else {
                        Ok(Resource {
                            name: "drop-lock",
                            trace: Rc::clone(&trace),
                        })
                    }
                },
                || {
                    trace.borrow_mut().push("stop");
                    if stage == 4 {
                        Err("stop-endpoint")
                    } else {
                        Ok(Resource {
                            name: "drop-stop",
                            trace: Rc::clone(&trace),
                        })
                    }
                },
            );
            assert_eq!(result.is_ok(), stage == 5);
            drop(result);
            let expected: &[&str] = match stage {
                1 => &["admit"],
                2 => &["admit", "lock"],
                3 => &["admit", "lock", "admit", "drop-lock"],
                4 => &["admit", "lock", "admit", "stop", "drop-lock"],
                _ => &["admit", "lock", "admit", "stop", "drop-stop", "drop-lock"],
            };
            assert_eq!(trace.borrow().as_slice(), expected);
        }
    }

    #[test]
    fn bounded_hold_cannot_be_extended_by_input() {
        assert!(!valid_hold(0));
        assert!(valid_hold(1));
        assert!(valid_hold(MAX_HOLD_MS));
        assert!(!valid_hold(MAX_HOLD_MS + 1));
        assert!(!valid_hold(u64::MAX));
        assert!(!valid_session_hold(0));
        assert!(valid_session_hold(1));
        assert!(valid_session_hold(MAX_SESSION_HOLD_MS));
        assert!(!valid_session_hold(MAX_SESSION_HOLD_MS + 1));
        assert!(!valid_session_hold(u64::MAX));
    }
}
