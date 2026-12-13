//! Authoritative, content-free foreground context and per-producer ordering.
//! Actual native identity/permission acquisition remains on the platform owner.
use okur_core::semantic_contract::{
    ErrorCode, Fact, Permission, ProviderInstanceId, ScopeState, Sensitivity, SessionId, SourceRef,
    SourceSequence,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

pub(crate) const MAX_ACTIVE_PROVIDERS: usize = 8;
const MAX_PROVIDER_IDENTITIES: usize = 64;
const MAX_LIVE_SOURCES: usize = 256;
pub const HEALTH_LEASE: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderHealth {
    Healthy,
    Unhealthy,
    Unknown,
}

/// Independently resolved structural snapshot. No content or native handles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveContext {
    pub resolved: ScopeState,
    pub permission: Permission,
    pub sensitivity: Sensitivity,
    pub editable: Fact<bool>,
    pub health: ProviderHealth,
}

/// Copyable snapshot for the next command-admission owner. Expiry and
/// generation must be checked again at the eventual command commit fence.
#[derive(Clone, Copy, Debug)]
pub struct LiveLease {
    pub generation: u64,
    pub context: LiveContext,
    pub expires_at: Instant,
}

#[derive(Default)]
pub(crate) struct LiveState {
    pub(crate) generation: u64,
    // Monotonic revocation watermark for the nonblocking W1 callback.
    // Only C1 lifecycle writers can advance it; this is not a second
    // authority registry. New snapshots still require a locked C1 lease.
    pub(crate) command_generation: Arc<AtomicU64>,
    pub(crate) session: Option<SessionId>,
    active: Vec<LiveContext>,
    // No provider identity is reused once retired. Bounded session registry.
    known: Vec<KnownProvider>,
    sources: Vec<Arc<SourceOrder>>,
    expires_at: Option<Instant>,
    // One-way private modal transition. No new native provider may publish
    // into this retired document lane, even with a different incarnation.
    preview_document_retired: bool,
}

// This is the existing bounded C1 provider identity registry, not a
// second connection authority table. A retired incarnation is never reused.
struct KnownProvider {
    id: ProviderInstanceId,
    retired: bool,
    connection_claimed: AtomicBool,
}

pub(crate) struct SourceOrder {
    pub(crate) publication: Mutex<()>,
    source: SourceRef,
    offered: AtomicU64,
    reduced: AtomicU64,
    gaps: AtomicU64,
}
impl SourceOrder {
    fn new(source: SourceRef) -> Self {
        Self {
            publication: Mutex::new(()),
            source,
            offered: AtomicU64::new(0),
            reduced: AtomicU64::new(0),
            gaps: AtomicU64::new(0),
        }
    }
    pub(crate) fn can_offer(&self, sequence: SourceSequence) -> bool {
        sequence.get() > self.offered.load(Ordering::Acquire)
    }
    pub(crate) fn offer(&self, sequence: SourceSequence) -> bool {
        let sequence = sequence.get();
        let Ok(previous) = self
            .offered
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (sequence > old).then_some(sequence)
            })
        else {
            return false;
        };
        let gap = sequence - previous - 1;
        let _ = self
            .gaps
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                Some(old.saturating_add(gap))
            });
        true
    }
    // Only the single EventReceiver mutates reduction watermarks.
    pub(crate) fn can_reduce(&self, sequence: SourceSequence) -> bool {
        let sequence = sequence.get();
        sequence <= self.offered.load(Ordering::Acquire)
            && sequence > self.reduced.load(Ordering::Acquire)
    }
    pub(crate) fn reduce(&self, sequence: SourceSequence) -> bool {
        let sequence = sequence.get();
        sequence <= self.offered.load(Ordering::Acquire)
            && self
                .reduced
                .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                    (sequence > old).then_some(sequence)
                })
                .is_ok()
    }
}

impl LiveState {
    pub(crate) fn fresh(&self, now: Instant) -> bool {
        self.expires_at.is_some_and(|deadline| now < deadline)
    }
    pub(crate) fn expired(&self, now: Instant) -> bool {
        self.expires_at.is_some_and(|deadline| now >= deadline)
    }
    pub(crate) fn context(&self, provider: Option<ProviderInstanceId>) -> Option<LiveContext> {
        self.active
            .iter()
            .copied()
            .find(|context| context.resolved.scope.provider == provider)
    }
    pub(crate) fn lease(&self, provider: ProviderInstanceId, now: Instant) -> Option<LiveLease> {
        let expires_at = self.expires_at?;
        if now >= expires_at {
            return None;
        }
        Some(LiveLease {
            generation: self.generation,
            context: self.context(Some(provider))?,
            expires_at,
        })
    }
    pub(crate) fn source(&self, source: SourceRef) -> Option<Arc<SourceOrder>> {
        self.sources
            .iter()
            .find(|order| order.source == source)
            .cloned()
    }
    pub(crate) fn source_gaps(&self) -> u64 {
        self.sources.iter().fold(0_u64, |sum, source| {
            sum.saturating_add(source.gaps.load(Ordering::Relaxed))
        })
    }
    fn advance(&mut self) -> Result<(), ErrorCode> {
        let next = self
            .generation
            .checked_add(1)
            .filter(|next| *next != u64::MAX)
            .ok_or(ErrorCode::Fault)?;
        // Revoke the old ticket BEFORE mutating the authoritative context.
        // A reader can only validate the new ticket after the lifecycle
        // writer releases its lock.
        self.command_generation.store(next, Ordering::Release);
        self.generation = next;
        Ok(())
    }
    /// Called only under the lifecycle write lock. The independently resolved
    /// group explicitly establishes which providers refer to the foreground.
    /// We never infer equivalence from coincident numeric native identifiers.
    pub(crate) fn publish(
        &mut self,
        expected: u64,
        contexts: &[LiveContext],
        now: Instant,
    ) -> Result<bool, ErrorCode> {
        if self.preview_document_retired || expected != self.generation {
            return Err(ErrorCode::Stale);
        }
        // An expired authority cannot be revived by a delayed heartbeat.
        // Native recovery must establish a new session/incarnation.
        if self.expired(now) {
            return Err(ErrorCode::ProviderLost);
        }
        if contexts.is_empty() || contexts.len() > MAX_ACTIVE_PROVIDERS {
            return Err(ErrorCode::InvalidBudget);
        }
        let session = contexts
            .first()
            .ok_or(ErrorCode::Stale)?
            .resolved
            .scope
            .session;
        if self.session.is_some_and(|existing| existing != session) {
            return Err(ErrorCode::Stale);
        }
        let mut new_count = 0_usize;
        for (index, context) in contexts.iter().enumerate() {
            let resolved = context.resolved;
            let scope = resolved.scope;
            let provider = scope.provider.ok_or(ErrorCode::Stale)?;
            if !scope.is_well_formed()
                || scope.session != session
                || scope.window.is_none()
                || scope.focus.is_none()
                || resolved
                    .object
                    .is_some_and(|object| !object.belongs_to(scope))
                || resolved
                    .revision
                    .is_some_and(|revision| Some(revision.object) != resolved.object)
                || resolved
                    .text_revision
                    .is_some_and(|revision| Some(revision.object) != resolved.object)
                || contexts
                    .iter()
                    .take(index)
                    .any(|prior| prior.resolved.scope.provider == Some(provider))
            {
                return Err(ErrorCode::Stale);
            }
            match self.known.iter().find(|entry| entry.id == provider) {
                Some(entry) if entry.retired => return Err(ErrorCode::Stale),
                Some(_) => {}
                None => new_count += 1,
            }
            if let Some(old) = self.context(Some(provider)) {
                if regresses(old.resolved, resolved) {
                    return Err(ErrorCode::Stale);
                }
            }
            if context.permission != Permission::Granted {
                return Err(ErrorCode::PermissionDenied);
            }
            if matches!(
                context.sensitivity,
                Sensitivity::Protected | Sensitivity::Unknown
            ) {
                return Err(ErrorCode::Protected);
            }
            if context.health != ProviderHealth::Healthy {
                return Err(ErrorCode::ProviderLost);
            }
        }
        if self
            .known
            .len()
            .checked_add(new_count)
            .is_none_or(|len| len > MAX_PROVIDER_IDENTITIES)
        {
            return Err(ErrorCode::Fault);
        }
        let deadline = now.checked_add(HEALTH_LEASE).ok_or(ErrorCode::Fault)?;
        let changed = self.active.len() != contexts.len()
            || contexts
                .iter()
                .any(|context| !self.active.contains(context));
        if changed {
            self.advance()?;
            for provider in contexts
                .iter()
                .filter_map(|context| context.resolved.scope.provider)
            {
                if !self.known.iter().any(|entry| entry.id == provider) {
                    self.known.push(KnownProvider {
                        id: provider,
                        retired: false,
                        connection_claimed: AtomicBool::new(false),
                    });
                }
            }
            self.active.clear();
            self.active.extend_from_slice(contexts);
            self.session = Some(session);
        }
        self.expires_at = Some(deadline);
        Ok(changed)
    }
    /// Renew only the exact already-published group, never replace authority.
    #[cfg(any(test, feature = "native-refetch-qualification"))]
    pub(crate) fn renew_original(
        &mut self,
        expected: u64,
        contexts: &[LiveContext],
        now: Instant,
    ) -> Result<Instant, ErrorCode> {
        if self.generation != expected || contexts.is_empty() || self.active.as_slice() != contexts
        {
            return Err(ErrorCode::Stale);
        }
        if !self.fresh(now) {
            return Err(ErrorCode::ProviderLost);
        }
        let deadline = now.checked_add(HEALTH_LEASE).ok_or(ErrorCode::Fault)?;
        self.expires_at = Some(deadline);
        Ok(deadline)
    }

    /// Owner-observed same-object revision transition after an action.
    /// Never infer that another active provider's snapshot is still current.
    /// Multi-provider changes require a separately resolved whole group.
    pub(crate) fn publish_action_revision(
        &mut self,
        expected: u64,
        before: LiveContext,
        after: LiveContext,
        now: Instant,
    ) -> Result<bool, ErrorCode> {
        if self.generation != expected
            || !self.fresh(now)
            || self.context(before.resolved.scope.provider) != Some(before)
        {
            return Err(ErrorCode::Stale);
        }
        if after == before {
            return Ok(false);
        }
        if self.active.len() != 1
            || after.resolved.scope != before.resolved.scope
            || before.resolved.object.is_none()
            || after.resolved.object != before.resolved.object
            || before.resolved.revision.is_some() && after.resolved.revision.is_none()
            || before.resolved.text_revision.is_some() && after.resolved.text_revision.is_none()
            || (LiveContext {
                resolved: before.resolved,
                ..after
            }) != before
            || regresses(before.resolved, after.resolved)
        {
            return Err(ErrorCode::Stale);
        }
        // A result does not renew health authority: preserve the previous
        // heartbeat deadline even when advancing the revision.
        let expiry = self.expires_at;
        let changed = self.publish(expected, &[after], now)?;
        self.expires_at = expiry;
        Ok(changed)
    }

    /// One claim across all source IDs of the original provider incarnation.
    /// Called under the existing C1 read guard after original source and
    /// capacity validation. The atomic claim does not require a writer.
    pub(crate) fn claim_connection(&self, provider: ProviderInstanceId) -> bool {
        self.known
            .iter()
            .find(|entry| entry.id == provider && !entry.retired)
            .is_some_and(|entry| {
                entry
                    .connection_claimed
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            })
    }

    pub(crate) fn register_source(
        &mut self,
        expected: u64,
        source: SourceRef,
    ) -> Result<(), ErrorCode> {
        if expected != self.generation
            || self.session != Some(source.session)
            || self.context(source.provider).is_none()
        {
            return Err(ErrorCode::Stale);
        }
        if self.source(source).is_some() {
            return Ok(());
        }
        if self.sources.len() >= MAX_LIVE_SOURCES {
            return Err(ErrorCode::Fault);
        }
        self.sources.push(Arc::new(SourceOrder::new(source)));
        Ok(())
    }
    #[cfg(any(test, feature = "native-refetch-qualification"))]
    pub(crate) fn retire_preview_document(
        &mut self,
        expected: u64,
        context: LiveContext,
        provider: ProviderInstanceId,
        now: Instant,
    ) -> Result<(), ErrorCode> {
        if self.preview_document_retired
            || self.generation != expected
            || !self.fresh(now)
            || self.active.as_slice() != [context]
            || context.resolved.scope.provider != Some(provider)
        {
            return Err(ErrorCode::Stale);
        }
        if !self.retire(provider)? {
            return Err(ErrorCode::Fault);
        }
        self.preview_document_retired = true;
        Ok(())
    }

    pub(crate) fn retire(&mut self, provider: ProviderInstanceId) -> Result<bool, ErrorCode> {
        let Some(index) = self
            .known
            .iter()
            .position(|entry| entry.id == provider && !entry.retired)
        else {
            return Err(ErrorCode::Stale);
        };
        self.advance()?;
        let entry = self.known.get_mut(index).ok_or(ErrorCode::Fault)?;
        entry.retired = true;
        self.active
            .retain(|context| context.resolved.scope.provider != Some(provider));
        self.sources
            .retain(|source| source.source.provider != Some(provider));
        let empty = self.active.is_empty();
        if empty {
            self.expires_at = None;
        }
        Ok(empty)
    }
}

fn regresses(old: ScopeState, next: ScopeState) -> bool {
    let old_scope = old.scope;
    let next_scope = next.scope;
    // Numeric identity tokens are comparable only in their owner namespace.
    // A restored live window/root is legitimate; never sort providers globally.
    if old_scope.process == next_scope.process && old_scope.window == next_scope.window {
        if old_scope
            .focus
            .zip(next_scope.focus)
            .is_some_and(|(a, b)| b.get() < a.get())
        {
            return true;
        }
        if old_scope.root == next_scope.root
            && old_scope
                .document
                .zip(next_scope.document)
                .is_some_and(|(a, b)| b.get() < a.get())
        {
            return true;
        }
    }
    old.object.is_some()
        && old.object == next.object
        && (old
            .revision
            .zip(next.revision)
            .is_some_and(|(a, b)| b.revision.get() < a.revision.get())
            || old
                .text_revision
                .zip(next.text_revision)
                .is_some_and(|(a, b)| b.revision.get() < a.revision.get()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::semantic_contract::*;
    pub(crate) fn context(provider: ProviderInstanceId) -> LiveContext {
        LiveContext {
            resolved: ScopeState {
                scope: Scope {
                    provider: Some(provider),
                    process: Some(ProcessIncarnation::FIRST),
                    window: Some(WindowIncarnation::FIRST),
                    focus: Some(FocusGeneration::FIRST),
                    ..Scope::session(SessionId::FIRST)
                },
                object: None,
                revision: None,
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        }
    }
    #[test]
    fn independent_providers_and_retirement() -> Result<(), ErrorCode> {
        let mut live = LiveState::default();
        let now = Instant::now();
        let a = context(ProviderInstanceId::FIRST);
        let b = context(
            ProviderInstanceId::FIRST
                .checked_next()
                .ok_or(ErrorCode::Fault)?,
        );
        assert!(live.publish(0, &[a, b], now)?);
        let source = |context: LiveContext| SourceRef {
            session: context.resolved.scope.session,
            provider: context.resolved.scope.provider,
            source: SourceId::FIRST,
        };
        live.register_source(1, source(a))?;
        live.register_source(1, source(b))?;
        let oa = live.source(source(a)).ok_or(ErrorCode::Fault)?;
        let ob = live.source(source(b)).ok_or(ErrorCode::Fault)?;
        let two = SourceSequence::FIRST
            .checked_next()
            .ok_or(ErrorCode::Fault)?;
        assert!(oa.offer(two));
        assert!(ob.offer(SourceSequence::FIRST));
        assert!(!oa.offer(SourceSequence::FIRST));
        assert!(oa.reduce(two));
        assert!(!oa.reduce(SourceSequence::FIRST));
        assert!(ob.reduce(SourceSequence::FIRST));
        assert_eq!(live.source_gaps(), 1);
        assert!(!live.retire(ProviderInstanceId::FIRST)?);
        assert!(live.source(source(a)).is_none());
        assert!(live.context(b.resolved.scope.provider).is_some());
        assert_eq!(live.publish(2, &[a, b], now), Err(ErrorCode::Stale));
        assert!(live.expired(now + HEALTH_LEASE));
        assert!(live
            .lease(
                b.resolved.scope.provider.ok_or(ErrorCode::Fault)?,
                now + HEALTH_LEASE
            )
            .is_none());
        Ok(())
    }
    #[test]
    fn expired_lease_cannot_be_revived_by_delayed_renewal() -> Result<(), ErrorCode> {
        let mut live = LiveState::default();
        let now = Instant::now();
        let current = context(ProviderInstanceId::FIRST);
        assert!(live.publish(0, &[current], now)?);
        assert!(!live.publish(1, &[current], now + HEALTH_LEASE / 2)?);
        assert_eq!(
            live.publish(1, &[current], now + HEALTH_LEASE + HEALTH_LEASE / 2),
            Err(ErrorCode::ProviderLost)
        );
        assert!(live
            .lease(ProviderInstanceId::FIRST, now + HEALTH_LEASE * 2)
            .is_none());
        Ok(())
    }
}
