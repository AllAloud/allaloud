//! Additive live semantic contracts. No native dependencies or replay wire changes.
//! Provider owners issue opaque tokens and perform actual native operations.
mod document_publication;
mod identity;
mod request;
mod text;
pub use document_publication::*;
pub use identity::*;
pub use request::*;
pub use text::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
}
pub const LIVE_VERSION: Version = Version { major: 1, minor: 0 };

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ProviderKind {
    Uia,
    Ia2,
    Msaa,
    Ax,
    AtSpi,
    Application,
    Other,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Capability {
    Role,
    Name,
    State,
    Value,
    Relations,
    Geometry,
    Text,
    NativeRange,
    Focus,
    Activate,
    Edit,
    Select,
    ProviderSpecific(u32),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapabilityState {
    Supported,
    Unsupported,
    Unknown,
    TemporarilyUnavailable,
    PermissionDenied,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sensitivity {
    Ordinary,
    Sensitive,
    Protected,
    Unknown,
}

/// No payload in the protected/unknown variants. Debug intentionally excludes known values.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Fact<T> {
    Known(T),
    Absent,
    Unknown,
    Unsupported,
    Denied,
    Protected,
    Unavailable,
}
impl<T> std::fmt::Debug for Fact<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Known(_) => "Known([redacted])",
            Self::Absent => "Absent",
            Self::Unknown => "Unknown",
            Self::Unsupported => "Unsupported",
            Self::Denied => "Denied",
            Self::Protected => "Protected",
            Self::Unavailable => "Unavailable",
        })
    }
}
impl<T> Fact<T> {
    /// Legacy absence is ambiguous, and protected/unknown classification never exposes values.
    pub fn from_legacy(value: Option<T>, sensitivity: Sensitivity) -> Self {
        match sensitivity {
            Sensitivity::Protected => Self::Protected,
            Sensitivity::Unknown => Self::Unknown,
            _ => value.map_or(Self::Unknown, Self::Known),
        }
    }
    pub fn known(self) -> Option<T> {
        if let Self::Known(value) = self {
            Some(value)
        } else {
            None
        }
    }
}
impl Fact<bool> {
    /// A legacy default false has no acquisition provenance.
    pub fn from_legacy_flag(value: bool, sensitivity: Sensitivity) -> Self {
        Self::from_legacy(value.then_some(true), sensitivity)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProviderFact<T> {
    pub source: SourceRef,
    pub provider_kind: ProviderKind,
    pub capability: Capability,
    pub fact: Fact<T>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorCode {
    Unsupported,
    PermissionDenied,
    Protected,
    Stale,
    InvalidBoundary,
    Busy,
    Deadline,
    CancelledBeforeDispatch,
    Cancelled,
    ProviderLost,
    Partial,
    OutcomeUnknown,
    Fault,
    NativeFailure,
    UnknownCapability,
    InvalidBudget,
    InvalidVersion,
}
impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ErrorCode {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShedReason {
    ReplaceableObservation,
    ProtectedPayload,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Admission {
    Accepted(Sequence),
    Coalesced(Sequence),
    Shed(ShedReason),
    Stale,
    FullFault,
    Closed,
}
impl Admission {
    /// The old bool means "no critical ingress failure", not "enqueued".
    pub fn legacy_bool(self) -> bool {
        matches!(
            self,
            Self::Accepted(_) | Self::Coalesced(_) | Self::Shed(_) | Self::Stale
        )
    }
}

/// Live metadata is independent of the historical AccessibilityEvent serializer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveMetadata {
    pub schema: Version,
    pub source: SourceRef,
    pub source_seq: SourceSequence,
    pub scope: Scope,
    pub matching: ScopeMatch,
    pub observed_at: MonoInstant,
    pub enqueued_at: MonoInstant,
    pub causal: Option<CausalId>,
    pub target: Option<ObjectRef>,
    pub revision: Option<RevisionRef>,
    pub text_revision: Option<TextRevisionRef>,
    pub sensitivity: Sensitivity,
}
impl LiveMetadata {
    pub fn validate(self, current: &ScopeState) -> Result<(), ErrorCode> {
        if self.schema != LIVE_VERSION {
            return Err(ErrorCode::InvalidVersion);
        }
        if self.source.session != self.scope.session
            || self.source.provider != self.scope.provider
            || !self.enqueued_at.at_or_after(self.observed_at)
        {
            return Err(ErrorCode::Stale);
        }
        // A revision-bearing observation must identify its object explicitly.
        // Do not infer a target from the current foreground or the revision.
        if self.target.is_none() && (self.revision.is_some() || self.text_revision.is_some()) {
            return Err(ErrorCode::Stale);
        }
        let target = self
            .target
            .map_or(RequestTarget::Session, RequestTarget::Object);
        if !current.matches(
            self.scope,
            target,
            self.matching,
            self.revision,
            self.text_revision,
        ) {
            return Err(ErrorCode::Stale);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
