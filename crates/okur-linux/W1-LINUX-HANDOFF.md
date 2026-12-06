# W1-LINUX initial passive migration — D0 handoff

Baseline: `5575fab4de65464d0c393ae6d1d2ac6b837b1c58`.
Canonical change: `unify-semantic-command-profiles`, W1-LINUX C4.
This is a partial engineering increment, not native interception qualification.

## Implementation

- `X11KeyboardHook::shared_passive()` explicitly selects shared Passive.
  `start_shared` transfers the single InputOwner to a dedicated lifecycle
  thread. This thread does not yet observe or intercept native X11 key events;
  it has no X11 grabs, raw keyboard subscription, XTest sender or modifier
  mutation. Its independent shutdown requires no provider or speech calls.
- `AtspiEventSource::start` selects a separate passive acquisition loop
  when the host has shared command admission. It never calls the legacy
  converter, installs a legacy action worker, sets desktop accessibility
  status, or requests legacy content snapshots. The caller must not attach
  legacy actions or trace capture in this shared configuration.
- The existing xa11y desktop subscription prefilter sees native sender/path
  and normalized signal kind before reading the target snapshot. The filter
  disarms admission on structural authority changes and returns false for
  every event. Its one-slot focus hint mailbox contains only bounded bus/path
  identity hints. The native provider owner independently queries GetState.
  A subsequent structural change invalidates the original hint; mailbox
  saturation cannot preserve or grant authority. There is no typed payload,
  C1 lease, or native action dispatch yet.
- Startup has a five-second health deadline; shutdown requests native
  retirement, waits up to 300 ms and reports unresolved retirement instead
  of replacing the owner. Foreign D-Bus calls may still outlive the grace
  period. This is not physical input recovery evidence.
- Legacy rollback remains selectable using the original constructor.
  Legacy diagnostic event names are no longer logged; cached focus and last
  activation are cleared when the legacy subscription disconnects.
  Legacy snapshot acquisition is not qualified for protected content.

## Capability disposition

| Capability | Initial shared passive status |
| --- | --- |
| X11 global keyboard capture, suppression, replay, modifier ownership | Disabled; actual input owner and physical qualification not implemented |
| Xwayland | No global authority inferred from display availability |
| Wayland global input | Explicitly unsupported in this wave |
| AT-SPI native structural signals | Implemented via existing prefilter; isolated subscription lifecycle passed; actual signal fixture pending |
| AT-SPI independent focus state query | Implemented; diagnostic only |
| Provider/connection lifetime, object incarnation, secure classification | Incomplete; no C1 publication |
| Typed C1 events and owner dispatch | Not implemented; gated on real native facts |
| Native text/range revisions and activation effects | Not implemented in shared mode |
| Speech/W2 publication | Not connected; no shared output |
| Incumbent reader coexistence | No desktop accessibility status writes or native input grabs in passive path; physical coexistence not qualified |
| Legacy reader behavior | Separate existing rollback; not shared-mode qualification |

## D0 interface coordination required

The xa11y-linux prefilter omits the original bus ID, raw lifecycle details,
NameOwnerChanged, and independent native role/name acquisition. Its normal
snapshot calls Name and Text.GetText before a caller can classify sensitivity.
Its provider and subscription use separately established D-Bus connections.
Do not promote a unique name/path, state hint, or synthetic fixture identity
into C1 provider/object authority.

Request a narrowly scoped, reviewed xa11y-linux seam exposing:
- The actual D-Bus daemon identity and sender lifetime, provider-loss and
  defunct-object notices before ordinary capacity, source sequence and
  original capture ticket; one connection-scoped target resolver.
- Content-free GetRole/GetState/GetInterfaces and foreground/window/focus
  acquisition, independent process incarnation evidence, and capability
  classification before bounded Name or text acquisition.
- Native owner-loop readiness and explicit action target/effect evidence.
  Use the existing C1 NativeBroker/NativeOwner, not an extra command queue.

D0 owns shared entry points, manifests/lock and CI. Connect the explicit
passive hook with the passive event source without legacy ApplicationActions,
and coordinate native tagged output with W2. No TypedFocus authorization
until provider lifetime, security, W2, actual X11 suppression/replay and
independent native restoration are qualified. A headless D-Bus test proves
only subscription lifecycle, not desktop or keyboard effects.

## Initial verification

- Targeted `cargo test --locked --offline -p okur-linux --lib -j 2`:
  13 passed, 0 failed, 1 isolated native test ignored in the normal suite.
- Explicit headless native test in a new `dbus-run-session` with DISPLAY,
  WAYLAND_DISPLAY and the inherited session-bus address removed:
  `passive::tests::native_passive_subscription_lifecycle` passed (0.08 s).
  The registry actually started. The daemon warned that inotify could not be
  initialized due to an open-file limit; the test succeeded nevertheless.
  This is subscription startup/retirement, not a physical keyboard or
  application-content fixture.
- `cargo fmt --all --check`, `git diff --check` and strict OpenSpec:
  29/29 passed. No reference data, common specification or shared
  runtime/manifest edits.
- Dedicated local build directory: 610 MiB rounded, below the 1.5 GiB budget.
- Full workspace qualification and hosted native build status remain separate.

## Rollback

Use the prior qualified legacy configuration or remain passive. Stop the
passive owner; do not replace a stuck owner before independent retirement.
No main merge, shared spec task changes, or reference fixture changes.

## 2026-12-06 passive-owner recovery increment

- The passive pre-snapshot mailbox now coalesces the latest bounded focus
  hint without waiting. Sequence advancement precedes mailbox access, so
  contention and superseded observations never grant authority. Additional
  structural/window/state transitions conservatively disarm admission.
- Host health polling checks the native owner heartbeat against a 250 ms
  freshness threshold after startup. A stall retires the live boundary
  and sets the stop flag once; late heartbeat updates cannot revive it.
  Detection is sampled by the host health poll, not a hard 250 ms deadline.
  Shutdown still retains unresolved owner handles after the 300 ms grace.
- Targeted local suite: 16 passed, 0 failed, 1 opt-in native test ignored.
  The new simulated blocked-owner test verifies stale health, late heartbeat,
  unresolved stop and subsequent actual thread retirement. This is not
  a native D-Bus provider stall or physical input-restoration test.
- Explicit isolated AT-SPI subscription test: 1 passed in 0.05 s; registry
  startup confirmed, inotify resource warning observed. No desktop or
  keyboard effects claimed. Formatting and diff checks passed.
- Local test command: CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
  cargo test --locked --offline -p okur-linux --lib -j 2.
  Reusing the compatible profile avoids dependency rebuilds; the earlier
  default-debug build timed out. Total local target directory: 887 MiB.
- D0 dependency unchanged: native lifetime/role/security seam and W2
  publication fencing are required for authoritative typed dispatch.
  Passive mode does not capture keyboard input or read private content.

## 2026-12-06 native focus signal checkpoint

- Found and corrected a real normalization mismatch: a single native
  StateChanged(focused, true) maps to FocusChanged and StateChanged(Focused,
  true). Both now retain the original target as an untrusted focus hint;
  focus loss still invalidates earlier observations. No identity inferred.
- New independent synthetic D-Bus emitter exercises the actual xa11y
  subscription and pre-snapshot filter. Real bus sender is assigned by the
  daemon; the fixture uses no real user UI and no accessible content.
  Observed two normalized gain notifications and one loss notification;
  no legacy event delivered and zero admitted commands. This is a transport
  and normalization test, not a real application effect or provider query
  qualification. Sender processes are short-lived and may differ.
- The first emitter attempt used gdbus peer-address mode and did not
  produce an established unique bus sender; corrected to session-bus mode
  scoped solely to the disposable accessibility bus. Test passed (0.05 s).
- Run native opt-in tests in separate dbus-run-session invocations with
  DISPLAY, WAYLAND_DISPLAY, DBUS_SESSION_BUS_ADDRESS and AT_SPI_BUS_ADDRESS
  removed, private temporary XDG_RUNTIME_DIR and XDG_CACHE_HOME, and
  ALLALOUD_ISOLATED_ATSPI_TEST=1. Use the exact test names
  passive::tests::native_focus_signal_prefilter and
  passive::tests::native_passive_subscription_lifecycle. No desktop install.
- Targeted suite: 17 passed, zero failed, two native tests opt-in. Both
  isolated native tests passed separately. Inotify resource warning remains.
- D0 seam remains required for provider/object lifetime, actual sensitivity,
  native query dispatch and independently verified effects. Normalized
  notification counter is not an original native source sequence.

## DOC-P01 coordination checkpoint

Read and accepted D0's binding contract at 4366c9f0 and issue #3. See
`tests/doc-p01/README.md` for the inherited full-tree/focus-text acquisition
limitations, required bounded provider seam and independently executable
synthetic D-Bus fixture. Initial range samples passed; no shared pipeline
or production document acquisition is implemented by this checkpoint.
W3-WEB/D0 shared producer/credit checkpoint and provider seam are required
before authoritative integration. Existing budgets and legacy replay unchanged.

## DOC-P01 native lifecycle and actual provider checkpoint

- Passive acquisition now invalidates outstanding observation witnesses
  on normalized name, value, text and selection changes, as well as
  structural changes. The synthetic native signal test exercises a text
  mutation in addition to gain/loss. These are conservative invalidation
  hints, not actual revision or registered authority. The inherited
  normalization still drops raw role/parent/defunct and other changes;
  D0's approved native seam is required before any positive publication.
- Expanded independent synthetic D-Bus fixture, full streaming text hash,
  late reply, oversize, missing child, provider disappearance and restart
  all passed. Real GTK3 and WebKitGTK range/structure samples passed.
  WebKitGTK empty role names require numeric role acquisition. See
  tests/doc-p01/README.md for exact commands, observed limitations and
  inotify diagnosis. Qt/standalone browser tests remain blocked.
- Inotify exhaustion independently reproduced; host policy unchanged.
  New fixture runner uses explicitly owned private bus/registry and
  address-only test shim to avoid unnecessary accessibility daemon creation.
- Local suite 18 passed, 2 opt-in native tests passed separately, strict
  OpenSpec 29 passed, formatting/diff passed. No active X11 input,
  Wayland interception, shared document pipeline, or C1 native dispatch
  qualification. W3-WEB owns document-specific offset/fragment semantics;
  no waiting on a W3-TEXT agent.

## Full synthetic traversal / actual GTK revision checkpoint

Full 100001 indexed-reference traversal and independent full Unicode
stream hash passed on persistent GIO connection; exact identities/order
and sampled re-fetch verified. GTK same-length short-field mutation
passed; large-field mutation followed by native CharacterCount timeout
remains an explicit separate failing fixture. See tests/doc-p01/README.md.
Reviewed W3-WEB 41e6c6f1 actual credit/request proposal; UnicodeScalar
coordinates compatible, native allocation and initialized UTF-8 length
handling require review. No transport or shared ABI changes.

## Native bus-loss retirement

Production passive owner health immediately rejects closed ingress and
marks terminal stop before foreign cleanup on normal loop exit. Added
closed-ingress regression and a disposable native bus-loss test exercising
actual Rust subscription, registry and independent daemon termination.
Native retirement observed after 25 ms from ready marker (includes
supervisor delay), actual thread drain passed, zero committed commands.
19 targeted tests, three opt-in native tests all passed; prior exact
ca5ed059 full fixture suite passed. No positive C1 authority or active
keyboard recovery claim. Per-provider retirement while bus survives and
approved DOC-P01 shared acquisition remain open.

## Native cancellation and transport allocation audit

Independent GIO cancellation probe: client operation cancelled and joined
in 0.085 ms; provider independently remained pending and drained after
498.921 ms. Full synthetic indexed/text regression passed again. Local
cancellation is not remote completion; retain or quarantine outstanding
native work until actual ownership ends. Pinned zbus 5.19.0 receive
path allocates the full incoming message before content-level checks,
with a 128 MiB protocol ceiling, not the DOC-P01 page bound. D0 must
review the bounded receive/owner seam before native production document
acquisition; see tests/doc-p01/README.md. No shared implementation change.

## D0-approved bounded native receive investigation

Read binding be6d9c9c and W3 fixture interface 0321f2cc. Published an
isolated, opt-in zbus 5.19.0 per-frame preallocation proposal under
`tests/doc-p01/zbus-proposal/`; exact source hashes and executable patch
runner included. Actual private-bus Rust test passes normal frame
(2373 B / 2309 B body at 4096 B cap), original sender, rejected oversized
reply and signal, failed subsequent call, explicit close confirmed via
bus identity loss, new explicit fixture connection. No workspace
dependency replacement or production use. Aggregate backing allocation
ownership remains a blocker: zvariant Data clones/slices can outlive
Message, and existing error broadcast can wait on held consumers. Proposed
shared-credit-backed aggregate receive accounting and terminal review
requirements in README; D0 review required before adoption. Original
C1 provider/revision and production acquisition still gated.

## Aggregate native receive ownership proposal

Isolated successor to 98059484: exact zbus/zvariant source deltas and
reproducible aggregate runner under tests/doc-p01/zbus-proposal. The
serialized backing allocation now holds the caller-provided noncloneable
reservation through final Data slice/clone destruction, not just Message
lifetime. Native fixture holds 7119 B under 8192 B test allowance, rejects
fourth reply, retains accounting across client close and releases exactly
once on last drop. Four concurrent calls and held one-slot consumer tests
passed three consecutive runs. Bounded-mode terminal status is signalled
independently of non-draining broadcast subscribers. Source and tests
remain isolated; no production dependency, shared transport or budget
change. Header/scratch/metadata/decoded/allocator/opaque remote accounting,
D0 shared-credit sublease ownership and real-provider qualification remain
open. No C1 publication or physical interception.

## Pinned shared-credit adapter review

The D0-approved W3 pin 0321f2cc is used on isolated review ref
`review/doc-p01-linux-fixture-0321f2cc`, commit
472adcbbfa84efba4f78f6c0b77e465a59f827bd. No new checkout or integration
merge. Linux-owned source `tests/doc-p01/shared-credit-review.rs` is
included ONLY inside the existing shared runtime test module on that
review ref, to access its bounded fixture constructor and deterministic
admission-lock contention test. No shared production APIs changed.

The candidate takes the actual noncloneable DocumentCredit and immutable
request, reserves output before the fixture callback, retains original
source identity/revision/cancellation, checks exact scalar extent and
logical UTF-8 coverage, validates immediately before and after acquisition,
and carries the exact acquired page across consumer retry. It advances
native cursor/continuation only on shared acceptance. The two controlled
source tests cover full 600000-scalar/1350000-byte streaming, forced
shared live-lock retry without acquisition, post-return cancellation,
revision change before acceptance, final cache release and disabled
Complete. Test identities and source are synthetic; no actual AT-SPI
call, authoritative C1 registration or transport ownership proof in
these particular tests. Exact hosted CI 47592648197 dispatched; results
pending. Neither dependency proposal nor live document path adopted.

Native integrated qualification requires D0 review of dbbda712 and
actual shared scratch/transport-owner lifetime coupling. The previous
actual D-Bus range, frame, backing-store, cancellation and retirement
fixtures remain separate evidence and must not be conflated with this
shared test. Existing GTK and inotify failures remain open.

## D0-authorized combined native credit fixture

Read binding 66e60f1d. Windows exact 472adcbb failure was confirmed to be
the neutral crate platform-cfg ratchet; removed only that condition on
isolated review successor bb5e8ad1, not the ratchet. Added provider
incarnation/shared terminal controlled-source checks. Linux portable and
native workspace checks passed at successor, other hosted jobs pending.
Local exact source-only build timed out during compilation; no further
heavy local build. See DOC-P01 README for actual combined native fixture
and reproducible exact-pin temporary build runner. Original shared
scratch remains held across scoped patched receive owners; four opt-in
native tests cover full Unicode/retry, native revision, retained storage
across cancel/pressure, provider disappearance. Lower-layer transport
and independent peer retirement tests passed; combined fixture pending
compilation/execution on hosted review ref. No production API/manifest,
transport adoption or budget change. Actual metadata/allocator bound,
C1 registration, GTK timeout and inotify still open.

GTK diagnostic comparison: real 600000-scalar paragraph-delimited field
same-length mutation passed at unchanged 2 s call deadline; original
unbroken line failed again and independent application main-loop idle
journal was absent. Original regression remains open. Inotify exhaustion
attributed further to orphaned session daemons with established peers,
including 127 keyring endpoints and one live XFCE-associated daemon;
no safe proof of ownership for host-global cleanup. Host-owner/D0 action
required. Details in tests/doc-p01/README.md.

## Native action capability and subordinate scratch review

Actual GTK3 one-shot action capability fixture passed twice. Original bus
and unique sender bound to fixture PID/UID, numeric role and exact state
words, protected entry skipped before content, independent application
click journal and disabled-state rejection verified. No C1 authority,
foreground proof, active interception, or shared dispatch activation.
W3 54ee4b07 subordinate scratch implementation inspected: suitable
candidate for native Data backing ownership via existing receive guard,
requires D0 pin review and separately charged native metadata/scratch.
0321f2cc remains current fixture pin. No dependency or API changes.

## Combined native CI success and in-flight cancellation extension

Inspected exact bd8d0a8f run 47593894968 job 145907371963: all eight
applicable hosted jobs pass; actual three controlled and four separately
executed native tests pass. Full native Unicode/retry 0.98 s fixture
wall time; provider retirement 0.03 s. Successor strengthened scope
review 68c57563 run 47594372970 remains running. New deterministic
manual-release native in-flight cancellation fixture added; independent
GIO peer oracle and existing aggregate transport regression pass.
Combined new test compilation/execution pending. No production activation
or claim of full native accounting, C1, remote drain or GTK/inotify fix.

Exact strengthened 68c57563 native shared-credit review passed all eight
applicable jobs (47594372970), including explicit four native tests and
independent supervisor provider identity loss; full Unicode/retry 0.55s.
Added native typed C1 role/name test via existing broker/focus route in
isolated exact-pin runner. Native sender/bus/fixture revision and role
revalidation, original request continuity, output and broker drain
assertions. Actual synthetic GIO scalar oracle passed; combined Rust
qualification pending. No production C1 registration or physical input.

Native typed activation fixture: real private-bus DoAction via the
existing C1 activation plan, original request identity and one dispatch;
positive native receipt in both observed-effect and receipt-only cases.
Require Completed vs OutcomeUnknown respectively and final ledger drain.
Independent supervisor checks one actual provider action call and journal
state. Both GIO protocol oracles and prior aggregate transport pass;
combined Rust tests pending hosted qualification. Production C1 authority
and actual provider activation remain gated.

## Approved shared subordinate scratch migration

D0 9d460f99 approves isolated 62065fc8 pin. Replaced scoped local
serialized-byte counter with actual DocumentScratchPool and
DocumentScratchLease in native Data backing guard, same original
scratch reservation, conservative separately reserved control/wrapper
costs. Native tests retain actual clones through parent/owner/pool
drop; concurrent reserve vs parent closure, terminal observation,
post-close native refusal, worker/cache retention and final release,
actual in-flight cancellation with independent remote pending/drain
oracle. Exact old 639db88a all eight applicable jobs passed, including
actual fifth native cancellation test. New pool tests await hosted
compile/run, no new pass claim. Tracked shared source trees unchanged
at new review ref. Full native allocation accounting and production
adoption/authority remain gated; GTK/inotify open.

## Passive normalized authority boundaries

All normalized state transitions and menu transitions now revoke old
passive focus observations before acquisition. This conservatively includes
busy, checked, expanded, selected and required changes, rather than
assuming a non-focus change is unrelated to eligibility or facts. No
native snapshot or positive C1 grant. The independent normalized event
mapping still omits some raw provider lifetime/role/defunct transitions;
this change does not qualify that boundary or production foreground
registration. Scope-aware filtering and independent native registration
remain required before active operation. Targeted Linux tests 20/20 pass;
three opt-in native lifecycle/prefilter/bus-loss checks pass. OpenSpec
strict and formatting pass. Historical exact edee8621 / 47596085515 all
eight applicable jobs pass; actual native log 145913685673 verifies five
native document, typed focus and both activation tests, including the
independent one-call/effect supervisor assertions. 62065fc8 pool review
75666f82 still separate; no new pool qualification inferred.

GTK diagnostic extent sweep: 25000/100000 single-line mutations pass,
600000 fails with no post-mutation idle; failed-call CPU 3.660s over
3.664s wall, despite requested 2s gdbus timeout. This is evidence of
provider-side computation, not exact internal root cause or a fix.
Paragraph and ordinary cases rerun. Raw defunct/role/parent and individual
provider bus-owner loss are missing from inherited normalized filter;
D0 narrow additive existing-provider seam requested, with original
native identity, content-free boundaries, bounded scalar acquisition,
independent retirement and no positive C1 until independently resolved.

Real private X11/GTK foreground fixture: XGetInputFocus before/after
AT-SPI numeric role/state; original bus/sender/PID/UID, ordinary to
protected to ordinary focus, stale sampled epoch even at identical
return state, actual own provider exit with daemon surviving. Three
consecutive runs pass; ordinary and action fixture regressions pass.
Own-app XID journal is a controlled oracle, not general window/client
identity; XRes development support absent, unobserved A-B-A and
composition/secure evidence not qualified. No positive C1 publication.

Approved 62065fc8 exact review 75666f82 native job 145915877604: direct
completed-job log retrieved and inspected while Windows job remained
running. Three controlled tests plus nine individually executed native
tests passed: six document tests and three C1 command tests. Full Unicode
and retry 0.69s, provider retirement 0.03s; retained pressure sampled
15791/16104 B shared pool, original scratch charge 16384 B survived
parent/owner/pool drop, final zero. Parent-close race, post-close denial,
independent remote pending/drain at cancellation, rejected late receive,
independent native owner absence, and one-call observed/receipt-only
action supervisor assertions passed. This qualifies isolated backing
ownership, not all native allocation costs or production dependency
adoption. Windows standard job still pending at log inspection.

## D0-authorized raw native lifetime seam

66ad1450 accepts prior isolated milestones and authorizes existing
xa11y provider extension. Added content-free borrowed RawLifetime
callback on existing D-Bus event module with strict launcher selection,
original bus ID, all raw AT-SPI header boundaries before payload
normalization, authentic exact daemon unique-owner loss and stream-end
notification. Linux passive owner disarms directly and retires transport
on loss. No legacy snapshots, second transport stack or positive grant;
old separate-connection diagnostic state sampling suspended pending
qualified same-owner acquisition. No scoped registration yet, so
unrelated boundaries also disarm. New persistent sender 128-signal
test plus exact unique-owner disappearance, existing startup/bus-loss
tests. Initial provider seam compiled; final targeted rebuild deferred
below 6 GiB headroom, C syntax/fmt/OpenSpec/diff verified. Existing
zbus count queue/post-receive checks not full allocation or loss proof.
Review-only hosted qualification required before D0 adoption.

After server headroom recovered, exact raw lifetime provider and passive
owner implementation compiled with existing locked dependencies; 20/20
Linux unit tests and all four opt-in tests passed. Raw 128-event pressure
and daemon-verified exact owner loss passed; independent supervisor
confirmed original unique name absent. Whole-bus loss retired owner
in observed 25ms including supervisor delay; cleanup drained. Strengthened
raw test holds one actual private native range request independently
(Pending=1 before and after all 128 boundaries), then explicitly
releases/observes Pending=0 and retires exact original sender. This
stronger test passed locally (0.18s full fixture), plus 20/20 unit and
startup/normalized historical tests. No positive authority granted.
Raw production source unchanged from 39d6d5de; no byte-bounded receive
claim, legacy diagnostic separate connection remains suspended. Initial
hosted review 0722a95e / 47600462940. Atomic scratch review 7b5df04d /
47600467958 starts exactly dc09f2af, shared trees/manifests identical;
retained pressure, 16 parent-close/native backing race rounds and
in-flight cancellation targeted, no redundant C1/full Unicode rerun.
Both exact hosted reviews pending at this checkpoint. Inotify warning
still reproduced; no host-global cleanup or kernel change authorized.

Event-driven private X11/GTK focus witness now independently observes
server-generated FocusOut/FocusIn A-B-A (no intermediate polling),
process birth and both DestroyNotify, plus original daemon/provider
identity/exit. Passed twice locally. Strict XRes >=1.2 mode requires
server-issued local client PID for each fixture XID, same daemon PID,
no application PID fallback. libXRes/Xvfb absent locally; hosted
qualification pending. No production registration or physical hook.
GTK 600k unbroken mutation still failed; own provider symbol-only
sample shows GTK/Pango rendering stack, incomplete unwind. Character
wrap layout-only variant also failed; no content or deadline change.
Original unresolved regression preserved. Inotify still warns.

## Atomic scratch qualification and next backing layout proposal

Exact 7b5df04d native job 145927259825 log inspected: all three
targeted native cases pass, including 16 independent parent-close
races, actual pressure 15791/16112 B and original 16384 B retained,
late-frame refusal after cancellation with remote drain, final zero.
Standard workflow still pending at inspection. Prior accepted
62065fc8 remains intact. New isolated dependency layout proposal
charges actual inline Message/Data backing layouts and Guard plus
existing allowance before full frame allocation via the same shared
pool; source hashes and zero-fuzz reapplication pass. Dynamic native
allocations/allocator/queue/handshake remain unqualified. No production
adoption or budget increase. New hosted qualification pending.

Exact atomic scratch 7b5df04d / 47600467958 all eight applicable hosted
jobs now complete success; detailed native result recorded above.
Strict independent XRes fixture 24da1477 / 47601404843 job
145930231002 passed, actual gtk-focus-xres invocation and PASS log
inspected. Thus server-issued local X client PID matched the independent
AT-SPI daemon PID for both runner-owned windows, plus event-only A-B-A,
protected classification and window/provider destruction. This remains
fixture-only, with application journal XIDs, no general object/window
mapping or positive C1 authority. Other standard jobs still pending.
Raw lifetime 0722a95e native job 145927244231 passed (standard Windows
still pending). Layout review 76d61829 / 47601699367 running, exact
shared source/manifests/lock unchanged. Final inotify recheck errno24,
128 instances limit, 116 orphan buses with one visible inotify FD and
12 without; not safe to terminate unrelated sessions. No host changes.

## Original registry incarnation revocation

Added exact original unique registry binding and receipt sender checks,
post-registration daemon owner confirmation, terminal raw notification
on loss/change of the registry alias (even if original unique owner
survives), exact registry disappearance and uncertain events. No
replacement/fallback. Real registry exit with original daemon surviving
and independent synthetic registry alias release with old owner alive
both passed locally, 50ms incl supervisor; original whole-bus loss 25ms.
20/20 unit tests, existing passive raw pending/pressure tests, format
and OpenSpec pass. Initial callback lifetime compile error corrected
using higher-ranked borrowed callback. Still no positive C1 grant,
fully accounted receive or general object/window identity.

Exact 0722a95e raw lifetime hosted 47600462940 now all eight applicable
jobs success. Registry incarnation successor b129a952 locally passed
20 unit tests and all native lifecycle checks including two new modes;
review 19b61503 dispatched. Fixed native layout review 76d61829 job
145931151804 passed; actual log records 320 B fixed layout/guard plus
allowance per frame, first serialized frame 2373 B, sampled pressure
13794/16112 B, original 16384 B retained through actual final clone,
final zero; all 16 parent-close races and independent pending/drain
late receive rejection passed. Full allocator/dynamic/queue/handshake
accounting remains open, no production adoption. Standard layout and
XRes workflow jobs still pending at inspection.

Same-owner passive scalar observation candidate implemented on existing
xa11y subscription connection: exact original bus/unique sender/path,
daemon PID/UID, numeric role/two state words, checked observation epoch,
exclusive sampled query, original credentials/role rechecked. No
content or native action, no positive C1 grant. Local 20 unit + four
native passive tests pass, including wrong identity and stale sample
after 128 raw boundaries. Post-receive shape bounds only, no complete
event continuity/memory/foreground/IME/security proof. Scoped MSRV
warning annotation and unused fixture mode cleanup await exact hosted
verification. Prior XRes 24da1477 and fixed layout 76d61829 all eight
applicable jobs now green; registry 19b61503 native job green, standard
jobs pending. Inotify warning persists; GTK original unresolved.

Same-connection scalar observation now independently rereads state
in addition to role and credentials. Native one/three-word state
extent rejection, silent state transition across two reads, exact
original raw boundary during held GetState and independent remote
Pending/drain, fresh owner after drain: all pass locally. Provider
counts verify one read in malformed/held cases, two in silent change.
20/20 unit tests plus five native passive opt-ins pass. This is not
proof of uninterrupted delivery, atomic native fencing, general
foreground/IME/security authority or complete receive accounting.

## Consolidated native completion pass

Previous registry 19b61503 / 47602420073 and scalar 3a5eab0b /
47603053939 all eight applicable jobs passed; successor b28ec0a5
dedicated native job green, remaining standard jobs pending.
Real GTK linked Rust same-owner observation and independent X11/GIO
foreground transition passed (0.94s); first startup sample was
correctly rejected; bounded test-only quiet setup before new samples.
Native scalar failure now terminal before exact connection close,
no retry/reuse. Actual GTK 600k long-line mutation reproduced
provider stall (3.647s wall/3.640s CPU, no idle); independent Rust
owner retired locally in 1.000625s, provider/daemon still present,
no remote drain claim. This qualifies local failure recovery,
not GTK upstream rendering correction. 20/20 unit, five native
passive checks and both real GTK tests pass locally. New isolated
header proposal eliminates temporary bounded receive heap header
and header-to-frame reallocation, verifies exact source hash and
zero-fuzz patch; new oversized frame/fresh registration test and
affected cases await hosted compile/run. Full native dynamic memory
accounting and generic foreground C1 registration remain unqualified.
D0 explicitly gates dependency adoption and positive authority;
do not enable either. Inotify still errno24 with prior documented
orphan session evidence; shared host owner remediation required.
Original GTK failure remains as executable assertion. No main merge.

## Completion disposition: measured native ownership vs production gates

All prior native isolated milestones remain recorded and preserved.
The consolidated review d7292328 / 47604886272 covers linked real
GTK/XRes observation and bounded primary header, with both dedicated
jobs still running at this check. New test-only native allocation
diagnostic measures actual requested Rust layouts through native
scope construction, acquisition, retained backing and final shared
drain. Standalone observer allocation/reallocation/high-water/final
release test passed. Actual exact-pin measurement awaits dedicated
hosted run. It is observational, not a second budget, and cannot
prove total native allocation bounds.

The Linux lane cannot be declared production-complete under the
binding approvals. Remaining acceptance decisions must not be
replaced by additional equivalent synthetic milestones:
- D0 review and adoption of reproducible bounded zbus/zvariant
  patches, with complete same-ledger connection-lifetime/control
  accounting (handshake, queues, executor, ancillary and decoded
  metadata) and retirement/publication ordering.
- Generic native object-to-X11-window identity and original
  process/window incarnation, event continuity and independent
  composition/security evidence; unknown remains ineligible.
  No positive C1 grant is currently authorized.
- Original GTK 600k long-line rendering regression remains a
  third-party provider failure. Actual local failure retirement
  is qualified, remote opaque work and upstream fix are not.
- Shared-host inotify exhaustion requires host-owner coordinated
  remediation; do not terminate unrelated daemon sessions or
  change kernel-wide settings without explicit host authorization.
- Final hosted native review and actual provider/hardware acceptance
  remain required, including Qt/standalone browser/Wayland where
  not available in the authorized lab. No main merge or activation.

These are concrete acceptance gates, not permission to weaken tests.
No production-ready or all-work-complete claim is made.

Consolidated d7292328 native logs independently inspected. Both dedicated
jobs 145941141830 and 145941141893 passed: three targeted shared receive
cases (retained pressure 13794/16112 B; oversized-frame refusal with
retained original backing and distinct fresh registration; in-flight
cancel with independently verified remote drain) and linked GTK/XRes
ordinary/protected same-owner scalar observation (0.95s), actual raw
pending/negative cases, whole-bus/registry/alias retirement. Standard
Windows/macOS neutral jobs still pending at inspection. Heap diagnostic
788f9b8f / ca4cb243 run 47605358526 dispatched using existing CI after
new review-only workflow returned HTTP 404. Shared sources/manifests/lock
verified exact dc09f2af on diagnostic ref. Standalone observer passed;
actual native allocation measurement pending, not an accounting pass.
Fresh aggregate host check confirms inotify_init1 errno24, limit128,
116 orphan session dbus daemons with one visible inotify FD, 12 without.
Host remediation requires coordinated explicit authorization. No host
setting or unrelated session changed. Root below 6 GiB; no workspace
build. All remaining production acceptance gates enumerated above.

## D0-authorized connection/control lifetime review

D0 a8506006 accepts d7292328 all nine applicable jobs, heap ca4cb243
all eight. Actual heap native 145942611384: baseline 79530,
connected 152686, peak 170388, delta 90858; retained 156656,
closed slice 147874, drained 144789; 272 calls, shared final0.
Process-wide not exact attribution. Approved isolated same-ledger
control lifetime proposal, no dependency adoption or positive grant.
New test-only exact dc09f2af adapter reserves experimental 128KiB
plus lease metadata from actual CacheBudget, unchanged scratch and
existing transfer/cache ceilings; original TransferState and source
records, one-shot same-provider shared flag across source IDs.
Dependency lifetime guard in builder/ConnectionInner/existing driver
and actual retained Data. No shared tracked sources or lock changes.
Four targeted native cases cover pressure, cross-source duplicate
and wrong credit, retained Connection and Data independent drain,
native construction failure, three repeated two-independent-peer
rounds in same ledger, default compatibility. Source patches/hash
reapply and syntax checked; hosted compile/run pending. Actual
control requested-layout attribution/enforcement, persistent page
handoff and independent control-frame delivery still unqualified.
W3/C1 coordination comment 7452242011. Provisional capacity is not
a proven memory bound and production remains gated.

GTK upstream reproducer/report prepared separately; original rendering
failure preserved, local retirement already qualified. Host inotify
remediation proposal prepared separately. Root free fell from ~5.2
GiB to below 3.6 GiB during source-only work; hard-floor blocker,
no additional local build, checkout, artifact or unrelated cleanup.

Exact ec95929c native connection-control job145967801299 passed all
four cases; single charge131304 B + scratch16384 B. Process requested
peak delta90970 B (baseline80158/peak171128), drained140900. Three
two-provider rounds same ledger: total charges295376 B, peak184715,
shared final0 each. Actual retained Connection independent scratch
release and retained native Data, partial build failure, default
compatibility passed. Successor closes duplicate construction via
cloned guard (single atomic claim before Builder; failure cannot
retry), and directly allocates one initial guarded main queue slot
instead of default64 then shrink. Source-verified queue patch and
format/diff/OpenSpec pass. No full allocator capacity/enforcement
claim. Hosted successor pending. Server root recovered above build
threshold at start but fluctuates; no heavy local build.

Independent signal backing proposal: typed preallocation callback uses
checked primary header type only for subordinate storage selection.
16KiB carved from existing provisional 128KiB control charge, no
additional ledger/page allowance. Actual native signal Data holds
control through final release; non-signal replies still use page
scratch. New native fixture exhausts page pool, receives exact-source
StateChanged on same socket, checks no page charge, retires original
transfer and verifies independent retained page/signal drain. Exact
patch/hash and syntax/fmt/OpenSpec29 pass; hosted pending. No claims
of arbitrary event continuity, full native enforcement or positive
foreground grant. Prior connection-control accepted isolated native
job remains green, single-use/initial-queue successor pending.

Exact ec95929c and 22d6d506 all eight applicable CI jobs passed.
22d6d506 native145971892031 logs: charge131312 B, baseline80166/
peak163616/delta83450 B vs prior90970 (observed reduction7520 B);
three two-provider rounds peak169659, shared final0; exact single-use
and queue/default assertions passed. No exclusive allocator attribution.

New isolated persistent page routing holds at most one exact credit's
scratch pool, validates original TransferState, detaches after local
backing drain, preserves original cursor/Busy acceptance and one
native connection. Acquisition error retires original owner. Three
sequential pages, independent revision change before next page,
no further GetText/advance, final drain targeted. Native execution
pending, no arbitrary pending-call correlation or control-reply
qualification. Signal review 91b0a196 pending at inspection.
Source/format/OpenSpec29 pass; no production adoption.

Exact signal backing 91b0a196 job145972009638 passed actual
signal-under-exhausted-page-pool, retained independent native signal
Data and final shared drain. Successor persistent Busy test attaches
opt-in matched native observer on same connection before first page
drain, holds original acquired Busy page with no page pool, verifies
exact actual source/path/interface boundary (not merely stream end),
observer independently commits original shared terminal and closes
connection. Retry rejected, no advancement/reread or next credit,
final drain required. Uses existing zbus matched one-slot stream
and shared terminal fence; test-only worker, no new production
scheduler. Exact hosted compile/run pending. Persistent page
handoff 73a55581 native job still running at inspection.

Signal 91b0a196 all eight applicable jobs green. Persistent 73a55581
native145974293075 passes original three-page/Busy/no-reread,
per-page scratch drain and revision rejection before next GetText,
final control release. Busy revocation a384d591 / 47615747947 still
pending at inspection. New persistent in-flight test first accepts
and drains page, holds real second GetText at independently checked
Pending=1, emits exact-source lifecycle signal, requires original
observer terminal and local acquisition return BEFORE remote release,
verifies Pending still1 then Release/Pending0, external supervisor
checks original provider alive and pending0. No cursor advance,
new credit or accepted late reply; final ledger drain. Targeted
hosted run, source checks only locally. Opaque provider memory and
arbitrary event continuity, complete allocation enforcement, shared
provider registration and production dependency adoption remain open.

Exact persistent 73a55581 now all eight applicable CI jobs green.
W3 0c4a876f reviewed directly: actual existing provider-wide
one-shot claim and ceiling, original runtime/source/generation/
epoch credit validation, separate original cache partitions.
Source-only w3-connection-binding-review.rs implements narrow
actual W3 owner/pool/lease adapter with existing cursor/Busy,
one connection, exact transfer key, attached original page pool,
preallocation storage/control leases and native Data guard. New
targeted two-page test drafted; NOT included or compiled on
unapproved pin. No tracked common-source changes. See
W3-CONNECTION-INTEGRATION.md for binding/approval and remaining
review: live-state read-lock contention can refuse control frame
despite empty partition; fail closed, no authority bypass.
Retirement closes both partitions, reserve actual teardown storage
before construction; revocation not drain. Need D0 exact shared
pin, W3/C1 review and native qualification, not duplicate local
provider registry. Previous Busy/in-flight CI still running.

D0 b46d5ab3 approved exact W3 0c4a876f for isolated native binding.
Prior Busy a384d591 native145978364166 and in-flight ee711b89
native145977517746 passed, original peer pending0 verified.
Runner now selects W3 common owner/pool/lease only at approved
pin; no temporary local provider registry injection. Existing
cursor, original exact credit and shared ledger preserved. Native
source/drain helpers shared with historical fixture. Four targeted
cases: two-page Busy, actual pressure/alias/foreign/retained Data
and Connection, native setup failure/no retry, actual control
refusal during held live writer independently cancels original
Busy transfer before lock release. Pre-reserved 2048B control
child in existing 16KiB control partition, held by storage and
observer through teardown; provisional, not full accounting.
W3/C1 negative retirement/teardown coordination requested.
Exact hosted compile/run pending; no heavy local build or
production adoption.

W3 d9f4da66 retirement capability reviewed: pre-reserved exact
transfer/charged control handle, signal_loss closes original
partitions and commits ProviderLost without live lock, no positive
authority. Existing terminal Notify/tracing still needs complete
allocation qualification; native close/join after fence. Requested
D0 exact successor approval (coordination 7453060346); no repin.
Current approved 0c4a876f common review6706d1b5 running. Source
inspection identified missing inherent NativeSource.current in
shared extracted helper (old trait impl excluded). Corrected,
and tightened actual fixture method-return sender/serial presence,
no FD/frame extent, exact borrowed string extent/signature and
fixed scalar revision receipt without generic OwnedValue decode.
Original serial correlation remains dependency-owned; no general
delivery continuity or allocator bound. Corrected native review
submitted; do not claim previous pending compile passed.

Corrected bcc5aecb common 0c4a876f native review all8 jobs green.
Exact native145986644880 logs inspected: four cases passed, actual
shared connection charge131416 B, independent retained Data/Connection
drain, original cursor/Busy two-page handoff, setup nonreuse and
control refusal under live writer with original cancellation.
Prior compiler failure preserved. W3 d9f4da66 all7 hosted jobs green.
D0 approval requested (7453426477) for exact successor. Prepared
source-verified w3-retirement-binding.patch replacing cancellation
with actual pre-reserved NativeConnectionRetirement, negative
ProviderLost and original connection partition closure before
close/join. Two targeted cases include live writer with both actual
shared partitions charged full; no new budget or worker. Exact
hash/reapply passed, not compiled until D0-approved successor.
No repeated equivalent native cases or production adoption.

Passive same-connection sampled receive ordering: existing worker
publishes zbus receive position only AFTER raw lifecycle handling;
acquisition owner waits through each scalar reply position with
existing one-second deadline, rejects uncertain/delayed processing
or changed epoch, no extra connection, queue or scheduler. Existing
unpatched transport cannot establish complete delivery continuity,
atomic effect authority or general foreground registration. Fixed
two-word state decode avoids dynamic Vec after exact shape checks.
Reconfirm original launcher alias after GetAddress; no fallback
when original alias disappears during acquisition. Private launcher
fixture armed after registry ready: release own alias before actual
address reply; test requires exact failure, external supervisor
verifies alias absent and original unique owner/registry alive.
First fixture setup attempt failed because registry queried launcher
before test; arm ordering corrected, rerun passed. Targeted existing
local build 38.57s, 20 enabled unit tests passed; actual new launcher
and two affected scalar cases passed (same-owner0.01s, negative0.07s).
OpenSpec29/29/fmt/diff/C/shell pass. Local inotify warning persists;
no unauthorized host change. D0 exact d9f4da66 retirement pin remains
unapproved for Linux at inspection; source-verified patch preserved.
No positive authority, production dependency adoption or main merge.

D0 e03a2e08 formally accepts bcc5aecb and approves exact d9f4da66.
Retirement fixture runner d03ba836 / review6a079692 / 47622548798
now applies exact pre-reviewed patch against that pin, only two
affected native cases; pending at inspection. Separate passive
ae135f62 exact hosted native145995231050 passed, standard jobs
still running at inspection.

Corrected passive wake race: predicate-affecting epoch/stop changes
and receive position updates serialize on the same short mutex
used for condition-variable check-and-sleep. Publish negative
invalidation/wake before callback, cancellation before native close
and join; no lock held over callback or native operation. Poison,
duplicate/regressed position and epoch overflow retire before
returning; daemon lifecycle shape requires exact borrowed tuple/no
FD. Tests use actual synchronization implementation and opaque
position substitute u64: 128 early and deterministic check-to-sleep
epoch/terminal cases plus stale/overflow rejection, 2/2 passed
in tiny extracted Rust test crate on server (0.02s), not full
native compilation. Targeted exact hosted full-crate tests and
affected private native bus/registry-loss cases dispatched.
No claim of arbitrary stream gap detection, atomic authority,
opaque native allocation bound, production adoption or new
scheduler/budget. OpenSpec29/fmt/diff pass; no heavy local rebuild.

Exact 6a079692 retirement native145996656591 passed both new
actual cases: held live writer, control headroom and both
partitions charged full, original pre-reserved ProviderLost
before writer release, Busy rejected and final drain. Standard
jobs still running at inspection. Passive wake47622828356 pending.
New NATIVE-ALLOCATION-ADOPTION-GATES.md maps actual dependency
allocation owners and production AtspiEventSource/C1 boundaries.
Existing zbus driver/observer default stack not in Rust heap
measurement; do not claim provisional128KiB physical ceiling.
Source-only teardown-zbus.patch eliminates terminal pending-map
temporary Vec via mem::take, preserves notifications outside
lock/first terminal error; exact source hash/reapply passed,
dependency regression included but not compiled. Error clones,
Notify/tracing and other allocation owners remain unqualified.
No additional budget, new scheduler, production adoption or
positive authority. No repeat of accepted isolated milestones.

Exact retirement 6a079692 / 47622548798 all8 applicable jobs
green; passive receive order ae135f62 all8 green. Wake successor
d2116891 native146000117874 passed both synchronization tests,
20 enabled units, actual scalar/negative and bus/registry loss
(25/50/50ms including supervisor delay). Full workflow7/8:
Windows source ratchet failed on three new vendored test unwraps,
not a Windows platform execution regression. e7ce90f2 removes
them without relaxing gate, actual source count1151/1151 and
extracted wake tests2/2 pass; review07843ae7 dispatched.
New targeted pending-map review applies teardown patch only
with approved retirement pin, actual private three-call reverse
reply correlation, subsequent three held calls independent
retirement under live writer before local timeout/remote Release,
independent provider Pending0 and final shared drain. No
production concurrent acquisition/scheduler or new budget.
Source/C/shell/fmt/OpenSpec29 pass, hosted pending. Do not repeat
accepted retirement cases or infer comprehensive native bounds.
