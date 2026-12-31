//! Opt-in connection of portable multilingual planning to the existing runtime
//! session fence. Native owners still own their one synthesizer, credit ledger,
//! focus validation, native callbacks and retirement. This does not start audio.
use std::sync::Arc;

use crate::SessionGate;
pub mod pipeline;
pub mod profile;
pub use allaloud_language::{
    document::{self, Admission, DocumentFragment, DocumentPlanner, Status as DocumentStatus},
    marks,
    owner::{self, Parent},
    session::{DocumentSession, Error as PlanError, Next, PLAN_BACKING_BYTES},
    Hint, Language, Literal, Mode as LanguageMode, Profile, Provenance, Voice,
};
pub use pipeline::{
    canonical_multilingual_settings, drain_fake_pipeline, retain_native_sample,
    AudioDeliveryMetrics, AudioLifecycleState, CallbackOutcome, EnqueueReceipt,
    FakeNativeSynthesizer, MultilingualSpeechPipeline, NativeCallback, NativeCallbackKind,
    NativeSpeechSink, PipelineError, PipelineMetrics, PlannedChild, RecordedSpeech, SinkError,
    SpeechKind, SpeechPriority, VerifiedTuning, MAX_CHILDREN_PER_UTTERANCE, MAX_PIPELINE_QUEUE,
};
pub use profile::{
    classify_linux_ssip_availability, classify_macos_avspeech_availability,
    classify_windows_onecore_availability, classify_windows_sapi5_availability,
    resolve_with_safe_fallback, Availability, CatalogVoice, FallbackAction, OwnedCatalogVoice,
    ResolvedVoiceBinding, SafeProfileResolution, VoiceFallbackNotice, VoiceStatus,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateError {
    Stale,
    InvalidIdentity,
    Plan(PlanError),
}

/// Bind a speech parent to the existing session, focus generation, document
/// epoch and output epoch. The native owner still checks source revision,
/// profile and manager generations and the live native target before effects.
pub struct SpeechFence {
    gate: Arc<SessionGate>,
    target_generation: u64,
    document_epoch: u64,
    parent: Parent,
}

impl SpeechFence {
    pub fn capture(
        gate: Arc<SessionGate>,
        utterance: u64,
        source_revision: u64,
        profile_generation: u64,
        manager_generation: u64,
    ) -> Result<Self, GateError> {
        if [
            gate.session_id(),
            utterance,
            source_revision,
            profile_generation,
            manager_generation,
        ]
        .contains(&0)
        {
            return Err(GateError::InvalidIdentity);
        }
        let target_generation = gate.generation();
        let document_epoch = gate.document_epoch();
        let output_epoch = gate.output_epoch();
        let parent = Parent {
            session: gate.session_id(),
            utterance,
            source_revision,
            profile_generation,
            manager_generation,
            output_epoch,
        };
        let binding = Self {
            gate,
            target_generation,
            document_epoch,
            parent,
        };
        binding.current(source_revision, profile_generation, manager_generation)?;
        Ok(binding)
    }

    /// Must be called immediately before each admission/dispatch/progress
    /// action. Invalidation must cancel the original owner; it does not prove
    /// native backing release. Retirement callbacks retain the original parent.
    pub fn current(
        &self,
        source_revision: u64,
        profile_generation: u64,
        manager_generation: u64,
    ) -> Result<Parent, GateError> {
        if self.gate.is_retired()
            || self.gate.generation() != self.target_generation
            || self.gate.document_epoch() != self.document_epoch
            || !self.gate.accept_output_callback(self.parent.output_epoch)
            || source_revision != self.parent.source_revision
            || profile_generation != self.parent.profile_generation
            || manager_generation != self.parent.manager_generation
        {
            return Err(GateError::Stale);
        }
        Ok(self.parent)
    }

    /// Stale owner identity is used only to cancel and retire old backing.
    pub fn retirement_parent(&self) -> Parent {
        self.parent
    }

    /// Create the opt-in bounded source adapter after existing owner credit has
    /// been reserved. Protected/unknown and Off remain explicit refusals/bypass.
    #[allow(clippy::too_many_arguments)]
    pub fn open<'a>(
        &self,
        admission: Admission,
        profile: Profile<'a>,
        hints: &'a [Hint],
        literals: &'a [Literal],
        manual: Option<Language>,
        plan_credit: usize,
        child_credit_limit: usize,
    ) -> Result<DocumentSession<'a>, GateError> {
        let p = self.current(
            self.parent.source_revision,
            profile.generation,
            self.parent.manager_generation,
        )?;
        DocumentSession::new(
            p,
            admission,
            profile,
            hints,
            literals,
            manual,
            plan_credit,
            child_credit_limit,
        )
        .map_err(GateError::Plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use allaloud_language::{owner::LeaseState, Mode};

    fn profile() -> Profile<'static> {
        Profile {
            mode: Mode::Auto,
            default: Language::En,
            fallback: None,
            generation: 4,
            voices: ["en", "he", "ru"].map(|id| {
                Some(Voice {
                    provider: "verified-local",
                    opaque_id: id,
                    rate: 0,
                    available: true,
                    offline: true,
                })
            }),
        }
    }

    #[test]
    fn actual_runtime_gate_revokes_planning_but_not_retirement_identity() -> Result<(), &'static str>
    {
        for invalidate in [
            SessionGate::advance_generation,
            SessionGate::advance_document_epoch,
            SessionGate::advance_output_epoch,
        ] {
            let gate = SessionGate::new(1);
            let Ok(fence) = SpeechFence::capture(Arc::clone(&gate), 2, 3, 4, 5) else {
                return Err("capture should succeed");
            };
            let Ok(mut plan) = fence.open(
                Admission::Ordinary,
                profile(),
                &[],
                &[],
                None,
                PLAN_BACKING_BYTES,
                8192,
            ) else {
                return Err("plan should open");
            };
            let Ok(parent) = fence.current(3, 4, 5) else {
                return Err("gate should be current");
            };
            assert_eq!(plan.feed(parent, b"hello", true), Ok(()));
            assert!(matches!(plan.next(parent, |_| {}), Ok(Next::Ready { .. })));
            let Ok(res) = plan.reserve_ready(parent, 1024, 1024) else {
                return Err("reserve should succeed");
            };
            invalidate(&gate);
            assert_eq!(fence.current(3, 4, 5), Err(GateError::Stale));
            assert_eq!(plan.cancel(fence.retirement_parent()), Ok(()));
            assert_eq!(plan.retained_child_bytes(), 1024);
            assert!(plan.release_unsubmitted(res.child).is_ok());
            assert_eq!(plan.state(), LeaseState::Retired);
        }
        Ok(())
    }

    #[test]
    fn source_profile_manager_and_retired_gate_are_checked() -> Result<(), &'static str> {
        let gate = SessionGate::new(1);
        let Ok(fence) = SpeechFence::capture(Arc::clone(&gate), 2, 3, 4, 5) else {
            return Err("capture should succeed");
        };
        assert_eq!(fence.current(2, 4, 5), Err(GateError::Stale));
        assert_eq!(fence.current(3, 8, 5), Err(GateError::Stale));
        assert_eq!(fence.current(3, 4, 8), Err(GateError::Stale));
        assert!(fence
            .open(
                Admission::Protected,
                profile(),
                &[],
                &[],
                None,
                PLAN_BACKING_BYTES,
                8192
            )
            .is_err());
        assert!(fence
            .open(
                Admission::Ordinary,
                Profile {
                    mode: Mode::Off,
                    ..profile()
                },
                &[],
                &[],
                None,
                PLAN_BACKING_BYTES,
                8192
            )
            .is_err());
        gate.retire();
        assert_eq!(fence.current(3, 4, 5), Err(GateError::Stale));
        Ok(())
    }
}
