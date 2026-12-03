//! Trusted AppKit application metadata, separate from remote AX objects.
//! The Objective-C exception helper returns failures, not fatal Rust panics.
use objc2::{exception, rc::autoreleasepool};
use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_foundation::NSString;

/// Return only a positive foreground PID; no activation or window enumeration.
pub fn reader_frontmost_pid() -> Option<i32> {
    autoreleasepool(|_| {
        exception::catch(|| {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            let pid = app.processIdentifier();
            (pid > 0 && !app.isTerminated()).then_some(pid)
        })
        .ok()
        .flatten()
    })
}

/// Exact bundle allowlist. No raw bundle identifiers or application contents
/// cross the adapter boundary. A disappeared process or exception fails closed.
pub fn reader_application_matches(pid: i32, allowlist: &[&str]) -> bool {
    if pid <= 0 || allowlist.is_empty() {
        return false;
    }
    autoreleasepool(|_| {
        exception::catch(|| {
            let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            else {
                return false;
            };
            let Some(identifier) = app.bundleIdentifier() else {
                return false;
            };
            let matched = allowlist
                .iter()
                .any(|name| identifier.isEqualToString(&NSString::from_str(name)));
            matched && !app.isTerminated() && app.processIdentifier() == pid
        })
        .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_application_identity_fails_closed() {
        assert!(!reader_application_matches(-1, &["com.apple.TextEdit"]));
        assert!(!reader_application_matches(0, &["org.allaloud.validation"]));
        assert!(!reader_application_matches(
            i32::MAX,
            &["org.allaloud.validation"]
        ));
        assert!(!reader_application_matches(1, &[]));
    }
    #[test]
    fn current_process_identity_is_exact() {
        autoreleasepool(|_| {
            let pid = NSRunningApplication::currentApplication().processIdentifier();
            assert_eq!(u32::try_from(pid).ok(), Some(std::process::id()));
            assert!(!reader_application_matches(
                pid,
                &["org.allaloud.test.nonexistent"]
            ));
        });
    }
}
