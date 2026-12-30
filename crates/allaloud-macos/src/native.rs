//! Explicit synthetic fixture acquisition only. The public registry snapshot
//! does not guarantee pre-acquisition privacy, so the application uses a
//! small public Apple API seam for admission. No native handles escape it.
use crate::text::{context, MAX_TEXT_UNITS};
use allaloud_core::event::TextContext;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Preflight {
    pub accessibility: bool,
    pub input_monitoring: bool,
    pub secure_input: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FixtureError {
    PermissionDenied,
    Protected,
    WrongTarget,
    Stale,
    Oversize,
    Malformed,
    Unavailable,
}

#[repr(C)]
struct NativeSample {
    units: [u16; MAX_TEXT_UNITS],
    count: usize,
    start: usize,
    length: usize,
    title_verified: u32,
}
extern "C" {
    fn aa_macos_preflight(accessibility: *mut bool, input: *mut bool, secure: *mut bool);
    fn aa_macos_fixture_read(pid: i32, output: *mut NativeSample) -> i32;
}

/// Observation only: never prompt, install an event tap or start speech.
pub fn preflight() -> Preflight {
    let (mut accessibility, mut input_monitoring, mut secure_input) = (false, false, true);
    // SAFETY: each pointer is valid and exclusively borrowed for a synchronous call.
    unsafe { aa_macos_preflight(&mut accessibility, &mut input_monitoring, &mut secure_input) };
    Preflight {
        accessibility,
        input_monitoring,
        secure_input,
    }
}

/// Reuse the upstream registry instruction helper, without desktop content.
pub fn accessibility_grant_instructions() -> String {
    xa11y_macos::accessibility_grant_instructions()
}

/// Read a single bounded sample from the explicitly named synthetic fixture
/// PID. The native seam revalidates permission, secure input, process,
/// foreground/window/focus identity and role. It never falls back to AXValue.
pub fn read_fixture_text(pid: i32) -> Result<TextContext, FixtureError> {
    read_fixture_sample(pid).map(|sample| sample.text)
}

pub struct FixtureSample {
    pub text: TextContext,
    pub title_verified: bool,
}

/// Exact native title witness accompanies the fixture text. No arbitrary
/// window name is copied over FFI.
pub fn read_fixture_sample(pid: i32) -> Result<FixtureSample, FixtureError> {
    if pid <= 0 {
        return Err(FixtureError::WrongTarget);
    }
    let mut sample = NativeSample {
        units: [0; MAX_TEXT_UNITS],
        count: 0,
        start: 0,
        length: 0,
        title_verified: 0,
    };
    // SAFETY: the C function receives a valid exclusive pointer to an exact
    // C layout object and never retains it.
    let status = unsafe { aa_macos_fixture_read(pid, &mut sample) };
    match status {
        0 => {}
        1 => return Err(FixtureError::PermissionDenied),
        2 => return Err(FixtureError::Protected),
        3 => return Err(FixtureError::WrongTarget),
        4 => return Err(FixtureError::Stale),
        5 => return Err(FixtureError::Oversize),
        6 => return Err(FixtureError::Malformed),
        _ => return Err(FixtureError::Unavailable),
    }
    let units = sample
        .units
        .get(..sample.count)
        .ok_or(FixtureError::Oversize)?;
    let text = String::from_utf16(units).map_err(|_| FixtureError::Malformed)?;
    let parsed = context(text, sample.start, sample.length).ok_or(FixtureError::Malformed)?;
    if sample.title_verified != 1 {
        return Err(FixtureError::Stale);
    }
    Ok(FixtureSample {
        text: parsed,
        title_verified: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_pid_is_rejected_without_native_probe() {
        for pid in [-1, 0] {
            assert!(matches!(
                read_fixture_text(pid),
                Err(FixtureError::WrongTarget)
            ));
        }
    }
}
