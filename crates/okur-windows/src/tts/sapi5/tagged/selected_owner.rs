//! Windows half of W2's exact selected-profile transaction. This object
//! belongs to the existing initialized MTA native speech owner. It has no
//! thread, callback queue, scheduler, settings store or input authority.
//! The caller continues servicing the original tagged cancellation and
//! terminal/backing receipts while this transaction is retiring.
use super::{profile, StreamObservation, TaggedSapiFactory};
use okur_core::{
    semantic_contract::ErrorCode,
    settings::{selected_profile::SelectedProfile, Synthesizer},
    speech::InstalledVoice,
};
use okur_runtime::speech::{
    output_port::{HealthEvidence, HealthTicket, OutputPort, Route},
    selected_profile::{NativeProfileChange, ProfileControl, ProfileOwner},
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

impl NativeSelectedRoute {
    pub(crate) fn open(requested: &SelectedProfile, route: Route) -> Result<Self, String> {
        requested.validate().map_err(|e| e.to_string())?;
        // Explicit real endpoint only. No controlled-file/silent fallback.
        let (factory, stream) = TaggedSapiFactory::selected_profile(
            true,
            requested.voice_id.as_deref(),
            requested.rate,
            requested.volume,
        )
        .map_err(|e| e.to_string())?;
        if stream.is_some() {
            return Err("unexpected controlled output in selected endpoint route".into());
        }
        let factory = Arc::new(factory);
        let manager =
            TtsManager::new(factory.clone(), Synthesizer::Sapi5).map_err(|e| e.to_string())?;
        let observed = {
            let selected = factory.voice().map_err(|e| e.to_string())?;
            let voice = selected.as_ref().ok_or("selected native voice absent")?;
            if !voice.route_proven || !voice.configuration_valid {
                return Err("native selected route unverified".into());
            }
            profile::observed(&voice.engine, requested).map_err(|e| e.to_string())?
        };
        factory.health().map_err(|e| e.to_string())?;
        Ok(Self {
            factory,
            manager,
            route,
            observed,
            _thread: PhantomData,
        })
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
    pub(crate) fn manager_mut(&mut self) -> &mut TtsManager {
        &mut self.manager
    }
    pub(crate) fn observe(&self) -> Result<Option<StreamObservation>, ErrorCode> {
        self.factory.observe().map_err(|_| ErrorCode::Fault)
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
    pub(crate) fn into_original_parts(self) -> (Arc<TaggedSapiFactory>, TtsManager) {
        (self.factory, self.manager)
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
    owner: ProfileOwner,
    port: OutputPort,
    current: Option<NativeSelectedRoute>,
    pending: Option<Pending>,
    ledger_route: Route,
    failed: bool,
}

impl WindowsProfileOwner {
    /// Attach the already verified initial selected native route to the
    /// actual host-registered port. No second native voice is constructed.
    pub(crate) fn attach(
        port: OutputPort,
        initial: NativeSelectedRoute,
    ) -> Result<Self, ErrorCode> {
        let ledger_route = initial.route();
        let owner = ProfileOwner::new(port.clone(), initial.observed().clone(), catalog()?)?;
        Ok(Self {
            owner,
            port,
            current: Some(initial),
            pending: None,
            ledger_route,
            failed: false,
        })
    }

    pub(crate) fn control(&self) -> ProfileControl {
        self.owner.control()
    }
    pub(crate) fn current(&self) -> Option<&NativeSelectedRoute> {
        self.current.as_ref()
    }
    /// This is the original manager/route, not permission to start output.
    /// The existing native caller uses it to cancel and drain exact tokens.
    pub(crate) fn current_mut(&mut self) -> Option<&mut NativeSelectedRoute> {
        self.current.as_mut()
    }
    pub(crate) fn accepting_output(&self) -> bool {
        self.pending.is_none() && !self.failed && self.current.is_some()
    }
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    /// One phase per original native worker poll; no shared lock is held
    /// across native operations. `original_drained` must be the caller's
    /// existing native dispatch/backing/receipt inventory, not a timer.
    /// Shared ready() is independently checked before native finish.
    pub(crate) fn poll(&mut self, original_drained: bool) -> Result<(), ErrorCode> {
        if self.pending.is_none() {
            if self.failed {
                return Ok(());
            }
            let Some(request) = self.owner.claim()? else {
                return Ok(());
            };
            self.pending = Some(Pending {
                request,
                phase: Phase::Validate,
            });
        }
        let mut pending = self.pending.take().ok_or(ErrorCode::Fault)?;
        let result = self.step(&mut pending, original_drained);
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
                let _ = self.port.control().backend_lost();
                pending.phase = Phase::Fail;
                match pending.request.fail() {
                    Err(ErrorCode::Busy) => self.pending = Some(pending),
                    _ => {} // abandoned token also disarms on Drop
                }
                Err(error)
            }
        }
    }

    fn step(&mut self, pending: &mut Pending, original_drained: bool) -> Result<bool, ErrorCode> {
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
                self.ledger_route = pending
                    .request
                    .begin(self.current.as_ref().ok_or(ErrorCode::Stale)?.route())?;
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
                self.current = Some(
                    NativeSelectedRoute::open(pending.request.requested(), self.ledger_route)
                        .map_err(|_| ErrorCode::Fault)?,
                );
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
        if !original_drained || !self.port.route_ready(self.ledger_route)? {
            return Ok(false);
        }
        if let Some(current) = self.current.as_ref() {
            current.finish()?;
        }
        drop(self.current.take());
        drop(self.pending.take());
        self.failed = true;
        let _ = self.port.control().backend_lost();
        Ok(true)
    }
}
