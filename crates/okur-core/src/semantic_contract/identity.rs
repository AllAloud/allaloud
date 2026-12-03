//! Owner-issued identities; never encode native handles or replay node IDs.
use std::num::NonZeroU64;

macro_rules! identity {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
        pub struct $name(NonZeroU64);
        impl $name {
            pub const FIRST: Self = Self(NonZeroU64::MIN);
            pub fn checked_next(self) -> Option<Self> {
                self.0.get().checked_add(1).and_then(NonZeroU64::new).map(Self)
            }
            pub fn get(self) -> u64 { self.0.get() }
        }
    )+};
}
identity!(
    SessionId,
    ProviderInstanceId,
    ProcessIncarnation,
    WindowIncarnation,
    RootIncarnation,
    DocumentGeneration,
    FocusGeneration,
    ObjectGeneration,
    ObjectToken,
    Revision,
    TextRevision,
    RequestId,
    ProviderRangeToken,
    SourceId,
    SourceSequence,
    CausalId,
    ClockId,
    Sequence,
    ContinuationId
);

/// One counter per identity namespace/owning scope. Exhaustion requires retirement,
/// not resetting to FIRST. Live IDs are not durable or transferable across reader processes.
pub const MAX_LIVE_NATIVE_TOKENS: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Scope {
    pub session: SessionId,
    pub provider: Option<ProviderInstanceId>,
    pub process: Option<ProcessIncarnation>,
    pub window: Option<WindowIncarnation>,
    pub root: Option<RootIncarnation>,
    pub document: Option<DocumentGeneration>,
    pub focus: Option<FocusGeneration>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ScopeMatch {
    Session,
    Provider,
    Process,
    Window,
    Root,
    Document,
    Focus,
    ObjectRevision,
    TextRevision,
}

impl Scope {
    pub fn session(session: SessionId) -> Self {
        Self {
            session,
            provider: None,
            process: None,
            window: None,
            root: None,
            document: None,
            focus: None,
        }
    }

    pub fn is_well_formed(self) -> bool {
        (self.process.is_none() || self.provider.is_some())
            && (self.window.is_none() || self.process.is_some())
            && (self.root.is_none() || self.window.is_some())
            && (self.document.is_none() || self.root.is_some())
            && (self.focus.is_none() || self.window.is_some())
    }

    /// Minimum hierarchy; required absent fields never compare equal.
    /// Revision matching additionally requires a resolved object/revision (ScopeState).
    pub fn matches(self, current: Self, matching: ScopeMatch) -> bool {
        if !self.is_well_formed() || !current.is_well_formed() || self.session != current.session {
            return false;
        }
        if matching == ScopeMatch::Session {
            return true;
        }
        if !same_required(self.provider, current.provider) {
            return false;
        }
        if matching == ScopeMatch::Provider {
            return true;
        }
        if !same_required(self.process, current.process) {
            return false;
        }
        if matching == ScopeMatch::Process {
            return true;
        }
        if !same_required(self.window, current.window) {
            return false;
        }
        match matching {
            ScopeMatch::Window => true,
            ScopeMatch::Root => same_required(self.root, current.root),
            ScopeMatch::Document => {
                same_required(self.root, current.root)
                    && same_required(self.document, current.document)
            }
            ScopeMatch::Focus => {
                self.root == current.root
                    && self.document == current.document
                    && same_required(self.focus, current.focus)
            }
            // Never mistake scope-only comparison for revision evidence.
            ScopeMatch::ObjectRevision | ScopeMatch::TextRevision => false,
            _ => false,
        }
    }
}

fn same_required<T: Eq>(expected: Option<T>, current: Option<T>) -> bool {
    expected.is_some() && expected == current
}

/// Stable object identity excludes transient focus and text/document revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ObjectScope {
    pub session: SessionId,
    pub provider: ProviderInstanceId,
    pub process: ProcessIncarnation,
    pub window: WindowIncarnation,
    pub root: Option<RootIncarnation>,
    pub generation: ObjectGeneration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ObjectRef {
    pub scope: ObjectScope,
    pub token: ObjectToken,
}

impl ObjectRef {
    pub fn belongs_to(self, scope: Scope) -> bool {
        scope.is_well_formed()
            && self.scope.session == scope.session
            && Some(self.scope.provider) == scope.provider
            && Some(self.scope.process) == scope.process
            && Some(self.scope.window) == scope.window
            && self.scope.root == scope.root
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct RevisionRef {
    pub object: ObjectRef,
    pub revision: Revision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct TextRevisionRef {
    pub object: ObjectRef,
    pub revision: TextRevision,
}

/// Snapshot from the native owner immediately before dispatch. An object in
/// this snapshot is an independently resolved live token, never a request echo.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScopeState {
    pub scope: Scope,
    pub object: Option<ObjectRef>,
    pub revision: Option<RevisionRef>,
    pub text_revision: Option<TextRevisionRef>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestTarget {
    Session,
    Provider,
    Window,
    Root,
    Object(ObjectRef),
}

impl ScopeState {
    pub fn matches(
        &self,
        expected: Scope,
        target: RequestTarget,
        matching: ScopeMatch,
        revision: Option<RevisionRef>,
        text_revision: Option<TextRevisionRef>,
    ) -> bool {
        let target_ok = match target {
            RequestTarget::Session => expected.matches(self.scope, ScopeMatch::Session),
            RequestTarget::Provider => expected.matches(self.scope, ScopeMatch::Provider),
            RequestTarget::Window => expected.matches(self.scope, ScopeMatch::Window),
            RequestTarget::Root => expected.matches(self.scope, ScopeMatch::Root),
            RequestTarget::Object(object) => {
                object.belongs_to(expected)
                    && object.belongs_to(self.scope)
                    && self.object == Some(object)
                    && expected.document == self.scope.document
            }
        };
        if !target_ok {
            return false;
        }
        // ScopeMatch is a minimum, not permission to discard explicit constraints.
        // A root-scoped traversal may bind its independently resolved anchor; other
        // broad targets cannot carry ambiguous object revision metadata.
        let revision_target_ok = |object: ObjectRef| {
            matches!(target, RequestTarget::Object(o) if o == object)
                || (target == RequestTarget::Root && expected.root.is_some())
        };
        let resolves = |object: ObjectRef| {
            revision_target_ok(object)
                && object.belongs_to(expected)
                && object.belongs_to(self.scope)
                && self.object == Some(object)
                && expected.document == self.scope.document
        };
        if !revision.is_none_or(|r| resolves(r.object) && self.revision == Some(r))
            || !text_revision.is_none_or(|r| resolves(r.object) && self.text_revision == Some(r))
        {
            return false;
        }
        match matching {
            ScopeMatch::ObjectRevision => revision.is_some(),
            ScopeMatch::TextRevision => text_revision.is_some(),
            _ => expected.matches(self.scope, matching),
        }
    }
}

/// Source ID is unique within the issuing provider incarnation. A provider-less
/// source is reserved for session lifecycle/health, not object observations.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct SourceRef {
    pub session: SessionId,
    pub provider: Option<ProviderInstanceId>,
    pub source: SourceId,
}

/// Local monotonic ticks in nanoseconds. Never globally order independent clocks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonoInstant {
    pub clock: ClockId,
    pub nanos: u64,
}
impl MonoInstant {
    pub fn at_or_after(self, earlier: Self) -> bool {
        self.clock == earlier.clock && self.nanos >= earlier.nanos
    }
    pub fn before(self, deadline: Self) -> bool {
        self.clock == deadline.clock && self.nanos < deadline.nanos
    }
}

impl Sequence {
    /// Converts the sink's checked offer counter, not a native object token.
    pub fn from_counter(value: u64) -> Option<Self> {
        NonZeroU64::new(value).map(Self)
    }
}
