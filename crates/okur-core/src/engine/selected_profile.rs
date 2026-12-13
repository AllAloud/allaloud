//! The first explicit native selected-profile settings workflow. Keep the
//! old saved revision until the original native owner returns an exact
//! applied receipt. The ordinary legacy settings path is unchanged.
use super::ScreenReaderEngine;
use crate::{
    messages::msg,
    semantic_contract::ErrorCode,
    settings::{
        selected_profile::{ApplyResult, SelectedProfile, SelectedProfileControl},
        Settings, SpeechMode, VoiceContexts, VoiceSettings,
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
            || self.settings.speech_mode != SpeechMode::Full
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
        if before.speech_mode != SpeechMode::Full || after.speech_mode != SpeechMode::Full {
            self.unsupported_profile_change();
            return true;
        }
        if before.voice == after.voice {
            if self.selected_settings_only {
                if before != after || *scope != Scope::Global || !temporary.is_empty() {
                    self.unsupported_profile_change();
                }
                // Closing an unchanged private draft must not invoke the
                // ordinary save path, including on an exact-byte restart.
                return true;
            }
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
            Err(ErrorCode::Busy) => self.profile_status(msg::selected_profile_busy().to_string()),
            Err(ErrorCode::Stale | ErrorCode::OutcomeUnknown | ErrorCode::Fault) => {
                self.profile_status(msg::selected_profile_uncertain().to_string());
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
                if self.selected_settings_only {
                    // The original native owner returned Applied for this exact
                    // request and still-current revision; never log a draft.
                    eprintln!(
                        "private_settings_applied_profile_json {}",
                        serde_json::json!({
                            "voice_id": after.voice.voice,
                            "rate": after.voice.rate,
                            "volume": after.voice.volume,
                        })
                    );
                }
                // Existing layer/history/persistence path, but no second
                // native configure. Bypass only the request interception.
                self.commit_settings(&Scope::Global, &before, &after, &[]);
                self.selected_settings_save_pending = self.selected_settings_only;
                self.profile_status(msg::selected_profile_applied().to_string());
            }
            ApplyResult::Rejected => {
                self.profile_status(msg::selected_profile_rejected().to_string());
            }
            _ => self.profile_status(msg::selected_profile_uncertain().to_string()),
        }
    }

    /// During the private reader phase the host does not accept unrelated
    /// UI actions. Keep startup recovery receipts for the explicit modal.
    pub fn defer_selected_settings_notices(&mut self) {
        self.defer_selected_settings_notices = true;
    }

    /// A private preview may enter the existing settings workflow only
    /// from a clean original engine state. The host separately retires
    /// all original reading and native output before opening.
    pub fn selected_settings_transition_ready(&self) -> bool {
        self.selected_profile_enabled()
            && !self.selected_settings_only
            && self.settings.speech_mode == SpeechMode::Full
            && self.settings_tree.is_none()
            && self.settings_dialog.is_none()
            && self.voice_adjustment.is_none()
            && self.message_box.is_none()
            && self.pending_selected_profile.is_none()
            && self.selected_profile_status.is_none()
    }

    /// Private settings-only entry: no reader command or modeled key.
    /// The host calls this after actual native readiness, not at attach.
    pub fn open_selected_settings(&mut self) -> Result<(), ErrorCode> {
        if !self.selected_profile_enabled()
            || self.selected_settings_only
            || self.settings.speech_mode != SpeechMode::Full
            || self.settings_tree.is_some()
        {
            return Err(ErrorCode::Unsupported);
        }
        self.selected_settings_only = true;
        self.defer_selected_settings_notices = false;
        self.app_mode = super::AppMode::NativeControl;
        self.open_settings(crate::ui::settings_tree::Flavor::Center);
        if self.settings_tree.is_none() {
            return Err(ErrorCode::Fault);
        }
        Ok(())
    }

    /// Only the current private settings or status dialog can act.
    pub fn selected_settings_ui(&mut self, message: &crate::ui::FromUi) -> bool {
        if !self.selected_settings_only {
            return false;
        }
        let id = super::dialog_of(message);
        let settings = self
            .settings_tree
            .as_ref()
            .is_some_and(|tree| id == Some(tree.id) || (id.is_some() && id == tree.question()));
        if !settings && !self.is_message_box_event(message) {
            return false;
        }
        if !self.selected_settings_shown && matches!(message, crate::ui::FromUi::DialogShown { .. })
        {
            if let Some(tree) = self
                .settings_tree
                .as_ref()
                .filter(|tree| id == Some(tree.id))
            {
                self.selected_settings_shown = true;
                if let (Some(ui), Some(focus)) = (&self.ui, tree.private_initial_focus()) {
                    ui.send(focus);
                }
            }
        }
        // A close or change before the real UI acknowledges its opening
        // is not evidence of an interactive session.
        if !self.selected_settings_shown {
            return false;
        }
        self.handle_ui_event(message);
        true
    }

    /// Existing owner service tick, no page, input or reading acquisition.
    /// Closing the dialog is terminal only after the actual save receipt
    /// and every displayed status has been acknowledged.
    pub fn selected_settings_shown(&self) -> bool {
        self.selected_settings_shown
    }

    pub fn selected_settings_tick(&mut self) -> bool {
        if !self.selected_settings_only || !self.selected_settings_shown {
            return false;
        }
        self.poll_selected_profile();
        if self.selected_profile_notice().is_none() {
            self.settings_notice();
        }
        self.settings_tree.is_none()
            && self.message_box.is_none()
            && self.pending_selected_profile.is_none()
            && self.selected_profile_status.is_none()
            && !self.selected_settings_save_pending
    }

    pub(super) fn selected_profile_notice(&mut self) -> Option<String> {
        if self.defer_selected_settings_notices
            || self.message_box.is_some()
            || self.speech.is_speaking()
        {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        settings::{RecordingSettingsStore, Synthesizer},
        speech::{InstalledVoice, MockSpeechOutput},
        ui::RecordingUiHost,
        AomNode, Role, VirtualBuffer, VirtualCursor,
    };
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    };

    struct Control {
        initial: SelectedProfile,
        busy: Arc<AtomicBool>,
        requests: Arc<AtomicUsize>,
    }
    impl SelectedProfileControl for Control {
        fn catalog(&self) -> Vec<InstalledVoice> {
            vec![InstalledVoice {
                id: "exact-id".into(),
                name: "Friendly voice".into(),
            }]
        }
        fn current(&self) -> Result<SelectedProfile, ErrorCode> {
            Ok(self.initial.clone())
        }
        fn request(&self, _: SelectedProfile, _: SelectedProfile) -> Result<u64, ErrorCode> {
            self.requests.fetch_add(1, Ordering::Relaxed);
            if self.busy.load(Ordering::Acquire) {
                Err(ErrorCode::Busy)
            } else {
                Ok(7)
            }
        }
        fn result(&self, _: u64, _: bool) -> Result<Option<ApplyResult>, ErrorCode> {
            Ok(None)
        }
    }

    #[test]
    fn selected_profile_busy_is_not_an_accepted_pending_revision() -> Result<(), ErrorCode> {
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(0, Role::Document))),
            Box::new(MockSpeechOutput::new()),
        );
        let mut before = Settings::default();
        before.voice.synthesizer = Synthesizer::Sapi5;
        engine.set_settings(before.clone());
        engine.set_ui(Box::new(RecordingUiHost::default()));
        let store = RecordingSettingsStore::default();
        engine.set_settings_store(Box::new(store.clone()));
        let busy = Arc::new(AtomicBool::new(true));
        let requests = Arc::new(AtomicUsize::new(0));
        engine.set_selected_profile_control(Box::new(Control {
            initial: SelectedProfile::from_voice(&before.voice)?,
            busy: busy.clone(),
            requests: requests.clone(),
        }))?;
        let mut after = before.clone();
        after.voice.rate = 4;
        assert!(engine.defer_selected_profile(&Scope::Global, &before, &after, &[]));
        assert!(engine.pending_selected_profile.is_none());
        assert_eq!(
            engine.selected_profile_status.as_deref(),
            Some(msg::selected_profile_busy().as_str())
        );
        assert!(store.take().is_empty());
        busy.store(false, Ordering::Release);
        assert!(engine.defer_selected_profile(&Scope::Global, &before, &after, &[]));
        assert_eq!(
            engine.pending_selected_profile.as_ref().map(|p| p.revision),
            Some(7)
        );
        assert_eq!(
            engine.selected_profile_status.as_deref(),
            Some(msg::selected_profile_pending().as_str())
        );
        assert!(engine.defer_selected_profile(&Scope::Global, &before, &after, &[]));
        assert_eq!(requests.load(Ordering::Relaxed), 2);
        assert_eq!(
            engine.pending_selected_profile.as_ref().map(|p| p.revision),
            Some(7)
        );
        assert!(store.take().is_empty());
        Ok(())
    }

    #[test]
    fn selected_profile_settings_only_ui_requires_shown_and_refuses_less_speech(
    ) -> Result<(), ErrorCode> {
        use crate::ui::{FromUi, ToUi, Value};
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(0, Role::Document))),
            Box::new(MockSpeechOutput::new()),
        );
        let mut before = Settings::default();
        before.voice.synthesizer = Synthesizer::Sapi5;
        engine.set_settings(before.clone());
        let ui = RecordingUiHost::default();
        engine.set_ui(Box::new(ui.clone()));
        let store = RecordingSettingsStore::default();
        engine.set_settings_store(Box::new(store.clone()));
        let requests = Arc::new(AtomicUsize::new(0));
        engine.set_selected_profile_control(Box::new(Control {
            initial: SelectedProfile::from_voice(&before.voice)?,
            busy: Arc::new(AtomicBool::new(false)),
            requests: requests.clone(),
        }))?;
        engine.open_selected_settings()?;
        let id = ui
            .take()
            .into_iter()
            .find_map(|message| match message {
                ToUi::DialogShow { dialog } => Some(dialog.id),
                _ => None,
            })
            .ok_or(ErrorCode::Fault)?;
        assert!(!engine.selected_settings_ui(&FromUi::DialogClosed { id }));
        assert!(!engine.selected_settings_tick());
        assert!(!engine.selected_settings_ui(&FromUi::MainMenuCommand { id: "exit".into() }));
        assert!(!engine.selected_settings_ui(&FromUi::DialogShown { id: id + 1 }));
        assert!(!engine.selected_settings_shown());
        assert!(!ui
            .take()
            .iter()
            .any(|m| matches!(m, ToUi::DialogFocus { .. })));
        assert!(engine.selected_settings_ui(&FromUi::DialogShown { id }));
        assert_eq!(ui.take().iter().filter(|m| matches!(m, ToUi::DialogFocus { id: target, control } if *target == id && control == "tree")).count(), 1);
        assert!(engine.selected_settings_ui(&FromUi::DialogShown { id }));
        assert!(!ui
            .take()
            .iter()
            .any(|m| matches!(m, ToUi::DialogFocus { .. })));
        assert!(engine.selected_settings_ui(&FromUi::DialogChanged {
            id,
            control: "pane:speech_mode".into(),
            value: Value::Selected(1),
        }));
        assert!(engine.selected_settings_ui(&FromUi::DialogPressed {
            id,
            control: "ok".into()
        }));
        assert_eq!(engine.settings.speech_mode, SpeechMode::Full);
        assert_eq!(requests.load(Ordering::Relaxed), 0);
        assert!(store.take().is_empty());
        assert!(!engine.selected_settings_tick());
        let status = ui
            .take()
            .into_iter()
            .find_map(|message| match message {
                ToUi::DialogShow { dialog } if dialog.id != id => Some(dialog.id),
                _ => None,
            })
            .ok_or(ErrorCode::Fault)?;
        assert!(engine.selected_settings_ui(&FromUi::DialogPressed {
            id: status,
            control: "ok".into()
        }));
        assert!(engine.selected_settings_tick());
        Ok(())
    }

    #[test]
    fn selected_profile_private_unchanged_ok_does_not_save() -> Result<(), ErrorCode> {
        use crate::ui::{FromUi, ToUi};
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(0, Role::Document))),
            Box::new(MockSpeechOutput::new()),
        );
        let mut before = Settings::default();
        before.voice.synthesizer = Synthesizer::Sapi5;
        engine.set_settings(before.clone());
        let ui = RecordingUiHost::default();
        engine.set_ui(Box::new(ui.clone()));
        let store = RecordingSettingsStore::default();
        engine.set_settings_store(Box::new(store.clone()));
        let requests = Arc::new(AtomicUsize::new(0));
        engine.set_selected_profile_control(Box::new(Control {
            initial: SelectedProfile::from_voice(&before.voice)?,
            busy: Arc::new(AtomicBool::new(false)),
            requests: requests.clone(),
        }))?;
        engine.open_selected_settings()?;
        let id = ui
            .take()
            .into_iter()
            .find_map(|message| match message {
                ToUi::DialogShow { dialog } => Some(dialog.id),
                _ => None,
            })
            .ok_or(ErrorCode::Fault)?;
        assert!(engine.selected_settings_ui(&FromUi::DialogShown { id }));
        assert!(engine.selected_settings_ui(&FromUi::DialogPressed {
            id,
            control: "ok".into(),
        }));
        assert_eq!(engine.settings, before);
        assert_eq!(requests.load(Ordering::Relaxed), 0);
        assert!(store.take().is_empty());
        assert!(engine.selected_settings_tick());
        Ok(())
    }

    #[test]
    fn selected_profile_refuses_unverified_initial_options() {
        let mut voice = VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            ..VoiceSettings::default()
        };
        assert!(SelectedProfile::from_voice(&voice).is_ok());
        voice.pitch = 2;
        assert!(matches!(
            SelectedProfile::from_voice(&voice),
            Err(ErrorCode::Unsupported)
        ));
        voice.pitch = 0;
        voice.contexts.keyboard.rate = Some(2);
        assert!(matches!(
            SelectedProfile::from_voice(&voice),
            Err(ErrorCode::Unsupported)
        ));
        voice.contexts.keyboard.rate = None;
        voice.say_all_caps = true;
        assert!(matches!(
            SelectedProfile::from_voice(&voice),
            Err(ErrorCode::Unsupported)
        ));
        voice.say_all_caps = false;
        voice.synthesizer = Synthesizer::Auto;
        assert!(matches!(
            SelectedProfile::from_voice(&voice),
            Err(ErrorCode::Unsupported)
        ));
    }
}
