//! The first explicit native selected-profile settings workflow. Keep the
//! old saved revision until the original native owner returns an exact
//! applied receipt. The ordinary legacy settings path is unchanged.
use super::ScreenReaderEngine;
use crate::{
    messages::msg,
    semantic_contract::ErrorCode,
    settings::{
        selected_profile::{ApplyResult, SelectedProfile, SelectedProfileControl},
        Settings, VoiceContexts, VoiceSettings,
    },
    settings_layers::{Scope, SettingsLayers},
};

pub(super) struct PendingProfile {
    revision: u64,
    previous: VoiceSettings,
    requested: VoiceSettings,
}

fn supported_layers(layers: &SettingsLayers) -> bool {
    !layers.session.contains_key("voice")
        && !layers.until_focus_moves.contains_key("voice")
        && !layers
            .applications
            .values()
            .any(|layer| layer.contains_key("voice"))
        && !layers
            .sites
            .values()
            .any(|layer| layer.contains_key("voice"))
}

impl ScreenReaderEngine {
    /// Explicit native owner opt-in only, after actual initial selection.
    /// First scope is global SAPI profile/rate/volume, no per-context or
    /// per-application voice overrides or startup wizard preview.
    pub fn set_selected_profile_control(
        &mut self,
        control: Box<dyn SelectedProfileControl>,
    ) -> Result<(), ErrorCode> {
        if self.selected_profile_control.is_some()
            || self.ui.is_none()
            || self.settings_store.is_none()
            || !supported_layers(&self.settings_layers)
            || self.settings.voice.contexts != VoiceContexts::default()
            || self.rate_change != 0
            || self.startup_wizard.is_some()
        {
            return Err(ErrorCode::Unsupported);
        }
        if SelectedProfile::from_voice(&self.settings.voice)? != control.current()? {
            return Err(ErrorCode::Stale);
        }
        self.selected_profile_control = Some(control);
        Ok(())
    }

    pub(super) fn selected_profile_enabled(&self) -> bool {
        self.selected_profile_control.is_some()
    }

    pub(super) fn profile_status(&mut self, words: String) {
        self.selected_profile_status = Some(words);
    }

    pub(super) fn unsupported_profile_change(&mut self) {
        self.profile_status(msg::selected_profile_unsupported().to_string());
    }

    /// Return true when the selected-owner workflow handled the edit
    /// (including refusal). Never fall through to legacy configure/save.
    pub(super) fn defer_selected_profile(
        &mut self,
        scope: &Scope,
        before: &Settings,
        after: &Settings,
        temporary: &[(&'static str, crate::ui::settings::Lifetime)],
    ) -> bool {
        let Some(control) = self.selected_profile_control.as_ref() else {
            return false;
        };
        if self.pending_selected_profile.is_some() {
            self.profile_status(msg::selected_profile_pending().to_string());
            return true;
        }
        if before.voice == after.voice {
            return false;
        }
        let global = self.settings_layers.resolve(None, None);
        let mut allowed = before.clone();
        allowed.voice = after.voice.clone();
        let mut allowed_voice = before.voice.clone();
        let previous = SelectedProfile::from_voice(&before.voice);
        let requested = SelectedProfile::from_voice(&after.voice);
        let (Ok(previous), Ok(requested)) = (previous, requested) else {
            self.unsupported_profile_change();
            return true;
        };
        requested.apply_to(&mut allowed_voice);
        // The profile label is metadata, not evidence of native selection.
        allowed_voice.profile.clone_from(&after.voice.profile);
        if *scope != Scope::Global
            || !temporary.is_empty()
            || !supported_layers(&self.settings_layers)
            || before.voice != global.voice
            || before.voice != self.settings.voice
            || after.voice.contexts != VoiceContexts::default()
            || allowed != *after
            || allowed_voice != after.voice
            || previous == requested
        {
            self.unsupported_profile_change();
            return true;
        }
        match control.request(previous, requested) {
            Ok(revision) => {
                self.pending_selected_profile = Some(PendingProfile {
                    revision,
                    previous: before.voice.clone(),
                    requested: after.voice.clone(),
                });
                self.profile_status(msg::selected_profile_pending().to_string());
            }
            Err(ErrorCode::Busy) => {
                self.profile_status(msg::selected_profile_pending().to_string())
            }
            Err(_) => self.profile_status(msg::selected_profile_rejected().to_string()),
        }
        true
    }

    /// Poll the existing owner mailbox without waiting for the native call.
    /// Persist only the exact verified revision, using the original layers
    /// and the current unrelated settings (not a stale full snapshot).
    pub(super) fn poll_selected_profile(&mut self) {
        let (Some(control), Some(pending)) = (
            self.selected_profile_control.as_ref(),
            self.pending_selected_profile.as_ref(),
        ) else {
            return;
        };
        let before = self.settings_layers.resolve(None, None);
        let current = supported_layers(&self.settings_layers)
            && before.voice == pending.previous
            && self.settings.voice == pending.previous;
        let result = match control.result(pending.revision, current) {
            Ok(Some(result)) => result,
            Ok(None) | Err(ErrorCode::Busy) => return,
            Err(_) => ApplyResult::Uncertain,
        };
        let Some(pending) = self.pending_selected_profile.take() else {
            return;
        };
        match result {
            ApplyResult::Applied if current => {
                let mut after = before.clone();
                after.voice = pending.requested;
                // Existing layer/history/persistence path, but no second
                // native configure. Bypass only the request interception.
                self.commit_settings(&Scope::Global, &before, &after, &[]);
                self.profile_status(msg::selected_profile_applied().to_string());
            }
            ApplyResult::Rejected => {
                self.profile_status(msg::selected_profile_rejected().to_string());
            }
            _ => self.profile_status(msg::selected_profile_uncertain().to_string()),
        }
    }

    pub(super) fn selected_profile_notice(&mut self) -> Option<String> {
        if self.message_box.is_some() || self.speech.is_speaking() {
            return None;
        }
        let words = self.selected_profile_status.take()?;
        // Existing native accessible message box works even without speech.
        // No replacement of another open box, no forced speech interruption.
        if self.ui.is_some() {
            self.show_message_box(words.clone());
        } else {
            self.speech.speak_message(&words, false);
        }
        Some(words)
    }
}
