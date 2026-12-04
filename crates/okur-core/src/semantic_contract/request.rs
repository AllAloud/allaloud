//! Portable query/action metadata and a single-dispatch cancellation fence.
//! Native owner must revalidate its resolved target immediately before dispatch.
use super::*;
use std::{
    marker::PhantomData,
    rc::Rc,
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Budget {
    pub max_items: u32,
    pub max_bytes: u32,
    pub max_depth: u16,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Usage {
    pub items: u32,
    pub bytes: u32,
    pub depth: u16,
}
impl Budget {
    pub fn allows(self, usage: Usage) -> bool {
        usage.items <= self.max_items
            && usage.bytes <= self.max_bytes
            && usage.depth <= self.max_depth
    }
    pub fn remaining_after(self, usage: Usage) -> Option<Self> {
        self.allows(usage).then(|| Self {
            max_items: self.max_items - usage.items,
            max_bytes: self.max_bytes - usage.bytes,
            max_depth: self.max_depth,
        })
    }
    pub fn fits(self, remaining: Self) -> bool {
        self.max_items <= remaining.max_items
            && self.max_bytes <= remaining.max_bytes
            && self.max_depth <= remaining.max_depth
    }
    pub fn valid(self) -> bool {
        self.max_items > 0 && self.max_bytes > 0 && self.max_depth > 0
    }
}

const PENDING: u8 = 0;
const CANCELLED: u8 = 1;
const DISPATCHED: u8 = 2;
const CANCEL_AFTER_DISPATCH: u8 = 3;
const COMPLETED: u8 = 4;
const RETIRED: u8 = 5;

#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<AtomicU8>);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancelDisposition {
    BeforeDispatch,
    AlreadyCancelled,
    InFlight,
    AfterCompletion,
}
/// Structural observation of the logical dispatch fence. InFlight does
/// not establish that an OS action actually took effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DispatchProgress {
    Pending,
    CancelledBeforeDispatch,
    InFlight,
    CompletedOrRetired,
}
impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn dispatch_progress(&self) -> DispatchProgress {
        match self.0.load(Ordering::Acquire) {
            PENDING => DispatchProgress::Pending,
            CANCELLED => DispatchProgress::CancelledBeforeDispatch,
            DISPATCHED | CANCEL_AFTER_DISPATCH => DispatchProgress::InFlight,
            _ => DispatchProgress::CompletedOrRetired,
        }
    }
    pub fn is_cancelled(&self) -> bool {
        matches!(
            self.0.load(Ordering::Acquire),
            CANCELLED | CANCEL_AFTER_DISPATCH | RETIRED
        )
    }
    pub fn cancel(&self) -> CancelDisposition {
        loop {
            let old = self.0.load(Ordering::Acquire);
            let (new, result) = match old {
                PENDING => (CANCELLED, CancelDisposition::BeforeDispatch),
                DISPATCHED => (CANCEL_AFTER_DISPATCH, CancelDisposition::InFlight),
                COMPLETED => (RETIRED, CancelDisposition::AfterCompletion),
                CANCELLED | RETIRED => return CancelDisposition::AlreadyCancelled,
                _ => return CancelDisposition::InFlight,
            };
            if self
                .0
                .compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return result;
            }
        }
    }
    /// Terminal completion and cancellation race at one atomic decision.
    /// Called only on the owner lane after the provider returns or is abandoned.
    fn complete(&self) -> bool {
        if self
            .0
            .compare_exchange(DISPATCHED, COMPLETED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return true;
        }
        let _ = self.0.compare_exchange(
            CANCEL_AFTER_DISPATCH,
            RETIRED,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        false
    }
    fn ensure_pending(&self) -> Result<(), ErrorCode> {
        match self.0.load(Ordering::Acquire) {
            PENDING => Ok(()),
            CANCELLED => Err(ErrorCode::CancelledBeforeDispatch),
            _ => Err(ErrorCode::OutcomeUnknown),
        }
    }
    fn claim_dispatch(&self) -> Result<(), ErrorCode> {
        self.0
            .compare_exchange(PENDING, DISPATCHED, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|state| {
                if state == CANCELLED {
                    ErrorCode::CancelledBeforeDispatch
                } else {
                    ErrorCode::OutcomeUnknown
                }
            })
    }
}

#[derive(Clone, Debug)]
pub struct RequestMeta {
    pub id: RequestId,
    pub scope: Scope,
    pub target: RequestTarget,
    pub required_match: ScopeMatch,
    pub revision: Option<RevisionRef>,
    pub text_revision: Option<TextRevisionRef>,
    pub deadline: MonoInstant,
    pub budget: Budget,
    pub cancellation: CancellationToken,
    pub capability: Capability,
}
impl RequestMeta {
    pub fn validate(
        &self,
        current: &ScopeState,
        now: MonoInstant,
        capability: CapabilityState,
    ) -> Result<(), ErrorCode> {
        self.cancellation.ensure_pending()?;
        if !now.before(self.deadline) {
            return Err(ErrorCode::Deadline);
        }
        if !self.budget.valid() {
            return Err(ErrorCode::InvalidBudget);
        }
        if !current.matches(
            self.scope,
            self.target,
            self.required_match,
            self.revision,
            self.text_revision,
        ) {
            return Err(ErrorCode::Stale);
        }
        match capability {
            CapabilityState::Supported => Ok(()),
            CapabilityState::Unsupported => Err(ErrorCode::Unsupported),
            CapabilityState::Unknown => Err(ErrorCode::UnknownCapability),
            CapabilityState::PermissionDenied => Err(ErrorCode::PermissionDenied),
            CapabilityState::TemporarilyUnavailable => Err(ErrorCode::ProviderLost),
        }
    }

    /// Logical dispatch fence. No call is made here. Owner invokes the provider
    /// immediately on the same owner lane after success. Cancellation after the
    /// fence is never a promise of OS interruption.
    pub fn begin_dispatch(
        &self,
        current: &ScopeState,
        now: MonoInstant,
        capability: CapabilityState,
    ) -> Result<DispatchPermit, ErrorCode> {
        self.validate(current, now, capability)?;
        self.cancellation.claim_dispatch()?;
        Ok(DispatchPermit {
            request: self.clone(),
            owner_thread: PhantomData,
        })
    }
}

/// Non-cloneable proof of a single logical dispatch. Does not contain native state.
#[derive(Debug)]
pub struct DispatchPermit {
    request: RequestMeta,
    owner_thread: PhantomData<Rc<()>>,
}
impl Drop for DispatchPermit {
    fn drop(&mut self) {
        self.request.cancellation.complete();
    }
}
impl DispatchPermit {
    pub fn request(&self) -> &RequestMeta {
        &self.request
    }
    pub fn request_id(&self) -> RequestId {
        self.request.id
    }
    pub fn result_is_current(&self, current: &ScopeState, now: MonoInstant) -> bool {
        !self.request.cancellation.is_cancelled()
            && now.before(self.request.deadline)
            && current.matches(
                self.request.scope,
                self.request.target,
                self.request.required_match,
                self.request.revision,
                self.request.text_revision,
            )
    }
    /// Never return a late native result as current successful query output.
    pub fn complete_query<T>(
        self,
        current: &ScopeState,
        now: MonoInstant,
        usage: Usage,
        result: QueryResult<T>,
    ) -> QueryResult<T> {
        if !self.result_is_current(current, now) {
            let code = if !now.before(self.request.deadline) {
                ErrorCode::Deadline
            } else if self.request.cancellation.is_cancelled() {
                ErrorCode::Cancelled
            } else {
                ErrorCode::Stale
            };
            return QueryResult::Error { code };
        }
        let Some(remaining) = self.request.budget.remaining_after(usage) else {
            return QueryResult::Error {
                code: ErrorCode::InvalidBudget,
            };
        };
        let revision = match &result {
            QueryResult::Complete { revision, .. } => *revision,
            QueryResult::Partial {
                revision,
                continuation,
                ..
            } => {
                if continuation.revision != *revision
                    || continuation.target != self.request.target
                    || continuation.scope != self.request.scope
                    || continuation.capability != self.request.capability
                    || continuation.matching != self.request.required_match
                    || continuation.text_revision != self.request.text_revision
                    || !Arc::ptr_eq(&continuation.cancellation.0, &self.request.cancellation.0)
                    || continuation.deadline != self.request.deadline
                {
                    return QueryResult::Error {
                        code: ErrorCode::Stale,
                    };
                }
                if !continuation.remaining.fits(remaining) {
                    return QueryResult::Error {
                        code: ErrorCode::InvalidBudget,
                    };
                }
                Some(*revision)
            }
            QueryResult::Error { .. } => return result,
        };
        if let Some(revision) = revision {
            if !current.matches(
                self.request.scope,
                RequestTarget::Object(revision.object),
                ScopeMatch::ObjectRevision,
                Some(revision),
                None,
            ) || matches!(self.request.target, RequestTarget::Object(o) if o != revision.object)
            {
                return QueryResult::Error {
                    code: ErrorCode::Stale,
                };
            }
        } else if matches!(
            self.request.target,
            RequestTarget::Root | RequestTarget::Object(_)
        ) || matches!(
            self.request.required_match,
            ScopeMatch::Root
                | ScopeMatch::Document
                | ScopeMatch::ObjectRevision
                | ScopeMatch::TextRevision
        ) {
            return QueryResult::Error {
                code: ErrorCode::Stale,
            };
        }
        if self.request.cancellation.complete() {
            result
        } else {
            QueryResult::Error {
                code: ErrorCode::Cancelled,
            }
        }
    }
}

/// Opaque owner-issued paging position. The owner must additionally retire its
/// backing cursor at completion, eviction, scope invalidation or cancellation.
#[derive(Clone, Debug)]
pub struct Continuation {
    id: ContinuationId,
    scope: Scope,
    target: RequestTarget,
    revision: RevisionRef,
    text_revision: Option<TextRevisionRef>,
    matching: ScopeMatch,
    capability: Capability,
    remaining: Budget,
    deadline: MonoInstant,
    cancellation: CancellationToken,
}
impl Continuation {
    pub fn new(
        request: &RequestMeta,
        id: ContinuationId,
        revision: RevisionRef,
        remaining: Budget,
    ) -> Result<Self, ErrorCode> {
        // The eventual owner snapshot must validate these revisions again.
        // Reject contradictory metadata before issuing even an opaque cursor.
        let anchor_matches = match request.target {
            RequestTarget::Object(object) => object == revision.object,
            RequestTarget::Root => request.scope.root.is_some(),
            _ => false,
        };
        if !anchor_matches
            || !revision.object.belongs_to(request.scope)
            || request.revision.is_some_and(|r| r != revision)
            || request
                .text_revision
                .is_some_and(|r| r.object != revision.object)
            || (request.required_match == ScopeMatch::ObjectRevision && request.revision.is_none())
            || (request.required_match == ScopeMatch::TextRevision
                && request.text_revision.is_none())
        {
            return Err(ErrorCode::Stale);
        }
        if !remaining.valid() || !remaining.fits(request.budget) {
            return Err(ErrorCode::InvalidBudget);
        }
        Ok(Self {
            id,
            scope: request.scope,
            target: request.target,
            revision,
            text_revision: request.text_revision,
            matching: request.required_match,
            capability: request.capability,
            remaining,
            deadline: request.deadline,
            cancellation: request.cancellation.clone(),
        })
    }
    pub fn resume(
        &self,
        next: &RequestMeta,
        current: &ScopeState,
        now: MonoInstant,
    ) -> Result<ContinuationId, ErrorCode> {
        if self.cancellation.is_cancelled() || next.cancellation.is_cancelled() {
            return Err(ErrorCode::CancelledBeforeDispatch);
        }
        if !now.before(self.deadline)
            || !now.before(next.deadline)
            || !self.deadline.at_or_after(next.deadline)
        {
            return Err(ErrorCode::Deadline);
        }
        if next.target != self.target
            || next.required_match != self.matching
            || next.capability != self.capability
            || next.text_revision != self.text_revision
            // Carry the anchor into actual dispatch, even under a weaker minimum.
            || next.revision != Some(self.revision)
            || next.scope.root != self.scope.root
            || next.scope.document != self.scope.document
            || !current.matches(
                self.scope,
                self.target,
                self.matching,
                Some(self.revision),
                self.text_revision,
            )
            || !current.matches(
                next.scope,
                next.target,
                next.required_match,
                next.revision,
                next.text_revision,
            )
            || !current.matches(
                self.scope,
                RequestTarget::Object(self.revision.object),
                ScopeMatch::ObjectRevision,
                Some(self.revision),
                None,
            )
        {
            return Err(ErrorCode::Stale);
        }
        if !next.budget.valid() || !next.budget.fits(self.remaining) {
            return Err(ErrorCode::InvalidBudget);
        }
        Ok(self.id)
    }
    pub fn revision(&self) -> RevisionRef {
        self.revision
    }
}

#[derive(Clone)]
// Inline continuation avoids a second allocation for each partial page.
#[allow(clippy::large_enum_variant)]
pub enum QueryResult<T> {
    Complete {
        facts: T,
        revision: Option<RevisionRef>,
    },
    Partial {
        facts: T,
        revision: RevisionRef,
        continuation: Continuation,
    },
    Error {
        code: ErrorCode,
    },
}
impl<T> std::fmt::Debug for QueryResult<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Complete { .. } => f.write_str("Complete([redacted])"),
            Self::Partial { .. } => f.write_str("Partial([redacted])"),
            Self::Error { code } => f.debug_tuple("Error").field(code).finish(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Permission {
    Granted,
    Denied,
    Unknown,
}
/// Content binding is supplied by the trusted authorization broker, never by
/// hashing protected input. No content bytes are carried or logged here.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ConsentBinding {
    pub target: ObjectRef,
    pub action: Capability,
    pub content_fingerprint: [u8; 32],
}
#[derive(Clone, Copy)]
pub struct ConsentGrant {
    binding: ConsentBinding,
    request: RequestId,
    expiry: MonoInstant,
}
impl ConsentGrant {
    /// Issued only by the user-consent owner after explicit approval.
    /// Does not grant OS permission or replace owner-thread target validation.
    pub fn approved(
        binding: ConsentBinding,
        request: RequestId,
        expiry: MonoInstant,
        sensitivity: Sensitivity,
    ) -> Result<Self, ErrorCode> {
        if matches!(sensitivity, Sensitivity::Protected | Sensitivity::Unknown) {
            return Err(ErrorCode::Protected);
        }
        Ok(Self {
            binding,
            request,
            expiry,
        })
    }
}
// Keep the rare consent proof inline rather than allocating on action dispatch.
#[allow(clippy::large_enum_variant)]
pub enum ActionAuthorization {
    Ordinary,
    ConsentRequired {
        binding: ConsentBinding,
        grant: Option<ConsentGrant>,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeReceipt {
    ReportedSuccess,
    ReportedFailure,
    DispatchUnknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectEvidence {
    pub request: RequestId,
    pub target: ObjectRef,
    pub observed_at: MonoInstant,
    pub revision: Option<RevisionRef>,
    pub text_revision: Option<TextRevisionRef>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionOutcome {
    Rejected(ErrorCode),
    Accepted(RequestId),
    CancelledBeforeDispatch,
    Dispatched(RequestId),
    NativeReceipt(NativeReceipt),
    Observed(EffectEvidence),
    OutcomeUnknown(ErrorCode),
}
impl ActionOutcome {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Rejected(_)
                | Self::CancelledBeforeDispatch
                | Self::Observed(_)
                | Self::OutcomeUnknown(_)
        )
    }
    pub fn legacy_receipt(id: RequestId, returned: bool) -> Self {
        // True is at most reported acceptance, never actual native effect.
        // False conflates unsupported, rejection, and execution failure.
        if returned {
            Self::Accepted(id)
        } else {
            Self::OutcomeUnknown(ErrorCode::OutcomeUnknown)
        }
    }
}
impl RequestMeta {
    /// Native action authorization is separate from provider support.
    /// The caller selects the consent policy from trusted command metadata, not UI text.
    pub fn begin_action(
        &self,
        current: &ScopeState,
        now: MonoInstant,
        capability: CapabilityState,
        permission: Permission,
        sensitivity: Sensitivity,
        authorization: ActionAuthorization,
    ) -> Result<ActionDispatch, ErrorCode> {
        if permission != Permission::Granted {
            return Err(ErrorCode::PermissionDenied);
        }
        if matches!(sensitivity, Sensitivity::Protected | Sensitivity::Unknown) {
            return Err(ErrorCode::Protected);
        }
        if sensitivity == Sensitivity::Sensitive
            && matches!(&authorization, ActionAuthorization::Ordinary)
        {
            return Err(ErrorCode::PermissionDenied);
        }
        let RequestTarget::Object(target) = self.target else {
            return Err(ErrorCode::Stale);
        };
        // C0 minimum for intrinsically revision-sensitive actions. Select may
        // mean object selection (e.g. list item) or a native text selection.
        // C1 must require text revision for the latter and for routing/range
        // commands, including provider-specific operations.
        if (self.capability == Capability::Edit && self.text_revision.is_none())
            || (self.capability == Capability::Select
                && self.revision.is_none()
                && self.text_revision.is_none())
        {
            return Err(ErrorCode::Stale);
        }
        if let ActionAuthorization::ConsentRequired { binding, grant } = authorization {
            let grant = grant.ok_or(ErrorCode::PermissionDenied)?;
            if grant.binding != binding
                || binding.target != target
                || binding.action != self.capability
                || grant.request != self.id
                || !now.before(grant.expiry)
            {
                return Err(ErrorCode::PermissionDenied);
            }
        }
        self.begin_dispatch(current, now, capability)
            .map(|permit| ActionDispatch {
                permit,
                dispatched_at: now,
                target,
            })
    }
}
/// Consumed to produce one terminal outcome. Native receipt is deliberately
/// not proof of an effect; owner observes the actual target postcondition separately.
pub struct ActionDispatch {
    permit: DispatchPermit,
    dispatched_at: MonoInstant,
    target: ObjectRef,
}
impl ActionDispatch {
    pub fn request(&self) -> &RequestMeta {
        self.permit.request()
    }
    pub fn dispatched(&self) -> ActionOutcome {
        ActionOutcome::Dispatched(self.permit.request_id())
    }
    pub fn receipt(&self, receipt: NativeReceipt) -> ActionOutcome {
        ActionOutcome::NativeReceipt(receipt)
    }
    pub fn finish(
        self,
        current: &ScopeState,
        now: MonoInstant,
        evidence: Option<EffectEvidence>,
    ) -> ActionOutcome {
        let request = &self.permit.request;
        // An intentional edit may advance the object/text revision. The old
        // revision was validated before dispatch; only same-target independent
        // postcondition evidence for the current revision can establish effect.
        let matching = match request.required_match {
            ScopeMatch::ObjectRevision | ScopeMatch::TextRevision => {
                if request.scope.document.is_some() {
                    ScopeMatch::Document
                } else {
                    ScopeMatch::Window
                }
            }
            other => other,
        };
        if !request.cancellation.is_cancelled()
            && now.before(request.deadline)
            && current.matches(request.scope, request.target, matching, None, None)
            && request.scope.document == current.scope.document
        {
            if let Some(e) = evidence {
                if e.request == self.permit.request_id()
                    && e.target == self.target
                    && e.observed_at.at_or_after(self.dispatched_at)
                    && now.at_or_after(e.observed_at)
                    && e.revision
                        .is_none_or(|r| r.object == self.target && current.revision == Some(r))
                    && e.text_revision
                        .is_none_or(|r| r.object == self.target && current.text_revision == Some(r))
                    && request.revision.is_none_or(|before| {
                        e.revision
                            .is_some_and(|after| after.revision.get() >= before.revision.get())
                    })
                    && request.text_revision.is_none_or(|before| {
                        e.text_revision
                            .is_some_and(|after| after.revision.get() >= before.revision.get())
                    })
                    && request.cancellation.complete()
                {
                    return ActionOutcome::Observed(e);
                }
            }
        }
        ActionOutcome::OutcomeUnknown(ErrorCode::OutcomeUnknown)
    }
}

/// Optional narrow owner-thread port. Provider-specific operation data is not
/// forced into a common enum. The owner resolves scope and capability, obtains
/// a permit immediately before calling this method, and completes the result.
pub trait NativeQueryPort<Q> {
    type Facts;
    fn read(&mut self, query: Q, permit: &DispatchPermit) -> (Usage, QueryResult<Self::Facts>);
}

/// Opt-in typed action path beside ApplicationActions. No Send/Sync bound:
/// implementations and dispatch permits stay on the actual native owner lane.
pub trait NativeActionPort<A> {
    fn execute(&mut self, action: A, dispatch: &ActionDispatch) -> NativeReceipt;
}
