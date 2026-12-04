# W1-COMMAND implementation progress — 2026-12-04

**Intermediate checkpoint, not acceptance.** Base:
b73de64a265558817ffd4e8a1d5b21a3463df117 on integration/reconcile-reader-runtime.
This branch does not authorize live native interception, does not replace any
platform hook, and does not close LAB-P01 through LAB-P05. Do not archive this
change or promote it to the integration branch solely on this evidence.

## Implemented slice

- Inherited static semantic command identity and allocation-free binding
  lookup; immutable bounded JAWS desktop/laptop profile and validated overrides.
- One lane per EventSink, registered by weak handle. Sixty-four inline slots;
  reservations, ready/running/terminal records all share that allocation.
  Aborted reservation returns capacity, committed ID is never reused. The
  terminal drain is unique. Actual charged allocation 31,240 bytes on tested
  Linux x64; capped at 64 KiB by construction. Separate fixed 256 physical
  key ledger includes application-owned and reader-owned sequences. No native
  text or dynamic payload retained in command lane. Profile allocation,
  physical ledger, and C1 native request budgets are separate bounded resources.
- Immutable eligibility, independent native observation time/input epoch,
  original C1 lease/scope/revisions, activation and profile/binding revisions,
  composition and output eligibility. New activation requires increasing input
  epoch. Renewals cannot revive an expired lease.
- Commit linearization: while holding exclusive pair slot and nonblocking
  admission-state try-lock, reserve invisible command slot; activation read
  and subsequent monotonic C1/document/closure checks establish original
  authority at that read. C1 revocation watermark advances before changing
  authority. No fallible operation between successful validation and pair plus
  command publication. Invalidation after that point cancels execution, not
  the already owed pair. The callback does not acquire engine or C1 locks.
- Emergency stop sets irreversible session flag without queue/engine/provider
  or speech locks. Ordinary disarm is reversible with fresh preparation.
  Physical uncertainty stops this session. No synthetic reinjection.
- Bounded C1 request linkage for a running command: original generation and
  scope, activation checked at submit, owner dispatch and result boundaries.
  One linked request per command; native broker terminal drained once. An
  abandoned native coordinator cancels and faults rather than fabricating
  effect or releasing native in-flight accounting. Multi-request semantic
  workflows and production routing of inherited action ports remain open.
- Hook transfer seam, restricted fixture-only existing-engine command
  execution, eight-command batches followed by an ordinary observation poll,
  2-ms idle poll in fixture mode. No additional reducer or command worker.
  Existing live hook route remains the legacy route pending further migration.
  It still has the old 150-ms engine wait and legacy busy-key behavior;
  not compliant with final W1 acceptance. Do not enable live shared mode
  while legacy native action/output routing is unqualified.

## Portable evidence (Linux x64, optimized test profile)

- Runtime library: 128 passed, 0 failed, 2 ignored (one existing opt-in C1
  soak, one new opt-in command soak).
- 100,000 actual admission initial-down offers, 83,000 accepted, 17,000
  passed, exactly 83,000 drained terminals, peak 64 slots. Every observed
  synthetic release matched its down disposition. Sample timing including
  eligibility, resolution, reservation and commitment: p50 1.062 us,
  p95 1.447 us, p99 1.803 us, max 6362.847 us. This is an uncontrolled shared
  portable measurement, not native callback timing or a guaranteed latency.
  No independent queue-to-semantic/physical recovery latency qualification.
- Deterministic probes before and after commit, C1 generation change during
  reservation, passed/owned pairing, saturation, disarm with contended lane,
  stale rearm, injected release, h123 shortcut passthrough, protected canary,
  unknown editability, composition, abandoned native dispatch, broker
  query cancellation and terminal identity, 100 ordinary focus transitions
  with fresh rearm and zero session retirements in the idle synthetic case,
  eight-command reducer batch bound. Not a full native or mixed-ingress soak.
- Strict local Clippy of okur-core and okur-runtime passed before final
  additional tests; rerun on final tree. Formatting, 29 OpenSpec items,
  architecture reconciliation validator and 33 Windows Python laboratory
  tests passed. Lab tests check evidence tooling, not live Windows effects.
- New optional CI command_soak input runs 2 million initial-down offers.
  Existing C1 soak remains unchanged. Historical corpus/baselines untouched;
  exact full replay parity and hosted cross-platform qualification pending.

## Acceptance trace

AC-AA-KEY-02, AC-AA-KEY-CTX and AC-AA-ADDR have partial Q1 evidence from
the tests named above; AC-AA-KEY-01 and AC-AA-KEY-PROFILE have partial
profile infrastructure only. AC-AA-KEY-03 has conservative composition
passthrough evidence, not actual layout/IME text. AC-AA-KEY-05 has
independent logical disarm, not physical recovery, bypass/sleep, or
incumbent reader coexistence. AC-AA-KEY-04 not implemented. All Q2,
source-specific native obligations and original acceptance tasks remain
open; no unsupported capability is counted as passed.

## Native migration contracts (provisional, for independent review)

Use the same session EventSink and obtain its registered CommandAdmission.
Before native acquisition call begin_prepare, independently resolve actual
foreground and publish the C1 group with original generation; then obtain
the lease and current document epoch, construct Eligibility with genuine
observation time and increasing native epoch, and publish. Do not derive
input authority by echoing an old accessibility event. Renew a current
unchanged snapshot before expiry; changed context requires disarm and
fresh preparation. Disarm before passing a known context-changing gesture;
otherwise uncertainty is fail-open. On closure, use a fresh host/session
and provider incarnation, never reset an old ticket.

Transfer exactly one InputOwner via KeyboardHook::start_shared; never call
the legacy engine callback in the same mode. Physical identity must be
independent of layout; logical key is only a transient mapping. For each
actual observed event, call InputOwner::offer once; apply its exact Pass,
ConsumeLocal or ConsumeCommand result. Once committed, never override
Consume with Pass due to a later state check. Repeats and matching up retain
down ownership even while disarmed, if suppression remains available.
Call mark_suppression_lost when event delivery/pairing is no longer
provable. Use an independently delivered emergency gesture/control before
ordinary resolution, with OS-reserved chords passed through. Emergency
stop never waits for a command slot. Do not infer physical restoration
from the shared atomic flag.

Use CommandWork::submit_native only for the actual current command,
original scope/target/revision, owner-allocated monotonic RequestId,
bounded budget, and appropriate operation. Deliver operation through the
registered NativeOwner. Do not claim effects from a handler bool. Retain
work until poll_native consumes the broker terminal. No retry of unknown
non-idempotent effects. The production executor still needs to route
inherited semantic actions to this bridge, including multi-step commands.

### W1-WINDOWS

Map LL hook scan/extended/side identity, injected provenance, modifier
hold/toggle, IME/AltGr/layout and independent foreground/secure desktop
evidence. Never perform COM/UIA/IA2 acquisition in the hook. Handle
Ctrl+L/Ctrl+T/Alt+D, direct focus and pointer-induced focus change before
using stale document authority. Preserve external stop and native hook
failure detection. Test independent fixture h123 text, same-pair effects,
recovery and protected canaries on Chrome and Edge x64 and ARM64.
Use tests/windows/migration_evidence.py's existing normalized export;
terminal IDs, scope and revision, provider/source and actual fixture event
IDs must come from real independent observations. Do not synthesize
fixture IDs from command IDs or timestamps; never log private input.
The normalized exporter and native journal correlation are still open.

### W1-MAC

Migrate the isolated pilot rather than introducing another queue. Map
CGEvent physical identity/flags, actual tap availability, permission,
secure input, layout/IME and independent AX scope tickets; preserve
VoiceOver and actual OS emergency recovery. Tap disabled, missing pairing
or secure-input uncertainty disarms before any further ownership. Do not
merge the pilot as-is or invoke legacy callbacks asynchronously as a
substitute for admission. Qualify native event tap behavior and fallback
on actual hardware. Preserve the pilot's native AX and speech advances.

### W1-LINUX

Use X11 physical keycode and side/device identity when independently
available, mapping logical layout separately. AT-SPI owner resolves
actual focus and editable/composition state; X11 grabs and suppression
must match returned ownership. Wayland interception is capability-gated;
unsupported means passive or limited, not global input support. On
compositor or grab loss stop new ownership and expose pairing uncertainty.
Qualify X11 native application text and independent recovery, and document
actual compositor capability separately.

### W2-OUTPUT

OutputAvailability is only a conservative eligibility seam; it is not a
modality lease implementation. Provide independently maintained selected
modality health, output epoch, original command/session/scope identity,
final publication fencing, tagged completion/progress, independent stop,
deliberate mute and explicit recovery without swallowing ordinary input.
Speech submission/history does not establish acoustic onset. Future
Braille devices require frame/device-scoped command authority; no native
transport or translation included here. No competing output scheduler.

## Remaining W1 gates

Production host route and all inherited action/query/command semantics,
full JAWS/NVDA/Mac profiles, input help and bypass/sleep, actual modifier
standalone/toggle handling, engine-mode readiness and full recovery,
Windows evidence exporter, extended concurrent and mixed observation tests,
stage timing and allocation measurements, exact historical parity and
hosted CI. Native adapter qualification and W2 output qualification remain
separate. The fixture gate is an intentional safety decision, not final
approval; D0 must review these interfaces before native owners depend on
them. Preserve legacy replay and existing source/corpus integrity.

## Follow-up: witness, reducer and query-terminal hardening

- Every independently witnessed input event (including repeats, injected
  events and releases) checks native context against the current activation.
  After an initial successful match the input owner caches the immutable
  witness for that token; mismatches revoke the exact token even while the
  admission lock is held. A first witness that cannot be verified during
  contention conservatively disarms; this may require an additional rearm
  during contention, rather than accepting stale context. Unknown origin or
  system classification disarms. Physical code zero is valid (macOS ANSI A);
  native owners must explicitly attest identity or report uncertainty.
- Activation reporting checks current C1 authority and conservatively reports
  disarmed on contention; it is an observation, not an OS suppression
  acknowledgement. Same-context renewed eligibility may be used by a new
  repeat intent without modifying the original command or rebinding the
  physical sequence. No repeat can cross activation/profile/scope changes.
- Exactly one non-cloneable CommandReducer can be claimed by the runtime.
  Dequeue is no longer public on the shared admission handle. The host
  transfers the reducer into its existing event task. Fixture readiness now
  requires matching completed document reduction, current epoch and actual
  virtual-buffer/non-forms mode, rather than document build generation alone.
- C1 command-linked request terminals are exclusively drained by the matching
  CommandWork command ID, not by ordinary broker terminal consumers.
  QueryComplete/QueryPartial is not semantic completion: the command stays
  charged until the reducer processes current facts and explicitly finishes;
  stale authority before completion yields CancelledStale/CancelledStop.
  Observed action and error terminals still settle through C1. Finished work
  and work that already drained a successful query cannot submit a second
  request. The caller still needs a guarded semantic transaction for query
  application. The manual native-dispatch marker is test-only.
- Latest Linux x64 verification: 133 runtime tests passed, 2 opt-in ignored;
  separately the extended 2,000,000-offer test passed in 6.38 s, each
  100,000-offer batch preserving 83,000 committed and drained terminals
  and 17,000 passes. Strict core/runtime Clippy, formatting and 29/29
  strict OpenSpec items passed. No native hardware latency or effect claims.
- These fixes do not qualify the production host route. Existing live hooks
  still use legacy handling; native action routing, output fences, full
  profiles, independent laboratory and physical recovery qualification
  remain open. No acceptance tasks are closed by this checkpoint.

### Windows source-gate repair

The failed hosted run 47240144111 reached the strict Windows source gate,
not the Windows compiler or runtime. Its log reported 56 direct unwrap/expect
uses and three explicit panic macros in new tests. The gate applies to tests
as well as production. Test setup and assertions now propagate diagnostic
Result failures without these constructs; no gate, baseline, test inventory
or assertion was weakened. The local Python reproduction of the gate's source
scan reports zero first-party violations and unchanged vendored counts
(1151 unwrap/expect, 120 panic macros). The actual PowerShell gate is not
available on aiserver and must be confirmed on the hosted Windows runner.
133 runtime tests and strict targeted Clippy passed after this correction.

### Context-sensitive profiles and detached reducer readiness

- Profiles now distinguish inherited compatibility fallback from explicit-only
  platform maps. Explicit reader bindings can be mode-scoped to browse, native
  focus, menus, dialogs or terminals. Mode-specific overrides precede global
  explicit overrides, which precede the inherited map if selected. Unknown
  mode cannot resolve. Duplicate gestures within the same context, contradictory
  normalized modifier flags, text-bearing commands and ordinary editing,
  application activation, and function-key overrides are rejected.
  Raw unconfigured modifier flags cannot disappear in normalization and
  inadvertently become unmodified browse keys. Actual native platform defaults,
  global/app-specific commands and modifier-tap/toggle behavior are still open.
- The existing engine exposes a detached-browse readiness predicate. It
  rejects a legacy action port, virtual cursor off, stale/protected page,
  browser address entry, forms, web application, menus, viewer, review cursor,
  keyboard help, layers, Say All and suspended/off quick keys.
  A readiness loss disarms before publishing zero readiness, so an invisible
  reservation cannot subsequently commit on the old activation. Restored
  readiness alone cannot revive a disarmed token. The reducer checks readiness
  after a command too, and can service another batch immediately after the
  mandatory observation/result polls rather than waiting for the timer.
- Added deterministic before-commit readiness revocation, actual detached
  reducer batch, mode change, scoped and explicit-only profile, unsafe/duplicate
  override and non-reader modifier tests.
- Latest local evidence: 137 runtime tests passed, 2 ignored by default;
  separately two million command offers passed. Strict targeted Clippy,
  formatting, OpenSpec 29/29, architecture validator and Windows Python
  laboratory passed. Local reproduction of the source gate reports zero
  first-party violations, unchanged vendored baseline. Actual hosted Windows
  gate and exact full replay are pending.
- The stricter detached readiness predicate deliberately does not authorize
  live shared execution with a legacy action port. Native command routing,
  full settings/compatibility, scoped output publication, physical recovery
  and laboratory effect correlation are still open.

### Coalesced scheduling, native terminal evidence and owner discovery

- The original single semantic reducer now waits on a coalesced atomic wake
  bit and AtomicWaker rather than a 2-ms periodic command tick. Commit and
  repeat signal only after releasing the admission mutex; disarm/stop
  publish their atomic invalidation independently of lane availability.
  The new direct dependency is the already locked atomic-waker 1.1.2;
  no new resolved package. Wake registration uses a register/recheck
  protocol. Only the host reducer registers a runtime task waker.
  This introduces no extra queue or worker. Portable measurements do not
  prove the scheduler's platform-specific wake path is wait-free.
- The actual existing reducer batch and mandatory ordinary observation poll
  share their implementation with a new mixed workload. 24,000 committed
  commands and 3,000 typed C1 observations retained exact command IDs and
  observation order, with one observation poll per eight commands and
  zero residual command/ingress charges. This is a paced synthetic fixture,
  not concurrent native application input or real document-loader stress.
  Acceptance-to-terminal-drain ns p50/p95/p99/max:
  49,182 / 90,360 / 123,088 / 5,280,132 (24,000 samples).
  Eight-command batch ns: 16,285 / 29,402 / 33,283 / 5,183,847
  (3,000 samples). These are end-to-drain/batch measurements, not
  isolated key-to-semantic-entry or native timing.
- Command terminal ledger stores bounded structural NativeTerminalRecord
  (provider, request ID, operation and actual C1 terminal, including
  independently validated effect evidence where available). Successful
  query terminal still requires semantic consumption. Unknown effect is
  distinct from a reported native success. No fixture event IDs fabricated.
  Generic inline evidence field is included in the lane's size check.
- Abandoning a request before dispatch now atomically cancels and drains
  the actual C1 terminal; no unnecessary session retirement. If native
  dispatch may have occurred, record uncertainty and quarantine. A running
  broker entry remains charged until the invocation returns even if its
  cancellation terminal is consumed. If the ledger cannot be acquired,
  cancel via the original atomic token, record unresolved correlation,
  fault the session and do not falsely reclaim the broker charge.
- NativeOwner::pending_command_request exposes the oldest pending
  command-linked entry on the actual owner thread, without a competing
  queue. Its command ID, static semantic identity, original generation,
  RequestMeta and operation are informational, not a dispatch permit.
  Actual owner must independently resolve target and invoke existing
  query/action fences. Query, action and cancellation terminals wake the
  reducer after ledger release. Request ID coordination, native-loop
  signaling and typed query-fact delivery still require integration; a
  polled pending view is not a native invocation or an effect.
- Deterministic tests cover wake before/after registration, coalescing,
  independent stop wake, owner discovery and completion wake, predispatch
  coordinator abandonment, cross-thread abandonment during actual fake
  provider invocation, retention/release of broker charge, query terminal
  correlation, and native action receipt versus observed effect.
- Local optimized Linux x64: 143 runtime tests passed, 2 ignored by default;
  2,000,000-offer opt-in stress passed (8.12 s). Last 100,000-offer sample
  p50/p95/p99/max 1.111/1.550/1.973/504.182 us; 83,000 commits and terminals,
  17,000 pass, max 64 slots, 46,600 bytes including inline evidence
  (under 65,536-byte cap). Strict targeted Clippy, fmt, 29/29 OpenSpec and
  local first-party source scan passed. No allocator-count or physical
  callback timing claim.
- Production shared mode is still not enabled. The host fixture reducer
  does not yet route native actions or receive native query payloads;
  adapter discovery/terminal mechanics and evidence correlation are
  preparatory infrastructure. One linked request per command remains
  the current limit. W2 output and platform ownership obligations remain.
  No acceptance checkboxes closed.

### Typed scalar delivery and bounded multi-request focus-read slice

- Extended the C1 ledger with an exclusive typed scalar query path (role
  and name, C0 ProviderFact provenance) without a separate result queue.
  The native owner uses query_command on the registered owner thread.
  Generic query/terminal methods cannot claim or drain these typed entries.
  Validate actual registered source, provider namespace, capability,
  ordinary sensitivity, usage, retained allocation, original object and
  revision, deadline, cancellation and C1 result fence. No paginated
  scalar reads. No fact payloads in command terminal records or logs.
- Added atomic provider-local request ID assignment under the same ledger
  as existing explicit IDs. Added FocusRead coordinator for explicit
  Say Current Focus in an independently attested native mode. Both
  sequential requests retain the original object/revision, generation,
  activation and at-most-75-ms overall deadline. Each step reserves
  4 KiB of result budget; the delivered first result remains charged
  in C1 until the second result is delivered and both facts consumed.
  Borrowed consumption is fenced by the existing C1 reduction guard,
  checks freshness and deadline, and faults on consumer panic or
  conflicting authority. No speech or native effect is inferred.
  Scalar complete/failed/cancelled evidence includes both request IDs and
  actual source when acquired, even if completed facts later became stale.
- Exclusive delivery guard releases owned payload before releasing its
  broker charge. Abandoning a route drops the earlier result and settles
  its active request using the original cancellation path. No replay or
  generic terminal drain may bypass ownership. Explicit scalar source
  and provider-kind declarations are still trusted native-owner
  attestations; the common source registry does not independently
  establish provider-kind mapping.
- Tests cover two-request success, existing explicit-ID coordination,
  original request identity/revision/deadline, both charges held during
  consumption, exactly-once terminal evidence, rejection of generic
  typed request dispatch, revocation before second request and before
  eventual consumption, unregistered source, wrong capability, oversized
  payload and abandonment of second pending request. Source reference
  retained even when a successful original query is stale at delivery.
- Local optimized Linux x64 147 runtime tests passed, 2 ignored by
  default, extended 2-million-offer stress passed (5.34s). Last 100,000
  sample: p50/p95/p99/max 0.718/0.778/0.804/32.096 us, 83,000 commits and
  terminals, 17,000 passed, peak 64 slots and 52,744 inline bytes, below
  65,536 bytes. Mixed 24,000 commands and 3,000 observations: terminal
  drain p50/p95/p99/max 44.848/54.578/70.965/2481.946 us; eight-command
  batch 13.945/18.023/26.179/2420.067 us. These are synthetic measurements,
  not physical input-to-speech latency. Strict targeted Clippy, format
  and OpenSpec 29/29 passed. Prior exact checkpoint db22cb16 hosted CI
  run 47245766577 and OpenSpec run 47245770490 passed.
- The native-mode scalar route is an experimental reducer continuation,
  not host-enabled production execution. Full Say Focus state/value/
  application context, native action planning, general command routing,
  native owner-loop notification, W2 output fencing, and native lab
  acceptance remain open. No task acceptance checkboxes closed.

### Production shared host seam, recovery controls, profiles and native handoff

Supersedes earlier descriptions of a fixture-only reducer. The shared
production host has an explicitly negotiated, fail-open native pilot:
scalar Say Current Focus (role/name), explicitly bound and independently
attested default activation, and local PassKeyThrough. The legacy run()
and native adapters remain selectable and unchanged. No live OS adapter
is automatically promoted; live browse commands and full focus state/value
semantics remain gated. The pilot requires a genuine W2 port and current
noneditable NativeControl scope, object revision, selected feedback epoch,
capability attestation, reducer readiness and actual provider-owner wake.

Implementation:
- Passive unattached admission; explicit host modes Legacy, Passive,
  DetachedFixture and TypedFocus. Existing reducer services one active
  native continuation without another queue/engine. The fixed activation
  plan binds original committed target/revision/generation/deadline and
  uses the existing C1 ActionDispatch fence. Native owner discovery and
  wake after publication are real shared code. Unknown effect is terminal
  and never retried. Ordinary Enter/Space remain application-owned.
  Arbitrary command-to-native submission is test-only.
- OutputState increasing epoch invalidates original command authority,
  independent of the engine. CommandOutputOrigin and SharedFocusOutput
  give W2 the original command identity and availability seam. W2 final
  commit, tags and acoustic qualification remain outstanding.
- Independent emergency exit channel, reversible sleep with fresh rearm,
  complete-chord one-shot bypass, local PassKeyThrough terminal, explicit
  modifier release classification, suppression-loss fault and bounded
  shutdown drain. No synthesized uncertain input. The shared route never
  calls the legacy engine callback from the hook.
- Provider/process-incarnation-specific binding precedence, inherited
  desktop/laptop compatibility, candidate NVDA desktop/laptop and Mac
  logical three-command presets, and non-executing help preview. Candidate
  maps are not full platform profile parity.
- Structural terminal observer and LabCommandEvidence normalize existing
  schema-1 Windows lab fields; actual fixture journal evidence and source
  must be independently supplied, not invented. Native observed action
  is distinct from API success and speech acceptance.
- Separate platform and W2 handoffs in docs/allaloud/architecture/
  w1-command-handoff-{windows,macos,linux,w2-output}.md and common
  compile-checked crates/okur-runtime/examples/shared_command_adapter.rs.
  Mac pilot inspected read-only. No native adapter files or corpus changed.

Final local optimized Linux x64 verification:
- 784 core and 160 runtime unit tests passed (5 ignored by default);
  one runtime doctest and adapter example compilation passed.
- 57,600 inherited desktop/laptop binding comparisons; native-focus host
  driver test delivers role/name then observes explicit native activation
  via the same reducer. Tests distinguish unknown action effect, capability
  gating, output epoch races, full independent emergency lane, sleep,
  whole-gesture bypass, modifier release and passive refusal.
- 2,000,000 initial-down stress offers (6.01 s), 1,660,000 commitments and
  exactly 1,660,000 terminals, 340,000 passed; peak 64 slots, 53,256
  charged inline bytes < 65,536. Last equivalent 100,000-offer round
  p50/p95/p99/max 0.967/1.497/1.751/24.955 us. These are offer durations,
  not end-to-end native latency; complete round results retained in local
  run log. Timing variation between rounds is expected.
- 24,000 committed commands and 3,000 typed observations: acceptance to
  terminal drain p50/p95/p99/max 53.654/96.086/125.908/6850.300 us;
  3,000 eight-command batches 17.720/31.392/40.770/6728.019 us.
- 1,000 A/B foreground transitions, 100 profile changes and repeated mode
  changes, preserving owned release and exact cancelled terminal.
  Each stage n=1000, p50/p95/p99/max (ns):
  preparation 69/71/76/10957; eligibility publication 308/326/375/711;
  disarm signal 33/34/34/56; queued cancellation 133/137/160/334;
  terminal consumption 350/357/412/4620. These measure portable methods,
  excluding native acquisition, OS suppression/removal, or acoustic effects.
  Gesture resolution, reservation and commitment included in aggregate
  offer timing, not separately instrumented. No allocator-counter claim.
- Strict targeted Clippy all targets/features, formatting, OpenSpec
  29/29, reconciliation validator and Windows lab Python 33/33 passed.
  Last previously pushed checkpoint 26221ce8 has full hosted CI
  (47249051524) and OpenSpec (47249055799) success. Exact final SHA hosted
  verification requested separately; do not transfer previous CI to new code.

Acceptance mapping (portable evidence only; native Q2/physical/acoustic
cases remain NOT RUN for each platform until its migration owner qualifies):
- AC-AA-KEY-01 / PROFILE: registry, deterministic scope precedence,
  compatibility matrix, limited candidate presets and preview tested.
  Full NVDA/Mac mappings, accessible interactive help/configuration and
  actual OS shortcut conflicts still require qualification.
- AC-AA-KEY-02: owned/native pairs, repeats, capacity, invalidation races,
  modifier classification, suppression-loss recovery tested in portable
  ledger; actual key effects and native removal outstanding.
- AC-AA-KEY-03 / CTX: fail-open composition/edit/protected/unknown context,
  profile/output/witness revocation and stale capture tested; real layout,
  IME and exact application text evidence outstanding.
- AC-AA-KEY-04: pointer/touch/alternate input not enabled; separate
  capability, not a pass.
- AC-AA-KEY-05: independent stop under saturation, reversible sleep,
  whole-chord bypass and safe rearm tested; actual incumbent reader
  coexistence, provider hang physical recovery and native control path
  outstanding.
- AC-AA-ADDR: synthetic delayed address shortcut invalidation and h123
  native dispositions covered; real Edge/Chrome exact native delivery and
  return-to-heading live browse effect not yet qualified.

D0 review: the shared contract and bounded production pilot are available
for integration review and independent platform work. Full live inherited
feature routing, W2 output implementation and platform qualification remain
explicit gates. Existing legacy busy hook policy is not removed by this
shared change; no claim that unmigrated hooks are nonblocking or fail-open.
No native qualification or physical/acoustic timing inferred from tests.
Do not archive or mark complete the broader cross-platform OpenSpec change
until all applicable source-specific acceptance and chief approval pass.

## Chief-reviewed follow-up — routing preparation (58d00451)

The earlier sections are historical evidence, not current interface
requirements. The accepted starting foundation was 207f8315 (standard
CI 47336055869, OpenSpec 47336060842). The follow-up adds exhaustive
185-family / 287-entry migration inventory, 155 detached execution
entries, expanded 68-ID candidate mappings, exact running/shutdown
accounting, typed W2 policy intent, cooperative ordinary foreground
resynchronization, and strengthened final admission checks.

Authoritative interfaces and dependency gates:
docs/allaloud/architecture/w1-command-runtime-handoff.md.
Exact production SHA, complete local measurements, hosted run identities
and remaining limitations:
docs/allaloud/architecture/w1-command-final-evidence.md.
Local 787 core / 167 runtime and 33 Windows lab assertions pass;
OpenSpec 29/29 and exact hosted OpenSpec pass. Both opt-in hosted
soaks requested against 58d00451. Do not declare qualification until
their actual results and standard CI are available. No native adapter
migration, main merge or acceptance-task closure performed.

### Exact-SHA verification correction

58d00451 hosted command stress passed (job 145083299593, run
47345300159); both portable platform-neutral jobs failed the localization
literal catalog. The corrected candidate c0504c40 registers 21 exact
non-user-facing migration metadata literals using the established catalog
mechanism. No executable source changed. Full local core/runtime tests
including 7 catalog tests and doctest passed. Superseded failing CI was
canceled to release branch concurrency; no completed ingress soak
claimed. Corrected SHA OpenSpec 47346017603 passed; standard and both
extended checks dispatched in CI 47346011021. Current evidence file
supersedes the provisional record; final qualification is still open.

### Final shared verification and D0 handoff

The shared production revision c0504c40a3f3b1edd154a76ad3b397748cc5335b
passed OpenSpec 47346017603 and complete hosted CI 47346011021, attempt 2
(all nine jobs success). Both macOS jobs initially canceled because no
hosted ARM64 runner was allocated; rerun of the unsuccessful jobs on the
same SHA passed without executable changes. Windows, Linux and macOS
historical replay matched the unchanged IA2 and AT-SPI baselines.
Both extended jobs completed on attempt 1 and were carried forward:
2,000,000 command offers with 1,660,000 committed and exact terminals;
30-minute ingress, 84,688 rounds and 1,355,008 ordered critical events,
zero faults, 242/256 peak queue depth, 542,710 charged peak bytes.
See docs/allaloud/architecture/w1-command-final-evidence.md and
w1-command-d0-checklist.md, with complete structured evidence under
evidence/w1-command/. The shared interface is frozen for D0 integration.
This closes shared implementation verification, not native or W2 release
qualification, chief acceptance, or the broader OpenSpec change.
