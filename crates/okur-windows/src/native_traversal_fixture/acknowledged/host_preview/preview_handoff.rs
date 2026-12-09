//! Explicit immutable-document -> private Settings Center fixture state.
//! No new input authority, output queue, thread, provider or scheduler.
use super::*;
use okur_core::{
    settings::selected_profile::{SelectedProfile, SelectedProfileControl},
    speech::InstalledVoice,
};
use okur_runtime::speech::selected_profile::{ProfileControl, ProfileOwner};

#[derive(Default)]
pub(super) struct ModalHandoff {
    initial: Mutex<Option<(SelectedProfile, Vec<InstalledVoice>)>>,
    owner: Mutex<Option<ProfileOwner>>,
    control: Mutex<Option<ProfileControl>>,
    pub(super) reading_done: AtomicBool,
    pub(super) command_armed: AtomicBool,
    pub(super) command_paired: AtomicBool,
    pub(super) command_completed: AtomicBool,
    requested: AtomicBool,
    pub(super) ready: AtomicBool,
    pub(super) drained: AtomicBool,
}

impl ModalHandoff {
    pub(super) fn stage_initial(
        &self,
        profile: SelectedProfile,
        catalog: Vec<InstalledVoice>,
    ) -> Result<(), String> {
        let mut initial = self.initial.lock().map_err(failure)?;
        if initial.is_some() {
            return Err("duplicate initial private preview profile".into());
        }
        *initial = Some((profile, catalog));
        Ok(())
    }

    pub(super) fn attach(&self, port: &OutputPort) -> Result<(), RuntimeError> {
        let err = |message: &str| RuntimeError::Speech(message.into());
        let mut owner_slot = self
            .owner
            .lock()
            .map_err(|_| err("preview owner poisoned"))?;
        let mut control_slot = self
            .control
            .lock()
            .map_err(|_| err("preview control poisoned"))?;
        if owner_slot.is_some() || control_slot.is_some() {
            return Err(err("duplicate preview profile attachment"));
        }
        let (observed, catalog) = self
            .initial
            .lock()
            .map_err(|_| err("preview initial metadata poisoned"))?
            .take()
            .ok_or_else(|| err("original verified preview profile absent"))?;
        let owner = ProfileOwner::new(port.clone(), observed, catalog)
            .map_err(|error| RuntimeError::Speech(format!("{error:?}")))?;
        *control_slot = Some(owner.control());
        *owner_slot = Some(owner);
        Ok(())
    }

    pub(super) fn control(&self) -> Option<Box<dyn SelectedProfileControl>> {
        self.control
            .try_lock()
            .ok()?
            .as_ref()
            .map(|control| Box::new(control.clone()) as Box<dyn SelectedProfileControl>)
    }

    /// Called only by the shared host after its original one-way input
    /// cut and exact original reading/output drain. This is a request
    /// to the existing worker, never proof that its document is gone.
    pub(super) fn request(&self) -> Result<bool, ErrorCode> {
        if !self.reading_done.load(Ordering::Acquire)
            || !self.command_paired.load(Ordering::Acquire)
        {
            return Ok(false);
        }
        self.requested.store(true, Ordering::Release);
        Ok(self.ready.load(Ordering::Acquire))
    }

    pub(super) fn requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }

    pub(super) fn take_owner(&self) -> Result<ProfileOwner, String> {
        if !self.requested() || self.ready.load(Ordering::Acquire) {
            return Err("original modal handoff has no one-way host request".into());
        }
        self.owner
            .lock()
            .map_err(failure)?
            .take()
            .ok_or("original preview profile owner absent".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_preview_modal_handoff_does_not_claim_readiness_from_request() {
        let handoff = ModalHandoff::default();
        assert_eq!(handoff.request(), Ok(false));
        assert!(!handoff.requested());
        handoff.reading_done.store(true, Ordering::Release);
        assert_eq!(handoff.request(), Ok(false));
        assert!(!handoff.requested());
        handoff.command_paired.store(true, Ordering::Release);
        assert_eq!(handoff.request(), Ok(false));
        assert!(handoff.requested());
        // Only the original worker may report the independently released
        // document, empty native queue and verified selected route.
        assert!(!handoff.ready.load(Ordering::Acquire));
        assert!(handoff.take_owner().is_err());
        assert!(!handoff.drained.load(Ordering::Acquire));
    }
}
