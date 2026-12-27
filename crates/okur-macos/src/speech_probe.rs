//! Content-free receipt for the one-shot native synthetic speech probe.
//! It is not an audible or ordinary-reader acceptance receipt.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SpeechProbe {
    pub observations: u32,
    pub first_onset_ms: u64,
    pub recovery_onset_ms: u64,
}

impl SpeechProbe {
    pub const STARTED: u32 = 1;
    pub const CANCELLED: u32 = 2;
    pub const RECOVERY_STARTED: u32 = 4;
    pub const RECOVERY_FINISHED: u32 = 8;
    pub const NATIVE_IDLE: u32 = 16;
    const REQUIRED: u32 = Self::STARTED
        | Self::CANCELLED
        | Self::RECOVERY_STARTED
        | Self::RECOVERY_FINISHED
        | Self::NATIVE_IDLE;

    /// Every independent delegate/control observation must be present. This
    /// does not certify audio output or native reader shutdown.
    pub fn passed(self) -> bool {
        self.observations == Self::REQUIRED
    }
}

/// Explicitly invokes only a fixed synthetic phrase. The helper owns AVSpeech
/// on the process main thread and releases it before returning. No permission
/// prompts, desktop capture, hooks, user content, or worker dispatch.
#[cfg(target_os = "macos")]
pub fn synthetic_speech() -> (SpeechProbe, i32) {
    extern "C" {
        fn aa_macos_synthetic_speech(out: *mut SpeechProbe) -> i32;
    }
    let mut probe = SpeechProbe::default();
    // SAFETY: out is an exact, exclusive C-layout object and is not retained.
    let status = unsafe { aa_macos_synthetic_speech(&mut probe) };
    (probe, status)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_observation_is_required_and_unknown_bits_are_rejected() {
        for missing in [
            SpeechProbe::STARTED,
            SpeechProbe::CANCELLED,
            SpeechProbe::RECOVERY_STARTED,
            SpeechProbe::RECOVERY_FINISHED,
            SpeechProbe::NATIVE_IDLE,
        ] {
            assert!(!SpeechProbe {
                observations: SpeechProbe::REQUIRED & !missing,
                ..SpeechProbe::default()
            }
            .passed());
        }
        assert!(!SpeechProbe {
            observations: SpeechProbe::REQUIRED | 32,
            ..SpeechProbe::default()
        }
        .passed());
        assert!(SpeechProbe {
            observations: SpeechProbe::REQUIRED,
            ..SpeechProbe::default()
        }
        .passed());
    }
}
