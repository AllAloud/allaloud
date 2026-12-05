# W1-COMMAND — current shared command/runtime contract

D0 canonical ownership clarification: see [native-parallel-baseline.md](native-parallel-baseline.md). Historical W2-TEXT means W3-TEXT and W2-DOCUMENT means W3-WEB; these are not additional packages. Exact production and generated evidence remain unchanged.

Integration owner: D0. This document supersedes all earlier C1-only and
W1 pilot handoff descriptions (available in git history). The initial
chief-accepted W1 foundation is 207f831588f2a0cc7900f6dc190cfc6b1ba6a16a.
The present branch is the routing-preparation follow-up. Freeze the
interfaces below for the next integration wave; coordinate incompatible
changes with D0. This is not a grant of native interception or release approval.

## 1. Ownership and frozen C1 interfaces

One host session, one existing semantic engine, one reducer, one bounded
command ledger and one C1 native request registry. C0 semantic_contract
types define identity, scope, revision, budget, fact and effect evidence.
The native foreground resolver establishes independent native identity,
health, permission, sensitivity, editability, composition and layout.
C1 owns foreground group, generation, lease, provider/source ordering and
native request lifecycle. The actual native owner alone invokes providers.
W1 owns admission, pairing, original command intent and terminal identity.
W2 owns selected modality availability, output epoch, final output commit,
progress and actual native cancellation. The engine mutex does not confer
native authority. Never introduce a second command reducer or a
platform-specific semantic command dispatcher.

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

Legacy DocumentEpoch and send/send_scoped/send_typed remain compatibility
surfaces, not command permits. The engine's scoped event entry is valid
only after runtime validation. All C1 interfaces above retain their
signatures; ordinary changed foreground publication by a migrated native
owner uses the additional resynchronization protocol in section 5.
The old publication interface retains its conservative lifecycle fault policy.
No native provider calls or arbitrary external closures under lifecycle locks.

## 2. Frozen W1 surfaces and actual execution

- Command::migration_plan() returns CommandClass, SharedRoute and dependency.
  Command::output_policy_intent() returns the typed W2 intent where applicable.
  migration_commands() enumerates the 185 command families as 287 concrete
  entries (finite parameters and representative dynamic families).
  registered_static_command resolves the finite registry; static_command_for
  preserves the inherited binding behavior. The inventory is not a permission.
- CommandProfile::{preset, preview_binding} describe logical mappings. Use the actual profile APIs and
  CommandAdmission::replace_profile for replacement; a binding alone never
  grants execution. The five-profile resolution export is
  [command-migration-inventory.json](command-migration-inventory.json).
  Regenerate with cargo run --locked -p okur-runtime --example
  command_migration_inventory. The desktop/laptop inherited tables remain
  distinct from the three 68-ID candidate maps (not competitor parity).
- The host creates one CommandAdmission and reducer. InputOwner is exclusive,
  transferred by KeyboardHook::start_shared. CommandAdmission::new is passive.
  Explicit SharedHookMode and host port validation are mandatory:
  - Passive: no interception; native acquisition and input evidence only.
  - DetachedFixture: synthetic document engine with no legacy native action
    port. 148 document, three mode, four supplied-clock status entries.
    Current original C1/document authority and reducer readiness required.
    Ordinary browse requires proven noneditable document and browse enabled;
    explicit mode controls remain accessible when quick keys/virtual cursor
    are off. A clock route requires a configured clock. Uses the existing
    engine, not an alternate document implementation.
  - TypedFocus: only partial SayCurrentFocus (role/name), explicit independently
    attested Activate and local PassKeyThrough. Requires
    run_with_shared_focus_output, actual W2 port, NativeControl context,
    matching reducer generation and registered owner-loop waker. Not full
    legacy focus reporting or live document navigation. Ordinary Enter/Space
    remain native; explicit activation requires its own binding and capability.
  - Legacy: separately selectable rollback only. Never mix typed interception
    with legacy synchronous key execution. A legacy busy wait/swallow is not
    compliant shared admission.
- begin_prepare before independent acquisition; publish(ticket, Eligibility)
  with original LiveLease, observed_at, native witness, document epoch, reader
  mode, composition, output availability, capability attestations and expiry.
  Bind activation, profile/binding revision, output and resync epochs. Renew
  only identical, unexpired context; otherwise disarm and prepare afresh.
  ready_for_generation and activation_state are informational, not permits.
- InputOwner::offer is the sole physical disposition/commit boundary.
  InputDecision::key_action translates the result. Preserve owned releases
  across invalidation. suppression_failed/mark_suppression_lost report actual
  native failure; never invent missing input. take_modifier_release classifies
  local modifier release only. Unknown, reserved and injected input pass.
  One-shot bypass is a complete physical gesture after held pairs drain.
  Sleep requires fresh preparation after resume; emergency stop is independent.
- NativeOwner::{register_command_waker, pending_command_request, query_command}
  and existing action interface form the owner-loop protocol. The waker only
  signals the actual native owner. PendingCommandRequest retains command ID,
  command, original generation, request metadata, operation and typed_query.
  Request IDs share C1's per-provider high-water mark. No additional queue.
- CommandQueryFacts::{Role, Name} carry actual registered source and provider
  kind, ordinary sensitivity, revision, measured retained allocation; unknown,
  absent, denied and unsupported are not fabricated values. The bounded
  FocusRead coordinator issues role then name under one original scope and
  deadline (at most 75 ms); each scalar acquisition is one item, 4 KiB,
  depth one. Both reservations remain charged through borrowed reducer
  consumption. Busy may permit bounded scheduler retry; terminal failure
  does not. An action uses independent observed target-specific EffectEvidence;
  a receipt alone proves nothing. Never retry or retarget an unknown effect.
- SharedFocusOutput and CommandOutputOrigin are W2 seams, not a synthesizer
  or final output commit. publish_output_state advances selected output epoch.
  W2 must enforce origin fences through actual native output and callbacks.
  Command::output_policy_intent supplies the semantic operation selector for
  nine W2 policy commands; these routes remain disabled pending W2.
- CommandAdmission::accounting gives cumulative exact committed/drained and
  ready/running/terminal counts; balanced() checks their conservation.
  TerminalObserver is optional, bounded and nonblocking, called outside
  ledger lock on unique terminal consumption. LabCommandEvidence::normalize
  uses independently correlated native fixture journal IDs, never invented
  native effects. DispatchProgress is structural logical dispatch state,
  not physical effect. The shutdown unresolved snapshot is not a terminal.

## 3. Routing and dependency boundaries

The inventory classifies every inherited command, including dynamic
commands without static bindings. It distinguishes the three gated
pilot routes, 155 detached routes and 129 deferred entries. Detached
execution is not live qualification; some commands legitimately return
no output/movement at a boundary. Commands still using legacy execution
must not be intercepted in shared mode.

| Work | Exact dependency |
| --- | --- |
| Document/text traversal, headings, links, landmarks, tables, selections and detached review | Existing engine route compiled and exercised on detached documents. Live requires W2-DOCUMENT original identity/revision and document readiness; W2-TEXT native text range/revision where appropriate; W2 origin-fenced output. |
| Object/review/native focus traversal, complete focus report | Typed current object/relations/state/value/action capability and original native object/revision; W2 final output. Scalar role/name only now. |
| Focus routing, native editing and text selection | Typed action plan, original target/revision/text revision, effect evidence; no legacy native port fallback. |
| Reader mode/status | Detached toggles and supplied clock now; real mode feedback and lifecycle require W2. Geometry/status queries need qualified native context. |
| Help, configuration, layers and dialogs | Shared accessible UI, profile/config lifecycle, origin-fenced feedback; binding preview alone not executable help. |
| Speech controls, continuous reading, punctuation, voice and echo | Typed OutputPolicyIntent; actual W2 admission, interruption, progress and final commit. |
| Clipboard, OCR, math viewer, pointer, window/tray, platform help | Dedicated trusted capability, privacy/consent, accessible UI or native integration as listed per command. |

The platform agents must translate native facts and effects, not copy the
semantic engine, execute commands in hooks or promote a deferred route.

## 4. Capture, ownership and final output prerequisites

Obtain live_generation and document epoch before independent capture.
Register each source before publishing observations. LiveEnvelope contains
actual original source, sequence, scope, target/revision, clock and
sensitivity. Never restamp a late capture with new generation. Accepted
means queued, not reduced/spoken; stale cannot retry using a new ticket.
Critical overflow faults. Native acquisition enforces budgets before
allocating; broker validates measured retained size. No native AOM/replay
node ID masquerading as C0 object identity. Do not acquire protected text.

Callback must never call native providers, wait for engine/ledger, perform
speech/UI or allocate diagnostic payload. Native physical identity, down/
repeat/up, trustworthy injected/reserved flags, secure/IME/layout evidence
and actual suppression/removal remain platform obligations. Advance
NativeWitness input epoch on relevant transition before delayed accessibility
events. Unknown editability is not false. Native shortcut protection is
mandatory, including application edit shortcuts, AltGr and system/reader
conflicts. Candidate bindings require separate hardware qualification.
W2 must fence all output at final admission and native dispatch, not just
scalar focus. Tag callbacks/marks with original session/scope/command/
utterance/epoch/settings/route; reject late callbacks. Legacy speech,
sounds, untagged callbacks and pending output are not a compliant W2 port.
Do not enable a mixed legacy/typed production configuration.

## 5. Ordinary resynchronization versus terminal recovery

The one foreground resolver disarms immediately on observed transition,
pauses old native capture and invalidates old W2 output. Acquire a fresh
complete ordinary context group against the original generation, then
CommandAdmission::resynchronize_foreground(expected, group). Under the C1
write fence it publishes only when no old reducer is active. Busy means
remain disarmed, no new capture or old heartbeat, reacquire and retry on
the actual owner loop (bounded by health/deadline). No busy spin in hook.
A newer resync ticket prevents an older attempt from clearing the gate.
On success register appropriate sources, obtain matching fresh lease and
reducer readiness, prepare and publish with fresh input witness and W2
epoch. Initial publication and unchanged healthy heartbeat renewal use
publish_live_contexts; do not renew expired authority or pretend a changed
foreground is an identical heartbeat. A-B-A requires new independent
identity/revision/generation, never old captured facts.

Protected/unknown sensitivity, denied permission, critical loss, expired
health, lost physical pairing, irreconcilable conflict, emergency or last
provider loss remains terminal as applicable. A healthy surviving provider
may retain its existing deadline on qualified retirement. Existing C1
legacy overlapping mutation still quarantines the session; cooperative
resync does not roll back in-flight legacy output. A retired EventSink,
old owner, preparation or original command cannot be resurrected.
Independent stop/removal, physical pairing evidence, bounded old-owner
retirement and actual W2 cancellation must precede a fresh host/runtime
with new SessionId and provider/source incarnations. Prefer process
replacement for an irrecoverably blocked native owner/engine, supervised
externally; do not start a second live hook while old ownership is uncertain.
Keep incumbent reader available; if recovery cannot be independently
verified remain passive. No automatic action retry across sessions.

## 6. Atomicity, shutdown and bounds

See [atomicity and recovery audit](w1-command-atomicity-and-recovery.md).
The command lane is at most 64 entries / 64 KiB, independent of ingress,
with at most eight commands per reducer turn before observation poll.
C1 bounds: 8 active providers, 64 known provider identities, 256 sources,
64 owner lanes; observation ingress 256 slots / 4 MiB charged retained
allocation, nested depth 128. Requests: 16 entries/provider, 4 MiB reserved
per provider, 32 MiB total including inline overhead, request maximum 8192
items, 4 MiB, depth 128. Running and unconsumed terminals retain charges;
overdue native invocation quarantines, not early frees. Four combined
page-build queued/running/result permits, count only. These are not total
process RSS bounds; native allocations, engine caches, external consumers
and output budget need separate measurement.

## 7. Integration and rollback

Compile-checked example: crates/okur-runtime/examples/shared_command_adapter.rs.
Separate handoffs: [Windows](w1-command-handoff-windows.md),
[macOS](w1-command-handoff-macos.md), [Linux](w1-command-handoff-linux.md),
[W2 output](w1-command-handoff-w2-output.md).
All use this contract; no superseded C1-only route descriptions apply.
D0 must review the exact production SHA, standard/extended CI, independent
platform and output gates before promotion. Until then use Passive or
detached qualification; rollback to separately qualified previous path
or passive with confirmed removal of old interception. No main merge or
automatic production activation.
