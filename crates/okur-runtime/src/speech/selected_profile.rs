//! One selected native profile request on the original output owner.
//! No native calls, worker, payload queue, fallback or persistence here.
use super::{
    output_port::{OutputPort, Route},
    TtsManager,
};
use okur_core::{
    semantic_contract::ErrorCode,
    settings::selected_profile::{ApplyResult, SelectedProfile, SelectedProfileControl},
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex, MutexGuard, Weak,
};

struct Request {
    revision: u64,
    requested: SelectedProfile,
    cancelled: AtomicBool,
    abandoned: AtomicBool,
}

#[derive(Clone)]
struct ManagerIdentity {
    revision: u64,
    generation: Weak<AtomicU64>,
}
impl ManagerIdentity {
    fn current(&self) -> bool {
        self.generation
            .upgrade()
            .is_some_and(|generation| generation.load(Ordering::Acquire) == self.revision)
    }
}
enum Completion {
    Applied {
        route: Route,
        manager: ManagerIdentity,
        epoch: u64,
    },
    Rejected,
    Uncertain,
}

enum Slot {
    Idle,
    Queued(Arc<Request>),
    Claimed(Arc<Request>),
    Finished(Arc<Request>, Completion),
}

struct State {
    current: SelectedProfile,
    next: u64,
    slot: Slot,
    failed: bool,
}

struct Shared {
    port: OutputPort,
    catalog: Vec<okur_core::speech::InstalledVoice>,
    owner_alive: AtomicBool,
    state: Mutex<State>,
}

impl Shared {
    fn state(&self) -> Result<MutexGuard<'_, State>, ErrorCode> {
        self.state.try_lock().map_err(|_| ErrorCode::Busy)
    }
}

#[derive(Clone)]
pub struct ProfileControl(Arc<Shared>);

/// Owned by the existing serial native owner, not a new executor. Construct
/// only with the actual initial verified selected profile and original port.
pub struct ProfileOwner(Arc<Shared>);

impl ProfileOwner {
    pub fn new(
        port: OutputPort,
        verified_initial: SelectedProfile,
        catalog: Vec<okur_core::speech::InstalledVoice>,
    ) -> Result<Self, ErrorCode> {
        verified_initial.validate()?;
        // The native owner supplies a complete bounded enumeration. Check
        // exact identities again, never choose a display-name alias.
        let mut ids = std::collections::HashSet::new();
        let catalog_bytes = catalog.iter().try_fold(0usize, |total, voice| {
            total
                .checked_add(voice.id.len())?
                .checked_add(voice.name.len())
        });
        if catalog_bytes.is_none_or(|bytes| bytes > 256 * 1024)
            || catalog.len() > 4096
            || catalog.is_empty()
            || catalog.iter().any(|voice| {
                voice.id.is_empty()
                    || voice.id.len() > 4096
                    || voice.id.contains('\0')
                    || voice.name.len() > 4096
                    || !ids.insert(voice.id.as_str())
            })
            || verified_initial
                .voice_id
                .as_ref()
                .is_some_and(|id| !ids.contains(id.as_str()))
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        port.claim_profile_owner()?;
        Ok(Self(Arc::new(Shared {
            port,
            catalog,
            owner_alive: AtomicBool::new(true),
            state: Mutex::new(State {
                current: verified_initial,
                next: 1,
                slot: Slot::Idle,
                failed: false,
            }),
        })))
    }

    pub fn control(&self) -> ProfileControl {
        ProfileControl(self.0.clone())
    }

    /// At most one native claim. Busy never repeats a provider operation.
    pub fn claim(&self) -> Result<Option<NativeProfileChange>, ErrorCode> {
        let mut state = self.0.state()?;
        let Slot::Queued(request) = &state.slot else {
            return Ok(None);
        };
        let request = request.clone();
        state.slot = Slot::Claimed(request.clone());
        Ok(Some(NativeProfileChange {
            shared: self.0.clone(),
            request,
            route: None,
            manager: None,
            apply_epoch: None,
            finished: false,
        }))
    }
}

impl Drop for ProfileOwner {
    fn drop(&mut self) {
        self.0.owner_alive.store(false, Ordering::Release);
        self.0.port.fail_profile_route();
    }
}

impl SelectedProfileControl for ProfileControl {
    fn catalog(&self) -> Vec<okur_core::speech::InstalledVoice> {
        self.0.catalog.clone()
    }

    fn current(&self) -> Result<SelectedProfile, ErrorCode> {
        let state = self.0.state()?;
        if !self.0.owner_alive.load(Ordering::Acquire)
            || state.failed
            || !matches!(state.slot, Slot::Idle)
        {
            return Err(ErrorCode::Stale);
        }
        Ok(state.current.clone())
    }

    fn request(
        &self,
        previous: SelectedProfile,
        requested: SelectedProfile,
    ) -> Result<u64, ErrorCode> {
        previous.validate()?;
        requested.validate()?;
        if requested
            .voice_id
            .as_ref()
            .is_some_and(|id| !self.0.catalog.iter().any(|voice| voice.id == *id))
        {
            return Err(ErrorCode::Unsupported);
        }
        let mut state = self.0.state()?;
        if !self.0.owner_alive.load(Ordering::Acquire) || state.failed || state.current != previous
        {
            return Err(ErrorCode::Stale);
        }
        if !matches!(state.slot, Slot::Idle) {
            return Err(ErrorCode::Busy);
        }
        if previous == requested {
            return Err(ErrorCode::InvalidVersion);
        }
        let revision = state.next;
        state.next = revision.checked_add(1).ok_or(ErrorCode::InvalidVersion)?;
        state.slot = Slot::Queued(Arc::new(Request {
            revision,
            requested,
            cancelled: AtomicBool::new(false),
            abandoned: AtomicBool::new(false),
        }));
        Ok(revision)
    }

    fn result(&self, revision: u64, still_current: bool) -> Result<Option<ApplyResult>, ErrorCode> {
        let mut state = self.0.state()?;
        let request = match &state.slot {
            Slot::Queued(request) | Slot::Claimed(request) | Slot::Finished(request, _) => {
                request.clone()
            }
            Slot::Idle => return Err(ErrorCode::Stale),
        };
        if request.revision != revision {
            return Err(ErrorCode::Stale);
        }
        let result = if !self.0.owner_alive.load(Ordering::Acquire) {
            request.cancelled.store(true, Ordering::Release);
            self.0.port.fail_profile_route();
            ApplyResult::Uncertain
        } else if !still_current || request.abandoned.load(Ordering::Acquire) {
            request.cancelled.store(true, Ordering::Release);
            if matches!(state.slot, Slot::Queued(_)) {
                ApplyResult::Rejected
            } else {
                self.0.port.fail_profile_route();
                ApplyResult::Uncertain
            }
        } else {
            match &state.slot {
                Slot::Finished(
                    _,
                    Completion::Applied {
                        route,
                        manager,
                        epoch,
                    },
                ) => {
                    let verified = if manager.current() {
                        self.0.port.profile_route_current(*route, manager.revision)
                    } else {
                        Err(ErrorCode::Stale)
                    };
                    match verified {
                        Ok(current)
                            if current == *epoch
                                && manager.current()
                                && self.0.owner_alive.load(Ordering::Acquire) =>
                        {
                            ApplyResult::Applied
                        }
                        Err(ErrorCode::Busy) => return Err(ErrorCode::Busy),
                        Ok(_) | Err(_) => {
                            self.0.port.fail_profile_route();
                            ApplyResult::Uncertain
                        }
                    }
                }
                Slot::Finished(_, Completion::Rejected) => ApplyResult::Rejected,
                Slot::Finished(_, Completion::Uncertain) => ApplyResult::Uncertain,
                _ => return Ok(None),
            }
        };
        if result == ApplyResult::Applied {
            state.current = request.requested.clone();
        }
        if result == ApplyResult::Uncertain {
            state.failed = true;
        }
        state.slot = Slot::Idle;
        Ok(Some(result))
    }
}

/// Exact original claim retained by the actual native owner through Busy.
/// The owner must independently observe old provider release, not infer it
/// from empty shared inventory or from cancellation return.
#[must_use = "retain the original native profile change until its result"]
pub struct NativeProfileChange {
    shared: Arc<Shared>,
    request: Arc<Request>,
    route: Option<Route>,
    manager: Option<ManagerIdentity>,
    apply_epoch: Option<u64>,
    finished: bool,
}

impl NativeProfileChange {
    pub fn requested(&self) -> &SelectedProfile {
        &self.request.requested
    }

    /// Exact replacement route if the original cut was committed, even
    /// if a subsequent cancellation made begin return Stale.
    pub fn cut_route(&self) -> Option<Route> {
        self.route
    }

    pub fn revision(&self) -> u64 {
        self.request.revision
    }

    fn check(&self) -> Result<(), ErrorCode> {
        if self.finished
            || !self.shared.owner_alive.load(Ordering::Acquire)
            || self.request.cancelled.load(Ordering::Acquire)
        {
            return Err(ErrorCode::Stale);
        }
        Ok(())
    }

    /// Before any replacement native construction, retire the original
    /// route. Use the owner's actual current route, not a guessed epoch.
    pub fn begin(&mut self, original: Route) -> Result<Route, ErrorCode> {
        self.check()?;
        if self.route.is_some() {
            return Err(ErrorCode::InvalidVersion);
        }
        let route = self.shared.port.begin_profile_route(original)?;
        self.route = Some(route);
        self.check()?;
        Ok(route)
    }

    /// Shared inventory is only one prerequisite for independent native
    /// owner release; it is not a native drain receipt.
    pub fn ready(&self) -> Result<bool, ErrorCode> {
        self.check()?;
        self.shared
            .port
            .route_ready(self.route.ok_or(ErrorCode::InvalidVersion)?)
    }

    /// Call once after actual old owner finish, verified native selection
    /// and readback, and constructing the exact new selected manager.
    /// `observed` is the provider-verified requested selection (None
    /// means independently verified actual default, not unknown).
    pub fn bind_verified(
        &mut self,
        observed: &SelectedProfile,
        manager: &TtsManager,
    ) -> Result<(), ErrorCode> {
        self.check()?;
        if observed != self.requested() || self.manager.is_some() {
            return Err(ErrorCode::InvalidVersion);
        }
        let (revision, generation) = manager.selected_profile_identity()?;
        self.shared
            .port
            .bind_profile_route(self.route.ok_or(ErrorCode::InvalidVersion)?, revision)?;
        self.manager = Some(ManagerIdentity {
            revision,
            generation,
        });
        self.check()
    }

    /// After actual independently observed selected endpoint health is
    /// reported through the existing port, publish the exact result.
    /// No native call is repeated if this publication encounters Busy.
    pub fn applied(&mut self) -> Result<(), ErrorCode> {
        self.check()?;
        let route = self.route.ok_or(ErrorCode::InvalidVersion)?;
        let manager = self.manager.clone().ok_or(ErrorCode::InvalidVersion)?;
        if !manager.current() {
            return Err(ErrorCode::Stale);
        }
        let epoch = self
            .shared
            .port
            .profile_route_current(route, manager.revision)?;
        // Retain the exact first verified receipt across publication Busy.
        // A later positive probe on a replacement epoch is not that receipt.
        let original = *self.apply_epoch.get_or_insert(epoch);
        if original != epoch || !manager.current() {
            return Err(ErrorCode::Stale);
        }
        self.finish(Completion::Applied {
            route,
            manager,
            epoch: original,
        })
    }

    /// Only before the route is cut; an unsupported/missing selection
    /// with no native mutation leaves the prior selected profile intact.
    pub fn reject(&mut self) -> Result<(), ErrorCode> {
        self.check()?;
        if self.route.is_some() {
            return Err(ErrorCode::InvalidVersion);
        }
        self.finish(Completion::Rejected)
    }

    /// Any uncertain native effect is a sticky disarm, not a rollback
    /// claim. Keep original owner resources until actual drain.
    pub fn fail(&mut self) -> Result<(), ErrorCode> {
        self.check()?;
        self.shared.port.fail_profile_route();
        self.finish(Completion::Uncertain)
    }

    fn finish(&mut self, completion: Completion) -> Result<(), ErrorCode> {
        self.check()?;
        let mut state = self.shared.state()?;
        if !matches!(&state.slot, Slot::Claimed(request) if Arc::ptr_eq(request, &self.request)) {
            return Err(ErrorCode::Stale);
        }
        state.slot = Slot::Finished(self.request.clone(), completion);
        self.finished = true;
        Ok(())
    }
}

impl Drop for NativeProfileChange {
    fn drop(&mut self) {
        if !self.finished {
            self.request.abandoned.store(true, Ordering::Release);
            self.shared.port.fail_profile_route();
        }
    }
}
