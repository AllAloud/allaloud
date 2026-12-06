//! Native macOS adapters for the shared AllAloud screen-reader runtime.
#[cfg(target_os = "macos")]
pub mod actions;
mod commands;
#[cfg(target_os = "macos")]
pub mod events;
pub mod focus_scope;
#[cfg(target_os = "macos")]
pub mod keyboard;
pub mod lab;
#[cfg(any(target_os = "macos", test))]
mod model;
#[cfg(target_os = "macos")]
mod scalar_service;
#[cfg(target_os = "macos")]
pub mod speech;
#[cfg(any(target_os = "macos", test))]
mod speech_queue;
#[cfg(target_os = "macos")]
mod speech_rust;
#[cfg(target_os = "macos")]
mod tap;
#[cfg(any(target_os = "macos", test))]
mod tap_policy;
#[cfg(any(target_os = "macos", test))]
pub mod text;
#[cfg(target_os = "macos")]
pub mod typed_focus;
pub mod window;
#[cfg(target_os = "macos")]
pub use xa11y_macos::reader_accessibility_trusted;

#[cfg(target_os = "macos")]
pub fn lab_fixture_allowed(pid: i32) -> bool {
    xa11y_macos::reader_application_matches(pid, &["org.allaloud.validation"])
}

#[cfg(target_os = "macos")]
pub(crate) fn secure_input_active() -> bool {
    extern "C" {
        fn aa_secure_input_active() -> bool;
    }
    unsafe { aa_secure_input_active() }
}

#[cfg(target_os = "macos")]
pub fn lab_text_allowed(pid: i32) -> bool {
    !secure_input_active()
        && xa11y_macos::reader_application_matches(
            pid,
            &["com.apple.TextEdit", "org.allaloud.validation"],
        )
        && !secure_input_active()
}

#[cfg(target_os = "macos")]
pub fn lab_fixture_frontmost(pid: i32) -> bool {
    xa11y_macos::reader_frontmost_pid() == Some(pid)
}

/// Content-free failure classification for the explicit synthetic fixture.
#[cfg(target_os = "macos")]
pub fn lab_fixture_guard_failure(pid: i32) -> Option<&'static str> {
    if !reader_accessibility_trusted() {
        Some("accessibility")
    } else if secure_input_active() {
        Some("secure-input")
    } else if !lab_fixture_allowed(pid) {
        Some("provider-identity")
    } else if !lab_fixture_frontmost(pid) {
        Some("foreground")
    } else if secure_input_active() {
        Some("secure-input")
    } else {
        None
    }
}

/// Run the Rust host off the main thread while servicing native callbacks.
#[cfg(target_os = "macos")]
pub fn on_main_run_loop(work: impl FnOnce() -> i32 + Send + 'static) -> i32 {
    use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopRunResult};
    use std::time::Duration;
    // A worker-owned loop previously lost AVSpeech callbacks. Keep this
    // native loop on the actual process main thread, not a Tokio worker.
    let Some(_main_thread) = objc2::MainThreadMarker::new() else {
        eprintln!("AllAloud: native main run loop must run on the main thread");
        return 1;
    };
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    loop {
        match rx.try_recv() {
            Ok(code) => {
                let _ = worker.join();
                speech_rust::shutdown_on_main();
                return code;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                let _ = worker.join();
                speech_rust::shutdown_on_main();
                return 1;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: kCFRunLoopDefaultMode is an Apple-owned static CFString.
            let result = CFRunLoop::run_in_mode(
                unsafe { kCFRunLoopDefaultMode },
                Duration::from_millis(20),
                false,
            );
            if matches!(result, CFRunLoopRunResult::Finished) {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
    }
}

/// Explicit lab only; exercises native tap lifecycle without examining input.
#[cfg(target_os = "macos")]
pub fn lab_tap_smoke() -> i32 {
    if !keyboard::input_permission() || !reader_accessibility_trusted() {
        println!(r#"{{"event":"tap_smoke","status":"permission-blocked"}}"#);
        return 77;
    }
    let passed = tap::lifecycle_smoke();
    println!(
        r#"{{"event":"tap_smoke","passed":{passed},"listen_only":true,"input_examined":false}}"#
    );
    if passed {
        0
    } else {
        1
    }
}
