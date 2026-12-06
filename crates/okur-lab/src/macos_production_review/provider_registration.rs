//! General owner-local registration boundary for the production adapter.
//!
//! Structural AX evidence is deliberately not a positive sensitivity or
//! document revision grant. The host must independently establish and publish
//! the exact ordinary authority before registration. No laboratory journal,
//! arbitrary application allowlist, content read, input or output is used here.
use crate::focus_scope::FocusScope;
use okur_core::semantic_contract::{
    ErrorCode, Permission, ProviderInstanceId, ScopeState, Sensitivity, SessionId, SourceRef,
};
use okur_runtime::events::{LiveContext, ProviderHealth};
use okur_runtime::native_requests::NativeOwner;
use okur_runtime::EventSink;
use xa11y_macos::{ReaderObservationReceipt, ReaderSession, ReaderTextError};

#[derive(Clone, Copy)]
struct OriginalAuthority {
    generation: u64,
    context: LiveContext,
    document_epoch: u64,
    last_verified_expiry: std::time::Instant,
}

fn structural_scope_matches(structural: ScopeState, candidate: ScopeState) -> bool {
    structural
        == ScopeState {
            scope: okur_core::semantic_contract::Scope {
                root: None,
                document: None,
                ..candidate.scope
            },
            object: None,
            revision: None,
            text_revision: None,
        }
}

fn native_error(error: ReaderTextError) -> ErrorCode {
    match error {
        ReaderTextError::PermissionDenied => ErrorCode::PermissionDenied,
        ReaderTextError::Protected => ErrorCode::Protected,
        ReaderTextError::Unsupported => ErrorCode::Unsupported,
        ReaderTextError::Oversize => ErrorCode::InvalidBudget,
        _ => ErrorCode::Stale,
    }
}

/// One exclusive native reader and one originally observed provider.
/// Prepare does not publish authority. Registration attaches to the actual
/// C1 provider lease, not to caller-provided metadata alone. The owner-local
/// AX receipt is never replaced by a pending query or a successor scope.
pub struct ProviderRegistration<'a> {
    reader: &'a mut ReaderSession,
    sink: &'a EventSink,
    receipt: ReaderObservationReceipt,
    scopes: FocusScope,
    structural: ScopeState,
    capture_generation: u64,
    original: Option<OriginalAuthority>,
    owner: Option<NativeOwner>,
    wake_installed: bool,
    retired: bool,
}

impl<'a> ProviderRegistration<'a> {
    /// Called on the native AX owner, before original foreground publication.
    /// Session/provider IDs must be issued by the existing host lifecycle;
    /// this adapter does not allocate another namespace.
    pub fn prepare(
        reader: &'a mut ReaderSession,
        sink: &'a EventSink,
        session: SessionId,
        provider: ProviderInstanceId,
        allowed: impl Fn() -> bool,
    ) -> Result<Self, ErrorCode> {
        let capture_generation = sink.live_generation().ok_or(ErrorCode::Stale)?;
        let policy = || {
            allowed()
                && !sink.is_closed()
                && xa11y_macos::reader_accessibility_trusted()
                && !crate::secure_input_active()
        };
        let receipt = reader
            .structure_observation_guarded(policy)
            .map_err(native_error)?;
        if !reader.revalidate_observation(&receipt, policy) {
            return Err(ErrorCode::Stale);
        }
        if sink.live_generation() != Some(capture_generation) {
            reader.retire_observation(&receipt);
            return Err(ErrorCode::Stale);
        }
        let mut scopes = FocusScope::new(session, provider);
        let structural = match scopes.observe_owned(receipt.structure().anchor.into()) {
            Ok(state) => state,
            Err(error) => {
                reader.retire_observation(&receipt);
                return Err(error);
            }
        };
        Ok(Self {
            reader,
            sink,
            receipt,
            scopes,
            structural,
            capture_generation,
            original: None,
            owner: None,
            wake_installed: false,
            retired: false,
        })
    }

    pub fn structural_scope(&self) -> ScopeState {
        self.structural
    }
    pub fn capture_generation(&self) -> u64 {
        self.capture_generation
    }
    pub fn source(&self) -> SourceRef {
        self.scopes.source()
    }

    /// Negative-only local boundary, usable before a possibly contended
    /// C1 read and between individual native acquisitions. No content,
    /// new observation, positive sensitivity or revision proof.
    pub fn original_native_policy(&self, allowed: impl Fn() -> bool) -> bool {
        !self.retired
            && allowed()
            && !self.sink.is_closed()
            && xa11y_macos::reader_accessibility_trusted()
            && !crate::secure_input_active()
            && self.reader.observation_unrevoked(&self.receipt)
            && xa11y_macos::reader_frontmost_pid() == Some(self.receipt.structure().application_pid)
            && allowed()
            && !crate::secure_input_active()
    }

    // No application content or authority is supplied by this predicate.
    fn native_current(&self, allowed: &dyn Fn() -> bool) -> bool {
        !self.retired
            && self
                .scopes
                .matches_original(self.receipt.structure().anchor.into(), self.structural)
            && self
                .reader
                .revalidate_observation(&self.receipt, || self.original_native_policy(allowed))
    }

    // Missing live-state read can be contention, not positive evidence of
    // expiry. Return Busy without native work or lease renewal. A different
    // observed generation/context/epoch is definitively not the original.
    fn shared_current(&self, original: OriginalAuthority) -> Result<std::time::Instant, ErrorCode> {
        if self.sink.is_closed() {
            return Err(ErrorCode::ProviderLost);
        }
        if self.sink.document_epoch().current() != original.document_epoch {
            return Err(ErrorCode::Stale);
        }
        match self.sink.live_generation() {
            Some(generation) if generation != original.generation => return Err(ErrorCode::Stale),
            None => return Err(ErrorCode::Busy),
            Some(_) => {}
        }
        let provider = self.source().provider.ok_or(ErrorCode::Fault)?;
        let lease = self.sink.live_lease(provider).ok_or_else(|| {
            if std::time::Instant::now() >= original.last_verified_expiry {
                ErrorCode::Stale
            } else {
                ErrorCode::Busy
            }
        })?;
        if lease.generation != original.generation
            || lease.context != original.context
            || lease.expires_at <= std::time::Instant::now()
        {
            return Err(ErrorCode::Stale);
        }
        if self.sink.document_epoch().current() != original.document_epoch {
            return Err(ErrorCode::Stale);
        }
        Ok(lease.expires_at)
    }

    /// Attach only after the host independently publishes this original
    /// provider and its ordinary permission/sensitivity. Never use a
    /// structural observation to manufacture Ordinary, object or revision.
    /// The caller's committed context is verified against the actual C1
    /// lease and exact one-generation publication from the capture ticket.
    pub fn register_published(
        &mut self,
        generation: u64,
        context: LiveContext,
        document_epoch: u64,
        allowed: impl Fn() -> bool,
    ) -> Result<(), ErrorCode> {
        if self.retired
            || self.original.is_some()
            || self.capture_generation.checked_add(1) != Some(generation)
            || !structural_scope_matches(self.structural, context.resolved)
        {
            return Err(ErrorCode::Stale);
        }
        if context.permission != Permission::Granted {
            return Err(ErrorCode::PermissionDenied);
        }
        if context.sensitivity != Sensitivity::Ordinary {
            return Err(ErrorCode::Protected);
        }
        if context.health != ProviderHealth::Healthy {
            return Err(ErrorCode::ProviderLost);
        }
        // The original epoch is supplied by the publication owner; never
        // recapture the current epoch to make a stale attachment appear fresh.
        let provider = self.source().provider.ok_or(ErrorCode::Fault)?;
        let lease = self.sink.live_lease(provider).ok_or(ErrorCode::Busy)?;
        let original = OriginalAuthority {
            generation,
            context,
            document_epoch,
            last_verified_expiry: lease.expires_at,
        };
        self.shared_current(original)?;
        // The caller must stop/retire its pending original publication if
        // registration fails. Register the native owner before the source
        // so subsequent partial setup has the actual C1 retirement handle.
        self.original = Some(original);
        let result = (|| {
            if !self.native_current(&allowed) {
                return Err(ErrorCode::Stale);
            }
            self.shared_current(original)?;
            let owner = self.sink.native_broker().register_owner(provider)?;
            self.owner = Some(owner);
            self.sink.register_live_source(generation, self.source())?;
            let waker = self.reader.command_waker().map_err(native_error)?;
            self.wake_installed = true;
            self.owner
                .as_ref()
                .ok_or(ErrorCode::Fault)?
                .register_command_waker(&waker)?;
            self.shared_current(original)?;
            if !self.native_current(&allowed) {
                return Err(ErrorCode::Stale);
            }
            let last_verified_expiry = self.shared_current(original)?;
            self.original = Some(OriginalAuthority {
                last_verified_expiry,
                ..original
            });
            Ok(())
        })();
        if result.is_err() {
            self.retire();
        }
        result
    }

    /// Original registration fence for the owner's bounded acquisition
    /// operations. No native calls while C1 is Busy, no new scope/heartbeat.
    /// Final broker acceptance and provider-specific positive revision proof
    /// remain mandatory; this is only the structural owner boundary.
    pub fn validate_original(&mut self, allowed: impl Fn() -> bool) -> Result<(), ErrorCode> {
        if self.retired {
            return Err(ErrorCode::Stale);
        }
        let original = self.original.ok_or(ErrorCode::Unsupported)?;
        let result = (|| {
            if !allowed() || !xa11y_macos::reader_accessibility_trusted() {
                return Err(ErrorCode::PermissionDenied);
            }
            if crate::secure_input_active() {
                return Err(ErrorCode::Protected);
            }
            if !self.original_native_policy(&allowed) {
                return Err(ErrorCode::Stale);
            }
            self.shared_current(original)?;
            if !self.native_current(&allowed) {
                return Err(ErrorCode::Stale);
            }
            self.shared_current(original)
        })();
        match result {
            Ok(last_verified_expiry) => {
                self.original = Some(OriginalAuthority {
                    last_verified_expiry,
                    ..original
                });
                Ok(())
            }
            Err(error) => {
                if error != ErrorCode::Busy {
                    self.retire();
                }
                Err(error)
            }
        }
    }

    pub fn original_authority(&self) -> Result<(u64, LiveContext, u64), ErrorCode> {
        let original = self
            .original
            .filter(|_| !self.retired && self.owner.is_some())
            .ok_or(ErrorCode::Stale)?;
        self.shared_current(original)?;
        Ok((
            original.generation,
            original.context,
            original.document_epoch,
        ))
    }

    /// Borrow the actual native owner observation without transferring it
    /// or minting another receipt. Native acquisition still needs the
    /// original per-call policy and independent provider-specific witness.
    pub fn original_reader(
        &self,
    ) -> Result<(&ReaderSession, &ReaderObservationReceipt), ErrorCode> {
        if self.retired || self.owner.is_none() || !self.reader.observation_unrevoked(&self.receipt)
        {
            return Err(ErrorCode::Stale);
        }
        Ok((self.reader, &self.receipt))
    }

    pub fn owner(&self) -> Option<&NativeOwner> {
        if self.retired {
            None
        } else {
            self.owner.as_ref()
        }
    }

    /// Retire local original authority first, then the actual C1 owner.
    /// If attachment failed before acquiring the C1 owner handle, the
    /// publication owner must retire its pending authority through the
    /// existing host lifecycle. No sampled global invalidation (which
    /// could close a successor) or fabricated native owner is used.
    /// Never reacquire or retire a replacement receipt by native PID.
    pub fn retire(&mut self) {
        if self.retired {
            return;
        }
        self.retired = true;
        self.reader.retire_observation(&self.receipt);
        self.scopes.retire();
        if self.wake_installed {
            self.reader.retire_command_waker();
            self.wake_installed = false;
        }
        if let Some(owner) = self.owner.take() {
            drop(owner);
        }
        self.original = None;
    }
}

impl Drop for ProviderRegistration<'_> {
    fn drop(&mut self) {
        self.retire();
    }
}
