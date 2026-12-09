//! Windows half of W2's exact selected-profile transaction. This object
//! belongs to the existing initialized MTA native speech owner. It has no
//! thread, callback queue, scheduler, settings store or input authority.
//! The caller continues servicing the original tagged cancellation and
//! terminal/backing receipts while this transaction is retiring.
use super::{profile, TaggedSapiFactory};
use okur_core::{
    semantic_contract::ErrorCode,
    settings::{selected_profile::SelectedProfile, Synthesizer},
    speech::InstalledVoice,
};
use okur_runtime::speech::{
    output_port::{HealthEvidence, HealthTicket, OutputPort, Route},
    selected_profile::{NativeProfileChange, ProfileOwner},
    TtsManager,
};
use std::{marker::PhantomData, rc::Rc, sync::Arc, time::Instant};

/// One actual selected voice and the one manager facade that claims it.
/// Keep both on the original native worker, including through retirement.
pub(crate) struct NativeSelectedRoute {
    factory: Arc<TaggedSapiFactory>,
    manager: TtsManager,
    route: Route,
    observed: SelectedProfile,
    _thread: PhantomData<Rc<()>>,
}

/// Original selected route custody retained on its MTA while the shared
/// reader borrows the sole manager through its existing Session slot.
/// Neither a new synthesizer nor a second manager is constructed.
pub(crate) struct ReadingRouteOrigin {
    custody: Arc<()>,
    factory: Arc<TaggedSapiFactory>,
    route: Route,
    observed: SelectedProfile,
    _thread: PhantomData<Rc<()>>,
}

/// The one original manager, with non-cloneable custody. The reader
/// borrows it for its existing output operation, then returns it.
pub(crate) struct OriginalReadingManager {
    custody: Arc<()>,
    manager: TtsManager,
}

impl OriginalReadingManager {
    pub(crate) fn manager(&self) -> &TtsManager {
        &self.manager
    }

    pub(crate) fn manager_mut(&mut self) -> &mut TtsManager {
        &mut self.manager
    }
}

impl ReadingRouteOrigin {
    pub(crate) fn restore_original(
        self,
        manager: OriginalReadingManager,
    ) -> Result<NativeSelectedRoute, String> {
        if !Arc::ptr_eq(&self.custody, &manager.custody) {
            return Err("foreign original reading manager custody".into());
        }
        let restored = NativeSelectedRoute {
            factory: self.factory,
            manager: manager.manager,
            route: self.route,
            observed: self.observed,
            _thread: PhantomData,
        };
        restored.health().map_err(|error| format!("{error:?}"))?;
        Ok(restored)
    }
}

impl NativeSelectedRoute {
    pub(crate) fn open_while(
        requested: &SelectedProfile,
        route: Route,
        current: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        requested.validate().map_err(|e| format!("{e:?}"))?;
        let factory = TaggedSapiFactory::selected_profile_while(
            requested.voice_id.as_deref(),
            requested.rate,
            requested.volume,
            current,
        )
        .map_err(|e| e.to_string())?;
        // After actual probe completion, still refuse a retired startup.
        if !current() {
            factory.finish().map_err(|e| e.to_string())?;
            return Err("original selected profile retired after native probe".into());
        }
        Self::from_proven_factory(factory, requested, route)
    }

    fn from_proven_factory(
        factory: TaggedSapiFactory,
        requested: &SelectedProfile,
        route: Route,
    ) -> Result<Self, String> {
        let factory = Arc::new(factory);
        let result = (|| {
            let manager =
                TtsManager::new(factory.clone(), Synthesizer::Sapi5).map_err(|e| e.to_string())?;
            let observed = {
                let selected = factory.voice().map_err(|e| e.to_string())?;
                let voice = selected.as_ref().ok_or("selected native voice absent")?;
                if !voice.route_proven || !voice.configuration_valid {
                    return Err("native selected route unverified".to_owned());
                }
                profile::observed(&voice.engine, requested).map_err(|e| e.to_string())?
            };
            factory.health().map_err(|e| e.to_string())?;
            Ok(Self {
                factory: factory.clone(),
                manager,
                route,
                observed,
                _thread: PhantomData,
            })
        })();
        if let Err(error) = result {
            return match factory.finish() {
                Ok(()) => Err(error),
                Err(finish) => Err(format!(
                    "{error}; original selected voice retirement unestablished: {finish}"
                )),
            };
        }
        result
    }

    pub(crate) fn observed(&self) -> &SelectedProfile {
        &self.observed
    }
    pub(crate) fn route(&self) -> Route {
        self.route
    }
    pub(crate) fn manager(&self) -> &TtsManager {
        &self.manager
    }
    pub(crate) fn health(&self) -> Result<(), ErrorCode> {
        self.factory.health().map_err(|_| ErrorCode::Fault)?;
        let selected = self.factory.voice().map_err(|_| ErrorCode::Fault)?;
        let voice = selected.as_ref().ok_or(ErrorCode::Stale)?;
        profile::observed(&voice.engine, &self.observed)
            .map(|_| ())
            .map_err(|_| ErrorCode::Fault)
    }
    pub(crate) fn finish(&self) -> Result<(), ErrorCode> {
        self.factory.finish().map_err(|_| ErrorCode::Fault)
    }
    pub(crate) fn into_reading_parts(
        self,
    ) -> (
        Arc<TaggedSapiFactory>,
        OriginalReadingManager,
        ReadingRouteOrigin,
    ) {
        let custody = Arc::new(());
        let origin = ReadingRouteOrigin {
            custody: custody.clone(),
            factory: self.factory.clone(),
            route: self.route,
            observed: self.observed,
            _thread: PhantomData,
        };
        let manager = OriginalReadingManager {
            custody,
            manager: self.manager,
        };
        (self.factory, manager, origin)
    }
}

pub(crate) fn catalog() -> Result<Vec<InstalledVoice>, ErrorCode> {
    profile::installed_catalog().map_err(|_| ErrorCode::Unsupported)
}

enum Phase {
    Validate,
    Reject,
    Begin,
    Drain,
    Construct,
    Bind,
    Health,
    Report(HealthTicket, HealthEvidence),
    Publish,
    Fail,
}
struct Pending {
    request: NativeProfileChange,
    phase: Phase,
}

/// Exact transition on the one original native owner. The host's shared
/// ProfileControl is the only settings request/result mailbox.
pub(crate) struct WindowsProfileOwner {
    owner: Option<ProfileOwner>,
    port: OutputPort,
    current: Option<NativeSelectedRoute>,
    pending: Option<Pending>,
    ledger_route: Route,
    failed: bool,
    unresolved_native: bool,
}

impl WindowsProfileOwner {
    /// The host has attached the exact preflight catalog and observed
    /// initial configuration to its one registered port. Transfer the
    /// shared owner token, never the native COM voice, to this MTA.
    pub(crate) fn attached(
        port: OutputPort,
        initial: NativeSelectedRoute,
        owner: ProfileOwner,
    ) -> Self {
        let ledger_route = initial.route();
        Self {
            owner: Some(owner),
            port,
            current: Some(initial),
            pending: None,
            ledger_route,
            failed: false,
            unresolved_native: false,
        }
    }
    pub(crate) fn current(&self) -> Option<&NativeSelectedRoute> {
        self.current.as_ref()
    }
    pub(crate) fn accepting_output(&self) -> bool {
        self.pending.is_none() && !self.failed && self.current.is_some()
    }
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    pub(crate) fn disarm(&mut self) {
        self.failed = true;
        // Shared control observes owner loss; native resources remain
        // until the independent original drain, not merely this cut.
        drop(self.pending.take());
        drop(self.owner.take());
    }

    /// One phase per original native worker poll; no shared lock is held
    /// across native operations. `original_drained` must be the caller's
    /// existing native dispatch/backing/receipt inventory, not a timer.
    /// Shared ready() is independently checked before native finish.
    pub(crate) fn poll(
        &mut self,
        original_drained: bool,
        current: &dyn Fn() -> bool,
    ) -> Result<(), ErrorCode> {
        if !current() {
            if self.pending.is_some() {
                self.disarm();
            }
            return Err(ErrorCode::Stale);
        }
        if self.pending.is_none() {
            if self.failed {
                return Ok(());
            }
            let Some(request) = self.owner.as_ref().ok_or(ErrorCode::Stale)?.claim()? else {
                return Ok(());
            };
            self.pending = Some(Pending {
                request,
                phase: Phase::Validate,
            });
        }
        let mut pending = self.pending.take().ok_or(ErrorCode::Fault)?;
        let result = self.step(&mut pending, original_drained, current);
        match result {
            Ok(true) => Ok(()),
            Ok(false) | Err(ErrorCode::Busy) => {
                self.pending = Some(pending);
                Ok(())
            }
            Err(error) => {
                if matches!(pending.phase, Phase::Fail) {
                    // The exact result was abandoned or superseded; its
                    // Drop disarms. Do not retry the old native effect.
                    return Err(error);
                }
                // Uncertain effect is sticky; do not construct or repeat
                // a native call, and retain any surviving original owner.
                self.failed = true;
                pending.phase = Phase::Fail;
                // An abandoned token also disarms on Drop.
                if let Err(ErrorCode::Busy) = pending.request.fail() {
                    self.pending = Some(pending);
                }
                Err(error)
            }
        }
    }

    fn step(
        &mut self,
        pending: &mut Pending,
        original_drained: bool,
        current: &dyn Fn() -> bool,
    ) -> Result<bool, ErrorCode> {
        match &pending.phase {
            Phase::Validate => {
                // Read-only metadata check before retiring the old route;
                // missing/ambiguous/incomplete identity cannot invoke it.
                let supported = pending.request.requested().validate().is_ok()
                    && catalog().is_ok_and(|voices| {
                        pending
                            .request
                            .requested()
                            .voice_id
                            .as_ref()
                            .is_none_or(|id| voices.iter().any(|v| &v.id == id))
                    });
                pending.phase = if supported {
                    Phase::Begin
                } else {
                    Phase::Reject
                };
            }
            Phase::Reject => {
                pending.request.reject()?;
                return Ok(true);
            }
            Phase::Begin => {
                let original = self.current.as_ref().ok_or(ErrorCode::Stale)?.route();
                let result = pending.request.begin(original);
                // A cut may have committed even if the later original
                // request-current check returned Stale. Only the token
                // can identify that exact replacement route.
                if let Some(route) = pending.request.cut_route() {
                    self.ledger_route = route;
                }
                self.ledger_route = result?;
                pending.phase = Phase::Drain;
            }
            Phase::Drain => {
                if !original_drained || !pending.request.ready()? {
                    return Ok(false);
                }
                // This exact native operation status / completion event /
                // event-queue check must succeed before any new owner.
                self.current.as_ref().ok_or(ErrorCode::Stale)?.finish()?;
                drop(self.current.take());
                pending.phase = Phase::Construct;
            }
            Phase::Construct => {
                if !pending.request.ready()? {
                    return Ok(false);
                }
                // Exactly one native construction. Failure cannot retry.
                self.unresolved_native = true;
                self.current = Some(
                    NativeSelectedRoute::open_while(
                        pending.request.requested(),
                        self.ledger_route,
                        current,
                    )
                    .map_err(|_| ErrorCode::Fault)?,
                );
                // A failed native construction/probe may have produced
                // an uncertain native effect. No empty-slot drain claim.
                self.unresolved_native = false;
                pending.phase = Phase::Bind;
            }
            Phase::Bind => {
                let current = self.current.as_ref().ok_or(ErrorCode::Stale)?;
                pending
                    .request
                    .bind_verified(current.observed(), current.manager())?;
                pending.phase = Phase::Health;
            }
            Phase::Health => {
                let ticket = self.port.health_ticket()?;
                self.current.as_ref().ok_or(ErrorCode::Stale)?.health()?;
                pending.phase = Phase::Report(
                    ticket,
                    HealthEvidence::SelectedUsable {
                        observed_at: Instant::now(),
                    },
                );
            }
            Phase::Report(ticket, evidence) => {
                let output = self.port.report_health(*ticket, *evidence)?;
                if output.availability
                    != okur_runtime::command_admission::OutputAvailability::Usable
                {
                    return Err(ErrorCode::Stale);
                }
                pending.phase = Phase::Publish;
            }
            Phase::Publish => {
                if !current() {
                    return Err(ErrorCode::Stale);
                }
                pending.request.applied()?;
                return Ok(true);
            }
            Phase::Fail => {
                pending.request.fail()?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Existing shutdown path supplies its original native inventory
    /// drain. Do not retire the shared owner before release.
    pub(crate) fn finish(&mut self, original_drained: bool) -> Result<bool, ErrorCode> {
        if self.unresolved_native {
            return Err(ErrorCode::Fault);
        }
        if !original_drained || !self.port.route_ready(self.ledger_route)? {
            return Ok(false);
        }
        if let Some(current) = self.current.as_ref() {
            current.finish()?;
        }
        drop(self.current.take());
        self.disarm();
        Ok(true)
    }
}

#[cfg(test)]
mod reading_custody_tests {
    use super::*;

    /// Hosted Windows can bind and inspect a real private file route,
    /// but that destination need not deliver START/END playback events.
    /// Test custody identity and refusal with the real unprobed factory;
    /// do not turn PCM growth into playback or selected-route authority.
    #[test]
    fn native_preview_original_manager_custody_controls() -> Result<(), String> {
        let _audio = crate::TEST_AUDIO_LOCK.lock().map_err(|_| "audio lock")?;
        let _mta = crate::com::Mta::enter().map_err(|_| "native MTA")?;
        let requested = SelectedProfile {
            voice_id: None,
            rate: 0,
            volume: 100,
        };
        let engine = profile::select_exact(None, 0, 100).map_err(|e| e.to_string())?;
        let (factory, stream) =
            TaggedSapiFactory::prepare_selected(engine, false).map_err(|e| e.to_string())?;
        let stream = stream.ok_or("original private destination absent")?;
        let before = stream.position().map_err(|e| e.to_string())?;
        let factory = Arc::new(factory);
        let route = Route {
            backend_revision: 1,
            settings_revision: 1,
        };
        {
            let slot = factory.voice().map_err(|e| e.to_string())?;
            let voice = slot.as_ref().ok_or("original prepared voice absent")?;
            assert!(!voice.route_proven && !voice.claimed && voice.operation.is_none());
            assert!(
                profile::observed(&voice.engine, &requested).map_err(|e| e.to_string())?
                    == requested,
                "original native prepared profile differs"
            );
        }
        let custody = Arc::new(());
        let origin = || ReadingRouteOrigin {
            custody: custody.clone(),
            factory: factory.clone(),
            route,
            observed: requested.clone(),
            _thread: PhantomData,
        };
        let foreign = OriginalReadingManager {
            custody: Arc::new(()),
            manager: TtsManager::silent(),
        };
        assert!(
            matches!(origin().restore_original(foreign), Err(error) if error == "foreign original reading manager custody")
        );
        // Identity alone must still fail actual selected-route health.
        let matching = OriginalReadingManager {
            custody: custody.clone(),
            manager: TtsManager::silent(),
        };
        assert!(origin().restore_original(matching).is_err());
        assert!(factory.health().is_err());
        assert!(factory.enable_synthetic_transcript().is_err());
        assert!(factory.retire_synthetic_transcript().is_err());
        assert_eq!(stream.position().map_err(|e| e.to_string())?, before);
        factory.finish().map_err(|e| e.to_string())?;
        drop(factory);
        drop(stream);
        eprintln!("native preview original custody controls: foreign_refused=true unprobed_matching_refused=true exact_profile=true no_speech=true");
        Ok(())
    }

    // Real playback START/END and idle queue proof are indispensable.
    // Run only in a separately authorized actual render endpoint slot.
    #[test]
    #[ignore = "explicit supervised selected render endpoint custody"]
    fn native_preview_original_manager_custody_render() -> Result<(), String> {
        let _audio = crate::TEST_AUDIO_LOCK.lock().map_err(|_| "audio lock")?;
        let _mta = crate::com::Mta::enter().map_err(|_| "native MTA")?;
        let requested = SelectedProfile {
            voice_id: None,
            rate: 0,
            volume: 100,
        };
        let route = Route {
            backend_revision: 1,
            settings_revision: 1,
        };
        let original = NativeSelectedRoute::open_while(&requested, route, &|| true)?;
        let (factory, manager, origin) = original.into_reading_parts();
        factory
            .enable_synthetic_transcript()
            .map_err(|e| e.to_string())?;
        factory
            .retire_synthetic_transcript()
            .map_err(|e| e.to_string())?;
        assert!(factory.retire_synthetic_transcript().is_err());
        let restored = origin.restore_original(manager)?;
        assert!(Arc::ptr_eq(&factory, &restored.factory));
        assert!(
            restored.observed() == &requested,
            "original selected profile differs"
        );
        assert_eq!(restored.route(), route);
        restored.finish().map_err(|e| format!("{e:?}"))?;
        eprintln!("native preview original selected render custody: same_factory=true exact_profile=true no_extra_speech=true");
        Ok(())
    }
}
