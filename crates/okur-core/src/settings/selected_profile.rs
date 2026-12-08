//! Explicit first selected-native-profile scope. Native IDs are opaque;
//! the provider, not a display-name match, verifies exact identity.
use super::{Synthesizer, VoiceSettings};
use crate::semantic_contract::ErrorCode;

#[derive(Clone, PartialEq, Eq)]
pub struct SelectedProfile {
    pub voice_id: Option<String>,
    pub rate: i32,
    pub volume: u16,
}

impl SelectedProfile {
    pub fn from_voice(voice: &VoiceSettings) -> Result<Self, ErrorCode> {
        if voice.synthesizer != Synthesizer::Sapi5 {
            return Err(ErrorCode::Unsupported);
        }
        if voice.voice.as_ref().is_some_and(|id| id.len() > 4096) {
            return Err(ErrorCode::InvalidBoundary);
        }
        let profile = Self {
            voice_id: voice.voice.clone(),
            rate: voice.rate,
            volume: voice.volume,
        };
        profile.validate()?;
        // This first vertical route verifies native rate/volume and exact
        // token, not arbitrary pitch, context, or renderer configuration.
        let mut supported = VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            profile: voice.profile.clone(),
            ..VoiceSettings::default()
        };
        profile.apply_to(&mut supported);
        if supported != *voice {
            return Err(ErrorCode::Unsupported);
        }
        Ok(profile)
    }

    pub fn validate(&self) -> Result<(), ErrorCode> {
        if !(-10..=10).contains(&self.rate)
            || self.volume > 100
            || self
                .voice_id
                .as_ref()
                .is_some_and(|id| id.is_empty() || id.len() > 4096 || id.contains('\0'))
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        Ok(())
    }

    pub fn apply_to(&self, voice: &mut VoiceSettings) {
        voice.voice.clone_from(&self.voice_id);
        voice.rate = self.rate;
        voice.volume = self.volume;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyResult {
    Applied,
    Rejected,
    Uncertain,
}

/// Explicitly attached by the selected native owner. No ordinary legacy
/// configure call can implement this by merely queuing a request.
pub trait SelectedProfileControl: Send {
    /// Complete locally verified installed snapshot, no native calls on UI.
    fn catalog(&self) -> Vec<crate::speech::InstalledVoice>;
    fn current(&self) -> Result<SelectedProfile, ErrorCode>;
    fn request(
        &self,
        previous: SelectedProfile,
        requested: SelectedProfile,
    ) -> Result<u64, ErrorCode>;
    /// Only returns Applied for the exact request and fresh selected route.
    /// Busy leaves the original request/receipt intact. If the core's
    /// original settings no longer match, abandon it before persistence.
    fn result(&self, revision: u64, still_current: bool) -> Result<Option<ApplyResult>, ErrorCode>;
}
