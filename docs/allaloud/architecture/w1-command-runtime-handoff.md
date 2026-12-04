# W1-COMMAND — C1 shared runtime interface reference

Status: interface handoff for implementation, not permission to enable interception.
Owner: W1-ARBITRATION; integration owner: D0.
Source branch: openspec/semantic-runtime-admission-impl.
Reviewed starting revision: 16b37a930184b8a40fdb3baeb61368b8bc3699cc.
C0 integration base: cea495c8e0d42f07c09f27cb0b7d9a5c19b53589.

## 1. Ownership and interface stability

One runtime per host session; one engine and one event reducer. The C0
semantic_contract types are authoritative. The native foreground resolver
owns independent native identity, health, permission, sensitivity and
editability acquisition. The EventSink's LiveState owns published
foreground-group authority, generation, lease deadline, provider retirement
and registered source ordering. Events and command submitters cannot
establish authority. NativeOwner owns actual native dispatch on its
registered thread. The request ledger owns admission, reservations and
terminal outcome identity. The engine mutex owns legacy semantic state,
not foreground authority. W1-COMMAND owns physical key pairing, immutable
eligibility, command reservations and the command terminal ledger. W2-OUTPUT
owns output epochs, modality health, final output commit and callbacks.

The following public C1 signatures are frozen for this integration wave
(additive extensions allowed; coordinate incompatible revisions with D0):

| Surface | Contract |
| --- | --- |
| events::LiveContext, LiveLease, ProviderHealth, HEALTH_LEASE | Copyable structural context and lease; not a key-consumption permit. |
| EventSink::live_generation() -> Option<u64> | Ticket before independent native resolution; 0 before typed publication; None means unavailable/closed/contended, not a usable ticket. |
| publish_live_contexts(expected, &[LiveContext]) -> Result<u64, ErrorCode> | Publish independently resolved whole foreground group; same group renews deadline, changed group advances generation and compatibility epoch. |
| register_live_source(expected, SourceRef) -> Result<(), ErrorCode> | Registered producer, no resetting existing high-water mark. |
| live_lease(provider) -> Option<LiveLease> | Nonblocking snapshot; None means no authority. |
| LiveEnvelope::new(capture_generation, LiveMetadata, AccessibilityEvent) | Original ticket, rejects protected/unknown payload classification; never restamp late captures. |
| send_live(envelope, &ScopeState, Option<u64>) -> Admission | Independently resolved original anchor; document events require original compatibility epoch too. |
| LiveLifecycleNotice, LiveInvalidation; notify_live_lifecycle(notice); invalidate_live(reason) | Content-free independent terminal control; retirement may retain another healthy provider, see section 3. |
| pair_confirmed_foreground_reports(expected, first, second) | Trusted positive two-report proof, both original reports returned on construction failure; no asynchronous join. |
| native_broker() -> NativeBroker | Clone of the same session ledger and monotonic clock. |
| NativeBroker::register_owner(provider) -> Result<NativeOwner, ErrorCode> | Actual owner thread, not submitter impersonation; owner is !Send/!Sync. |
| NativeBroker::submit(expected_generation, RequestMeta, NativeOperation) | Original intent ticket; bounded structural admission, not execution. |
| NativeOwner::query(id, current, capability, invoke) | Owner validation and typed query completion; measured retained result bytes. |
| NativeOwner::action(id, operation, current, capability, authorization, invoke) | At most one native dispatch; independent effect evidence required. |
| NativeBroker::cancel, take_terminal, outstanding, reserved_bytes; RequestTerminal | Unique terminal drain; charges held through in-flight invocation and terminal consumption. |
| NativeOwner::pair_atomic_presentation; suppress_reader_console_echo | Explicit trusted owner attestation, no content-based inference. |
| ingress_bytes(); live_source_gaps(); suppressed_reader_console_echoes() | Structural measurements only. |

The original DocumentEpoch and send/send_scoped/send_typed are
compatibility surfaces, NOT authority or key-admission protocols.
ScreenReaderEngine::handle_scoped_accessibility_event is the C1
adapter entry into the existing engine, not a new semantic engine or a
public native dispatch permit. It is only valid after runtime entry
validation. The old handle_accessibility_event retains recorded semantics.

Internal LiveState, RequestRegistry, EventReceiver, reduction watermark
preflight, begin_reduction, fence_dispatch, fence_query_result and
fence_action_result are implementation details. Do not expose native
arbitrary closures under lifecycle locks. W1 must extend a narrow
command-commit interface rather than reusing an event/dispatch check as
a key-ownership guarantee.

## 2. Concrete migration examples

Examples use actual C0/C1 types. Native owner functions supplied by an
adapter must independently resolve objects and enforce pre-acquisition
budgets. These are migration patterns, not platform implementations.

### Publish a fresh foreground snapshot

    use okur_core::semantic_contract::*;
    use okur_runtime::events::{LiveContext, LiveLease, LiveEnvelope};
    use okur_runtime::EventSink;

    fn publish_resolved(
        sink: &EventSink,
        resolve: impl FnOnce() -> Result<Vec<LiveContext>, ErrorCode>,
    ) -> Result<u64, ErrorCode> {
        let ticket = sink.live_generation().ok_or(ErrorCode::Busy)?;
        // Native acquisition happens OUTSIDE all runtime locks.
        // Return whole independently resolved group, not a cached event echo.
        let group = resolve()?;
        sink.publish_live_contexts(ticket, &group)
    }

Register every producer against the returned generation before its first
capture. Renew a healthy unchanged group before the 250 ms lease expires.
An expired lease cannot be revived by a late heartbeat. If native focus
or protection is unknown, do not keep renewing the last ordinary group:
use content-free invalidation.

### Preserve the original capture and intent

    use okur_core::event::AccessibilityEvent;

    fn submit_capture(
        sink: &EventSink,
        original: LiveLease,
        original_document_epoch: u64,
        metadata: LiveMetadata,
        independently_resolved: ScopeState,
        event: AccessibilityEvent,
    ) -> Result<Admission, ErrorCode> {
        let envelope = LiveEnvelope::new(original.generation, metadata, event)?;
        Ok(sink.send_live(
            envelope, &independently_resolved, Some(original_document_epoch),
        ))
    }

Acquire original = sink.live_lease(provider) and
original_document_epoch = sink.document_epoch().current() BEFORE
native capture, not when an asynchronous result completes. Native
metadata has actual source identity, sequence, scoped target, revision,
clock and sensitivity; never copy a request's target as evidence of a
native result. For delayed A-to-B-to-A captures preserve original ticket
even if object tokens coincide after return. Admission::Accepted means
queued, not reduced or spoken. Admission::Coalesced refers to an original
mouse slot; Shed applies only to replaceable observations; Stale/Closed
cannot be retried with a new ticket for old content. FullFault means
disarm/recover. It is not permission to drop critical work and continue.

### Pre-admission eligibility is not a commit

    use okur_runtime::events::ProviderHealth;
    use std::time::Instant;

    fn candidate_lease(sink: &EventSink, provider: ProviderInstanceId)
        -> Option<LiveLease>
    {
        let lease = sink.live_lease(provider)?;
        (Instant::now() < lease.expires_at
            && lease.context.permission == Permission::Granted
            && lease.context.sensitivity == Sensitivity::Ordinary
            && lease.context.editable == Fact::Known(false)
            && lease.context.health == ProviderHealth::Healthy)
            .then_some(lease)
    }

This is a conservative *candidate for unmodified quick keys*, never a
key-disposition decision. Unknown editability is not false. Explicit
reader chords use their own policy and still require a valid active
lease. W1 publishes a bounded immutable eligibility snapshot off the
hook and additionally binds activation/input generation, foreground
identity, editable/IME/protected classification, reader mode,
binding/profile revision, selected-modality health and expiry. Hook
must not resolve AX/UIA/COM, block on the engine/ledger, allocate large
payloads, format output, or wait for channel capacity.

### Native broker submit and owner dispatch

    use okur_runtime::native_requests::{
        NativeBroker, NativeOperation, NativeOwner, RequestTerminal,
    };
    use std::time::Duration;

    fn reserve_role_read(
        broker: &NativeBroker,
        original: LiveLease,
        id: RequestId,
    ) -> Result<(), ErrorCode> {
        let meta = RequestMeta {
            id,                         // monotonically increasing per provider
            scope: original.context.resolved.scope,
            target: RequestTarget::Window,
            required_match: ScopeMatch::Focus,
            revision: None,
            text_revision: None,
            deadline: broker.deadline_after(Duration::from_millis(75))
                .ok_or(ErrorCode::Fault)?,
            budget: Budget { max_items: 1, max_bytes: 128, max_depth: 1 },
            cancellation: CancellationToken::new(),
            capability: Capability::Role,
        };
        broker.submit(original.generation, meta, NativeOperation::Query)
    }

    fn dispatch_read(
        owner: &NativeOwner,
        id: RequestId,
        independently_resolved: LiveContext,
        capability: CapabilityState,
        read: impl FnOnce(&DispatchPermit)
            -> (LiveContext, Usage, QueryResult<String>),
    ) -> Result<QueryResult<String>, ErrorCode> {
        owner.query(id, independently_resolved, capability, read)
    }

    fn drain_terminal(
        broker: &NativeBroker,
        provider: ProviderInstanceId,
        id: RequestId,
    ) -> Result<Option<RequestTerminal>, ErrorCode> {
        broker.take_terminal(provider, id)
    }

Obtain owner = broker.register_owner(provider)? on the actual native
worker, once, after healthy provider publication. Keep it on that thread
for the provider's lifetime. The broker is structural: W1/native worker
must arrange bounded delivery of the actual operation and target; the
broker does NOT spawn or queue native payload closures. A query owner
resolves actual target immediately before dispatch, validates actual
capability, invokes native read at most once using the permit, and
returns independently resolved post-state, actual Usage and typed facts.
Sealed MeasuredQueryFacts checks retained bytes; native acquisition
still owns item/depth/continuation and allocation bounds. Scope the
returned facts with the ORIGINAL ticket through final application.

For a native action use NativeOperation::Action (Focus/Activate/Select;
Select requires revision) or TextAction (Edit/Select requires text
revision), RequestMeta with required target/revision and consent where
applicable, then:

    fn dispatch_action(
        owner: &NativeOwner,
        id: RequestId,
        operation: NativeOperation,
        independently_resolved: LiveContext,
        capability: CapabilityState,
        authorization: ActionAuthorization,
        invoke: impl FnOnce(&ActionDispatch)
            -> (LiveContext, NativeReceipt, Option<EffectEvidence>),
    ) -> Result<RequestTerminal, ErrorCode> {
        owner.action(id, operation, independently_resolved,
                     capability, authorization, invoke)
    }

The action callback is invoked only after logical dispatch validation;
OS invocation itself is not atomic with stop. ReportedSuccess alone
does not establish an effect. Only independent target-specific
EffectEvidence proves a result. Non-idempotent action never retries;
unobserved/late/cancelled in-flight actions report OutcomeUnknown.
An independently verified same-object revision change can retire the
old generation for a single active provider without renewing health.
Multi-provider changes need independent whole-group resolution.

Take the structural terminal exactly once through one coordinator.
The owner's return and take_terminal refer to the same outcome; do not
publish two command completions. Pending/already-consumed-but-running
returns None; an already removed ID is Stale. Busy is a nonblocking
contention outcome, not a new operation or permission to spin in a
native hook. Poll/drain outside hook; never recycle request IDs.

## 3. Activation, disarm and resource accounting

C1 starts with no typed authority (generation zero). Publication alone
does not arm keyboard interception. Current C1 invalidation is terminal:
protected/unknown focus, denied permission, emergency stop, critical
failure, expired health, irreconcilable revision and last provider loss
close authority and request fail-open host shutdown. Provider retirement
with a separately healthy foreground provider keeps the latter's
original lease deadline, except overlapping in-flight mutation faults
the session. A source lifecycle notice requires the registered producer
and strictly increasing sequence. For independently detected unsafe
state without a registered source use invalidate_live directly. Never
send protected content merely to communicate invalidation. Native
owner drop retires its incarnation before waiting for the structural
ledger. Old provider identities cannot be re-registered. New host
session requires fresh session/incarnation identities, not reopening
a closed EventSink. Shutdown is idempotent and cancels outstanding
structural entries. No claim of forcible OS-call interruption.

Current bounds:

* 8 active providers, 64 known provider identities, 256 sources, 64
  registered request-owner lanes per session; monotonic IDs, finite
  tombstones for retired identities, no unbounded correlation cache.
* Observation ingress 256 slots / 4 MiB conservatively charged
  retained allocation; nested accounting depth 128. Reservation drops
  when dequeued/dropped; paired payload uses one slot with both
  charges. Mouse tail has one weak charged cell; critical overflow
  faults; no displacement of critical FIFO observations.
* 16 outstanding request entries/provider, 4 MiB reserved/provider,
  32 MiB aggregate reserved/session including inline entry overhead.
  Request budget maximum 8192 items, 4 MiB, depth 128 (aggregate
  reservation includes entry overhead, so full 4 MiB payload will not
  fit alone). Running or unconsumed terminal remains charged. An
  overdue native invocation faults/quarantines, does not release its
  running charge early or spawn a replacement. Poisoned ledger faults.
* Existing page builds: four combined queued/running/results permits,
  count bounded, not aggregate memory bound; typed installation stamps
  original generation and epoch. Provider pre-ingress allocations,
  downstream engine caches/history, caller-owned returned results,
  native handles and actual RSS are not covered by ingress charges.

## 4. W1-COMMAND extensions (not implemented by C1)

The W1 architecture contract is normative: fixed 64 entries / 64 KiB
command lane, independent from observation ingress. Keep one engine
reducer; fairness at most eight commands before observation poll;
independent lifecycle/stop always first. Command reservation must be
nonblocking and invisible until commit. Each accepted physical down
owns its pairing and exactly one structural terminal (completed,
cancelled stale/stop, failed or outcome unknown); preserve repeat/up
ownership even when mode/health changes. Use fixed bounded native
per-key/device ownership ledger. A rejected or unreserved command
passes and cannot execute. Explicit local reader modifier ownership
is allowed only while armed and pairing guaranteed.

Required NEW command commit primitive: under a short bounded
lifecycle/activation fence, recheck original snapshot lease, current
native input epoch and fast foreground identity where proven,
emergency/permission/output health, binding/profile revisions and
reservation. Atomically publish reserved command and owned-down
decision, sharing the same linearization point. If invalidation wins
first, abort reservation and pass; if command commit wins, consume that
down, drain paired events and cancel stale command before effects.
Do not publish a command then return Pass after a later health check.
Do not use begin_reduction, live_lease or NativeBroker::submit as a
substitute for this protocol. No native calls, speech, UI, engine lock
or blocking wait under the commit fence. Check original ticket again
at reducer entry and just before native broker dispatch. A snapshot's
expiry is not extended by restamping an old intent.

Extend (do not silently redefine) C1 terminal invalidation into
controlled activation/disarm/rearm with independent emergency bypass,
owned-key pair draining and proof of fresh healthy resynchronization.
Unknown/no usable output must pass ordinary keys; recovery/unmute/
emergency remain available per architecture. Native physical pairing
loss and safe teardown require real testing. Do not declare the
legacy 150 ms engine wait/busy-key consume behavior compliant.

## 5. Lifecycle overlap, W2 and legacy compatibility

C1 reduction gate linearizes *logical entry* after engine acquisition
against lifecycle state. It intentionally does not hold a lifecycle
lock while the legacy engine mutates, calls native ports or submits
speech. A changed foreground/revision or provider retirement during
an active typed reduction retires/quarantines that session. An
unchanged heartbeat is allowed. Protected/stop independently mark
authority closed. A legacy reducer already entered can still mutate
the retired engine and submit output; no rollback, no atomic OS effect
guarantee, and no reuse of that engine after conflict. This conservative
policy may stop the reader on rapid real foreground changes; W1/D0
must qualify availability and only adopt a less conservative approach
with staged/resynchronizable reducer state and safe input disarm.

Typed builds preserve generation and document epoch through installation.
Typed idle work is eligible only after a same-generation completed typed
reduction. Untagged legacy speech marks are discarded after typed
authority activation; W2 must supply real tagged marks. Legacy
unscoped event/key/mark paths, direct ApplicationActions effects,
engine pending state and speech output remain compatibility limitations.
Do not enable a mixed typed-observation + legacy-key host as a safe
replacement reader. Existing historical echo heuristics remain on
legacy reducer entry. Scoped independent notifications bypass legacy
typed-text/atomic-focus inference; explicit state-only paired region
and notification history/rules still execute. Legacy page/live region
caches and provider-specific region identifiers require native
qualification, not a claim of universal provenance.

W2 hard requirement: carry original source scope/generation, session,
output epoch, utterance ID, priority, immutable settings/voice/route
revision through every queued speech/Braille/mark operation, including
legacy-origin pending output. Atomic final admission must reject stale
scope/output epoch BEFORE publication; stop advances output epoch on
independent control path before any queue. Revalidate at actual native
dispatch boundary and reject late callbacks/marks. Do not let a
pre-reduction check or an engine return value stand in for final output
commit. Direct legacy SpeechOutput::speak/stop, rule sounds, marks,
backend callbacks and acoustic cancellation need W2 migration and
physical tests; the barrier regression intentionally demonstrates
legacy speech submission even after C1 disarm. W2 must preserve
per-modality health and report submitted/native-started/idle/acoustically
observed as distinct facts. No claim of silence after emergency before
that qualification.

Recommendation: W1-COMMAND can implement against these frozen surfaces
now. Do not arm interception, merge into main or declare production
acceptance until D0 integrates W1 and W2, final CI is green and native
physical input/output/provenance/recovery gates pass.

## Additive W1 scalar query integration (experimental)

The shared broker now has an owner-only pending-command view and an
exclusive typed result path for the native-mode Say Current Focus
role/name slice. These are real bounded interfaces, not permission to
enable shared interception.

- `PendingCommandRequest` exposes command ID, static semantic command,
  original generation, request metadata, operation, and `typed_query`.
  A typed query is handled through `NativeOwner::query_command`, never
  the generic `query` method. The native owner still independently
  resolves the original object/revision immediately before invocation.
  The compiled Rustdoc example on `query_command` describes the
  common owner-loop pattern. Call on the registered actual owner thread;
  do not impersonate that thread or run provider work in the input hook.
- `CommandQueryFacts::{Role, Name}` wraps a C0 `ProviderFact`.
  Use the actual registered source and actual provider kind; a
  `Fact::Unknown`, `Absent`, `Denied`, or `Unsupported` is not a
  fabricated value. Only ordinary sensitivity is eligible, protected
  payloads are rejected, and scalar reads cannot use paging. Actual
  acquisition must enforce a one-item, 4 KiB, depth-one budget before
  acquiring or allocating provider data. The broker also checks retained
  allocation size, source registration, request capability, revision,
  scope, usage, cancellation, and deadline before publication.
- The reducer transfers an admitted native-mode Say Current Focus work
  token into `CommandWork::begin_focus_read`. `FocusRead::poll` advances
  one original-target role request followed by one original-target name
  request, sharing one deadline (at most 75 ms) and original activation.
  The provider-local request IDs are allocated atomically in the C1 ledger;
  existing explicit IDs share that high-water mark. No new result queue.
  The first result remains charged until the second is available and
  both borrowed facts are consumed inside the C1 reduction guard.
  A pending result does not complete a command. Busy submission may
  require bounded scheduler retry; no native-terminal failure is retried.
- The final consumer is an existing reducer integration point, not an
  output port. Do not call legacy native actions or publish speech
  directly from the native owner, or use the consumer to bypass W2's
  original output/scope ticket. A scalar role/name read is not the full
  inherited Say Current Focus behavior: state, value, hints and
  application-specific context remain unqualified.
- Windows UIA/IA2/MSAA must supply provider-qualified role and name from
  the actual owner, preserving the existing source identity distinctions.
  macOS AX must use its independently resolved AX object, revision and
  permission; Linux AT-SPI must use the original bus/object incarnation.
  No use of legacy AOM/replay node IDs as C0 native object identity.
  Unsupported or unknown provider capability must not trigger a substitute
  native action or automatic fallback to a less restrictive provider.
- These additions do not enable live shared host execution on any OS.
  Native-loop signaling, native action planning, full semantic routing,
  W2 output commit, and physical hook/recovery qualification remain open.
  The old detached fixture route is still the only host-enabled shared
  admission mode.

## W1-COMMAND implementation supplement

The preceding C1 contract remains authoritative. The shared command
implementation builds on D0 baseline b73de64a265558817ffd4e8a1d5b21a3463df117.
The prior C1-only descriptions above are not the final command implementation.

- The host owns exactly one CommandAdmission and CommandReducer; the hook
  receives the exclusive InputOwner through KeyboardHook::start_shared.
  CommandAdmission::new alone is passive. Adapters must select
  SharedHookMode explicitly; Passive never captures ordinary input.
  DetachedFixture is a headless qualification route, not live browse
  authorization. TypedFocus requires run_with_shared_focus_output, an actual
  W2 port, independently attested NativeControl context, a current
  reducer-generation watermark and a registered owner-loop waker.
  The existing host refuses contradictory mode/port combinations.
- Begin preparation before independent foreground acquisition. Publish
  Eligibility with its original LiveLease, observed_at, native witness,
  document epoch, mode, composition, selected output availability, capability
  attestations and expiry. The preparation captures profile/binding/output
  revisions. Renew only the identical unexpired context; otherwise disarm
  and prepare afresh. Unknown context, permission, editability or output is
  not positive authority. NativeWitness::input_epoch advances on relevant
  foreground, composition, secure-input, permission and layout transitions.
  Do not derive this witness merely from delayed accessibility events.
- InputOwner::offer is the sole shared disposition/commit boundary; no native
  call, engine lock, waiting, dynamic key-label formatting or channel send
  in the callback. InputDecision::key_action translates the result without
  changing its authority. Existing owned releases survive ordinary
  disarm; report actual loss of suppression/pairing and stop instead of
  synthesizing missing input. take_modifier_release supplies classification
  only, not permission to reinject. Unknown/injected/reserved input is native.
- One-shot pass-through drains existing held pairs first, then passes one
  complete chord. Sleep is reversible but rearm requires fresh preparation.
  EmergencyControl::stop uses the independent host exit path even when
  ordinary lanes are full; physical removal is the adapter's responsibility.
- NativeOwner::register_command_waker installs an actual nonblocking
  owner-loop signal. Discover pending entries with pending_command_request,
  resolve original object/revision independently immediately before
  dispatch, then query_command for role/name or action for the explicit
  Activate route. IDs are allocated within C1's existing provider lane,
  not another queue. The same host reducer drives both routes serially.
  Role/name output is only the scalar subset of Say Current Focus;
  explicit activation requires its own capability and binding. No live
  browse route, arbitrary action closure, or ordinary Enter/Space capture.
  Unsupported routes pass before commit; partial execution cannot claim
  full legacy functionality. No action retry on unknown effect.
- SharedFocusOutput and CommandOutputOrigin are W2 seams, not an actual
  synthesizer. Use publish_output_state on modality change; increasing epoch
  invalidates old origin. W2 must fence final output and tag callbacks.
- TerminalObserver is optional, structural and invoked on terminal
  consumption outside the command ledger lock. Keep observer bounded and
  avoid a strong reference cycle with CommandAdmission. For the existing
  Windows lab use LabCommandEvidence::normalize with actual independently
  correlated fixture journal IDs and source; never invent native effects.
- Compile-check the illustrative platform patterns:
  cargo check --locked -p okur-runtime --example shared_command_adapter.
  This example does not provide a real OS hook or acquire native authority.

Separate migration instructions:
[Windows](w1-command-handoff-windows.md),
[macOS](w1-command-handoff-macos.md),
[Linux](w1-command-handoff-linux.md),
[W2 output](w1-command-handoff-w2-output.md).
The host routes, C1 fences, disposition, terminal inventory and original
scope are shared contracts; native acquisition, owner scheduling,
suppression, input identity, permission and physical recovery are
platform-specific. D0 must approve incompatible changes.
