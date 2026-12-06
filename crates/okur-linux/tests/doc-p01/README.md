# DOC-P01 — Linux bounded native acquisition checkpoint

Binding contract: 4366c9f0c33423074961c8d6c831540131ab0634,
`docs/allaloud/architecture/bounded-document-publication.md`; tracking #3.
This is a native D-Bus protocol fixture, not a new transport or shared ABI.

## Inherited acquisition audit

- `xa11y-linux/src/atspi.rs::get_atspi_children` calls GetChildren and
  deserializes the full child array before any node-count limit.
- `read_tree_parallel` and `read_tree` construct recursive trees. Their
  node limits do not bound payload sizes, depth, native reply or conversion
  allocations; parallel traversal may also enter work at zero remaining.
- `read_node` acquires complete names, attributes, relations and text.
  `get_text_content` asks for all CharacterCount characters in one call.
- Linux `events.rs::read_page_until` has a legacy PAGE_LIMIT of 20,000
  and builds a complete tree, ID vector and converted AOM before delivery.
  This is not DOC-P01 compliance. Do not change replay/legacy semantics
  or reuse that path as a qualified large-document fallback.
- `actions.rs::read_text` calls `atspi_text`, which requests GetText(0,-1).
  Focused text is independently unbounded. No production timing for
  retained allocation, depth or focus text is claimed by this inspection.

## Acquisition capabilities and required seam

Installed AT-SPI headers declare child-count/index access and character
count/text access. `ChildCount`, `GetChildAtIndex`, `CharacterCount`,
`GetText(start,end)` are candidate bounded operations, subject to provider
support. Count/offset and a D-Bus path do not prove a coherent revision.
Require D0-approved xa11y seam: connection/bus lifetime and sender identity,
content-free classification, scalar child count/index, bounded text range,
original capture/authority ticket, change/retirement notices, bounded
method deadline and native reply allocation accounting. No bulk GetChildren,
GetText(0,-1), full-tree read or eager property cache in new path. A provider
that cannot honor bounded requests or revision evidence remains unsupported
or explicitly partial. Unbounded Name/attributes/relations need separate
capability assessment; do not silently omit or truncate them.

Shared consumer-issued credits and transaction identity will come from
W3-WEB/D0. No independent native document queue, staging buffer or cursor
ABI is introduced by this fixture. W3-TEXT owns common offset interpretation.

## Executable fixture

Run `bash crates/okur-linux/tests/doc-p01/check-ranges.sh` with GCC,
GIO development headers, Python 3, gdbus and dbus-run-session. It compiles
an independent AT-SPI-shaped D-Bus peer, creates private temporary runtime
and cache directories, removes desktop/session/AT-SPI variables and uses
a disposable bus. No actual desktop application is touched. It exposes
100,001 logical child references and 600,000 Unicode scalar values
(1,350,000 logical UTF-8 bytes). It constructs a single child reference or
at most 1,024 scalars per requested range; sample UTF-8 bound is 4,096 bytes.
The client independently checks exact start/middle/end indexes and text,
combining and RTL characters, empty end range, invalid child and oversized
text errors. It never creates the full logical text or logs its contents.

Observed aiserver: pass, 35.4 ms for sample operations including gdbus
process startup; not native provider latency percentiles or RSS. Bus
inotify warning observed. The peer is not registered with the accessibility
registry and does not implement actual accessible child objects. The samples
are not full traversal, eviction, revision-pinned refetch, cancellation,
provider failure, retained-memory or application-effect qualification.
Real GTK/Qt/browser compatibility and all DOC-P01 gates remain OPEN.

## Extended native evidence — 2026-12-06

Binding clarification: 82742a782dce24757969bc51ea54a3bf929a8944.
The expanded `check-ranges.sh` uses `range_probe.py` and the same independent
GIO peer. It checks the complete 600,000-scalar text via streaming hashes,
not full child traversal. It binds requests to the daemon-issued unique
sender, changes the fixture's explicit revision while an old request is
in flight, verifies the late reply's old content, detects a deliberately
oversized 8,192-byte reply to a one-scalar request, checks a missing
in-range child, and terminates the fixture peer during an outstanding
request. The replacement uses the same alias/path and a different unique
owner; calls to the original unique owner fail. These are fixture oracles,
not implemented C1 dispatch, actual revision/credit ledgers, or proof of
pre-decode reply allocation bounds. A real provider need not expose the
fixture-specific revision property. All results passed; sample operations
37.5 ms including client subprocess overhead, full fixture about 3–4 s.

`bash crates/okur-linux/tests/doc-p01/check-gtk-ranges.sh gtk` tests GTK
3.24.49's actual accessibility bridge against an independent synthetic
application. It uses indexed retrieval, classifies the password role
before reading any text, and verifies four ranges of a 600,000-scalar
field. Eight objects visited; sampled range median 5.7 ms, maximum 6.8 ms
(n=4, includes gdbus startup, not production latency qualification).
`bash crates/okur-linux/tests/doc-p01/check-gtk-ranges.sh webkit` tests
WebKitGTK 2.54.0, a real embedded browser engine, with no network content.
Twenty objects, three headings, three links and three Unicode paragraphs
verified through native indexed calls. Initial role-name-based checks
failed: 16 objects returned empty GetRoleName, but GetRole returned correct
numeric AT-SPI roles (83 heading, 88 link, 73 paragraph, 95 document web).
Use numeric GetRole for the proposed content-free classification seam.
Qt5 runtime libraries exist but no Qt development headers or bindings;
standalone Firefox/Chromium executables absent. Those gates remain blocked.
No packages installed. These are bounded request samples, not complete
real-provider document transfer, allocation/RSS, revision or action tests.

The real-provider lab owns a private authenticated Xvnc display, disables
TCP listeners, uses a private Unix VNC socket and a private session daemon
as the accessibility bus, explicitly starts and stops the real registry.
`check-passive.sh <exact-test-binary>` runs the two opt-in Rust subscription
tests with a private address-only org.a11y.Bus fixture and real registry,
without starting an extra accessibility bus daemon. Both passed. No
production substitution of the launcher or authorization path.

Inotify investigation (aiserver, debian UID 1000): direct inotify_init1
returned errno 24 (EMFILE) with only four open descriptors and soft
RLIMIT_NOFILE 1024; kernel max_user_instances=128, max_user_watches=252375,
max_queued_events=16384. Observed 126 visible inotify FD references, 117
attributed to dbus-daemon, two inaccessible process FD directories; 128
D-Bus daemons had parent PID 1 (one non-orphan). Counts are FD references,
not an exact unique-instance census; process count is not proof every
orphan is safe to terminate. Evidence strongly supports per-UID instance
exhaustion rather than per-process FD limit. No sysctl/ulimit change or
existing process termination. Recommend D0/host owner audit ownership
and active session use before targeted cleanup; new fixtures own and
tear down their daemon/process lifetimes explicitly. Warning persists.

Outstanding: production provider identity/role/permission, revision
and transport allocation boundaries through D0-approved seam, shared
credit admission, real provider stall and cancellation, full large/deep
child traversal, refetch, actual memory/latency qualification. No shared
ABI or document queue changes; DOC-P01 remains open.

## Full indexed traversal and real revision mutation checkpoint

The independent persistent GIO client `range_native_probe.c` verifies all
100,001 logical child identities and exact order, keeping only one reply
at a time. It re-fetches three original indexes and independently hashes
the complete 600,000-scalar text in native ranges. The first full run
passed in 44,320.5 ms for children (mean 443.2 us, max 44,575 us). Largest
serialized GVariant body: child 49 bytes, text 2,305 bytes. These are
GVariant sizes after receipt, not D-Bus wire bytes, total heap, or an
allocation bound. The 90 s full-fixture deadline is separate from the
unchanged 2 s per-call deadline. The synthetic peer exposes references,
not a full real-provider accessible tree or native revision lease.

The GTK fixture now includes a short ordinary field and an independent
application mutation journal. `check-gtk-ranges.sh gtk` verifies a
same-object, same-extent replacement of one scalar in the four-scalar
field. The large field remains 600,000 scalars for range samples. The
separate `gtk-large-mutation` invocation modifies that large field instead.
It failed twice: application mutation journal committed, then the next
CharacterCount query timed out (2 s). This is an OPEN real-provider
responsiveness regression, not a passed cancellation or revision gate.
No timeout was increased. One initial application registration attempt
also failed; explicit registry readiness now precedes application launch.
Subsequent GTK short and WebKitGTK fixtures passed. Exact reason for
large-field provider timeout not established.

Review of W3-WEB 41e6c6f1: consumer-owned non-cloneable DocumentCredit,
immutable DocumentAcquisitionRequest, reserve_page_with_scratch and
pre/post-call validate are compatible with Linux's UnicodeScalar
half-open coordinates. Logical UTF-8 start must be tracked independently;
actual native source identity/revision must be retained unchanged.
Linux requires a bound on native reply storage before decode, not just
an allocation allowance. The current allocate_bytes(len) returns a
fixed-length Vec with no length-commit method; variable UTF-8 length
may only be known after a bounded native reply. Propose a checked
initialized-length/fill API or a documented reserve-first scratch then
exact-copy path using the same credit, with no uncharged extra copy.
Native method timeout must not be equated to provider-side completion;
opaque outstanding native work must be quarantined and charged until
actual ownership ends. No shared port adoption before D0 pin.

## Passive bus-loss lifecycle fixture

`bash crates/okur-linux/tests/doc-p01/check-bus-loss.sh <exact-test-binary>`
starts its own nonforking private D-Bus daemon, address-only test shim,
and real AT-SPI registry. Once the actual Rust passive owner reports
readiness, the supervisor terminates only that daemon. The native owner
must become inactive, mark stop and drain, with zero committed commands.
Observed retirement 25 ms from readiness marker, including supervisor
scheduling; this is a single sample, not the exact bus-loss latency or
p95 qualification. The test is opt-in, no actual user desktop touched.
Production health now also rejects closed ingress immediately rather than
allowing cleanup to appear as a healthy startup. Regression tests cover
closed receiver and delayed thread release. This does not demonstrate
physical keyboard restoration, per-app provider retirement while the
bus stays alive, or C1 authority.

Exact ca5ed059 local regression: 18 Rust tests plus 2 opt-in native tests,
GTK short and WebKit fixtures, full indexed/Unicode synthetic traversal,
OpenSpec 29/29, formatting/diff all passed. Full child traversal repeated
in 34,353.6 ms (343.5 us mean, 19,751 us max; 49 B serialized child body,
2305 B text body). Large GTK mutation remains separately failed.

## Native cancellation versus provider completion

`check-ranges.sh` also compiles and executes `cancellation_native_probe.c`
against the disposable synthetic peer. It starts one native GIO request,
independently observes the fixture's Pending property, cancels the client
operation, joins the client thread, verifies G_IO_ERROR_CANCELLED, and
requires Pending still to be one before waiting for independent drain.
The peer's mode is reset before the full traversal. The run passed:
client cancellation return 0.085 ms; peer still pending, independently
observed drain 498.921 ms after cancellation. This is one controlled
sample, not a general provider cancellation or accounting guarantee.
Complete 100001-child traversal also passed (64,310.4 ms, 643.1 us mean,
45,284 us maximum); full text hash, stale revision, oversized reply,
missing child and provider disappearance/restart passed. Existing 2 s
native method deadline and 90 s full traversal deadline unchanged.

## Pinned native transport source audit

Cargo.lock pins zbus 5.19.0. Its `connection/socket/mod.rs::receive_message`
reads the primary header, computes total length, checks the library's
128 MiB `message/header.rs::MAX_MESSAGE_SIZE`, then resizes the receive
Vec to that length before reading the rest. The blocking/async builders
provide a message-count queue setting (`max_queued`), not a DOC-P01
per-reply allocation limit. Checking `Message::data`, `Body::len`, or a
borrowed decoded string after receipt cannot undo the receive allocation.
The inherited AT-SPI state helper likewise decodes a Vec before validating
its shape. These are inspected source facts, not measured peak RSS or a
claim that any actual provider normally sends huge replies.

D0 design decision required: a reviewed bounded-receive facility in the
existing native provider layer, with connection/queue ownership, original
bus identity, exact native reply and scratch reservations, cancellation and
retirement. Prefer a supported library-level receive limit; a supervised
bounded helper would require explicit review of IPC, true drain, lifecycle,
privacy and resource accounting. Neither a post-decode length check nor
queue item count alone qualifies. Do not introduce another document queue,
custom D-Bus parser or unsupported bypass. Keep new live document content
acquisition disabled until a real bound is established. The isolated GIO
fixture is evidence only; it is not a substitute production transport.

## Actual shared-credit native fixture candidate

D0 decision 66e60f1db4fcab3d647d8528e598e56856bc698a permits this isolated
combination. `build-native-credit-review.sh` uses exact 0321f2cc source,
source-verified existing zbus/zvariant patches, and test-only includes
and dependency overrides in temporary source storage. No production
manifest, shared interface, dependency lockfile or workspace change.
`check-native-credit.sh` supplies each test with a separately supervised
private D-Bus daemon/peer and actual daemon-issued bus and unique sender
identity. The peer now has a fixture-only self-retirement method; its
independent disappearance and prior transport regressions passed.

The shared credit remains owned by AcquiredDocumentBytes throughout the
scoped acquisition. The transport receives a partition of its immutable
scratch allowance (16 KiB in this fixture; 8 KiB held aside for control
and non-frame costs, NOT a measured bound for those costs). Serialized
storage charges follow native Data backing owners. Scope close/drop
waits for those charges to reach zero before the parent can be accepted
or dropped; the independent fixture supervisor imposes a total deadline.
No new production budget. No claim this scopes arbitrary opaque native
allocations or remote provider work. The native revision property belongs
to the synthetic fixture, not a real AT-SPI revision API. Each range uses
a fresh scoped fixture connection, not an automatic production retry.

Four new opt-in end-to-end tests: full native 600000-scalar Unicode
coverage and forced shared acceptance retry; same-object native revision
change before return; retained real Data slice across shared cancellation
and serialized reservation pressure; original native provider retirement
while a retained reply remains charged. Exact test source and runner
are implemented; combined compilation and execution are NOT yet verified.
Cached lower-layer dependency tests and independent peer retirement passed.
Full metadata/handshake/decoded/ancillary/allocator peak accounting,
independent remote drain, and authoritative C1 production registration
remain open. The bounded transport candidate is not activated in runtime.

Earlier review 472adcbb failed the Windows structure gate because a
neutral test crate had a platform-specific cfg. Exact log confirmed
neutral_platform_cfg 1 vs required 0. Removed the unnecessary condition
on review-only successor bb5e8ad1 and added original-provider incarnation
and terminal tests. Exact Linux portable and workspace checks passed at
bb5e8ad1; remaining hosted checks pending at this checkpoint. An isolated
source-only local test build timed out after 180 s; no test pass inferred.
No further heavy local build under D0's current server policy. The
combined qualification is intended for a dedicated hosted review-only
job using this runner; common CI is unchanged.

## GTK large-field mutation diagnosis / inotify follow-up

`check-gtk-ranges.sh gtk-large-paragraph-mutation` now exercises the same
600000-scalar extent with a paragraph separator every 256 scalars. Actual
GTK3 indexed acquisition, all range samples and same-length mutation
passed at the original 2 s native call deadline. Sample range median
4.8 ms, maximum 4.9 ms (n=4, includes subprocess startup). Original
`gtk-large-mutation` single unbroken line still failed (median 4.9 ms,
max 5.9 ms before mutation; next CharacterCount timeout). Application
journal had committed but a post-mutation main-loop idle callback had
not run. Evidence isolates the workload shape and provider main-loop
responsiveness, not the exact GTK/Pango internal root cause. No timeout
increase or document truncation; original failure remains OPEN.

Independent read-only inotify recheck: EMFILE, 128 per-user instances,
115 parent-PID-1 session daemons each holding one inotify FD and five
socket FDs; 12 similar orphans without inotify. 127 orphaned daemons
have four established socket endpoints plus one listener; one daemon
has 21 established endpoints and a listener, associated with the actual
XFCE desktop. Aggregate peer process attribution found 127 gnome-keyring
endpoints, 256 D-Bus endpoints, 128 unidentified and the active desktop
services. These are not proven abandoned lab processes. No payloads or
credentials inspected, no process termination or kernel-limit changes.
Escalate to host owner/D0 for coordinated cleanup of identified leaked
sessions/keyrings or explicit temporary host limit mitigation. Cannot
safely fix host-global exhaustion from a single allocated lane by killing
all orphaned buses. Owned fixture launchers continue explicit cleanup.

## Actual GTK role/state and action effect capability

`check-gtk-ranges.sh gtk-action` tests only a runner-owned GTK3 application
on the existing isolated authenticated display and private bus. The probe
binds the original daemon ID and unique application sender to the spawned
application PID and current UID; navigates bounded child indexes; uses
numeric roles (button 43, protected password 40) and exactly two native
state words (DEFUNCT 6, ENABLED 8, SENSITIVE 24, VISIBLE 30, confirmed
against installed AT-SPI headers). The protected entry is skipped before
any name or text acquisition. The independently known one-shot fixture
button is checked immediately before one native action. The GTK callback
writes its own journal and disables itself; the native role remains the
same but the state is no longer eligible. A positive D-Bus action receipt
alone is not accepted as proof of effect. No second action is dispatched.
Both runs passed; ordinary GTK and WebKitGTK regressions rerun. This is
native protocol/fixture capability, not authoritative foreground,
composition, C1 registration, original-object revision or shared typed
command dispatch qualification. No active input or user desktop access.

## W3 subordinate lease review

Read W3-WEB 54ee4b07 scratch.rs without switching the approved 0321f2cc
fixture pin. Its DocumentCredit::scratch_pool moves the original CacheLease
into Arc<ScratchBacking>, and DocumentScratchPool::try_reserve produces
an Arc<DocumentScratchLease> with checked payload plus lease metadata,
nonblocking original-authority validation and exact final release. The
worker lease remains registered while the pool or any child survives.
This is the appropriate candidate for native lifetime overlap: replace
the isolated scoped-count subpartition with the actual shared pool only
after D0 pins it. The existing transport hook can carry a guard containing
the returned Arc; separately charge the Box wrapper/transport structures,
header/handshake/ancillary/decoded and control storage against that same
pool, not an additional budget. A pool handle itself retains the complete
original scratch reservation; close and drop the native owner's pool on
retirement and let actual last backing owner determine final release.
Validate original authority after returned reply and before acceptance;
map pool refusal to terminal native retirement, never implicit retry.
Independent wait_closed is a local revocation signal, not remote drain.
No new shared API, production adoption or pin change here. D0 combined
W2/W3 candidate 3a2cfd11 uses earlier W3 cbe8b4e3; 54ee4b07 needs separate
review. Exact combined native fixture CI still running at this checkpoint.

## First combined native qualification and deterministic delayed cancellation

Exact isolated review bd8d0a8f46b08aa4a8023b2d7fa4ffc35da68f5a,
run 47593894968, job 145907371963: all eight applicable hosted jobs
passed. Inspected the actual job log, not just the conclusion. Three
controlled-source tests passed (0.01 s aggregate); four opt-in native
tests each separately executed on disposable buses, all passed: full
600000-scalar Unicode and acceptance retry (0.98 s, 586 native ranges),
same-object revision (0.00 s rounded), retained storage across shared
cancel and aggregate pressure (0.00 s rounded), provider retirement
(0.03 s). Full test time is fixture wall time, not production acquisition
latency or a percentile. The strengthened scope-borrow/independent peer
exit review 68c57563 has a separate run 47594372970, still running at
this checkpoint. Do not conflate those exact revisions.

Added a fifth opt-in native test, native_shared_cancel_inflight. Its
synthetic peer mode 4 holds one reply until explicitly released rather
than relying on a scheduling race with a timer. A scoped native worker
issues one actual range call, while the original shared transaction
observes provider Pending=1 and terminates Cancelled. Shared cache
charge must remain unchanged and new credit must be denied. The peer
still reports pending before the explicit Release call. The original
reply then returns, exact sender and Unicode content are verified,
provider Pending=0 is independently queried, and native backing is
retained while the original shared charge remains. After final native
storage and scope drain the late page is rejected and the original
shared cache returns to zero. This tests actual in-flight revocation,
not an interruption of remote provider work or production C1 authority.
The manual-release protocol oracle independently passed on aiserver;
existing aggregate native dependency fixture passed against updated
peer. New combined Rust test requires exact hosted compile/execution;
no pass claimed for it yet. No budget, production transport, ABI or
active interception change. W3 subordinate scratch proposal remains
under D0 review; existing approved pin remains unchanged.

## Strengthened native scope qualification and typed C1 scalar fixture

Exact 68c57563 / run 47594372970 all eight applicable jobs passed.
Inspected native job 145909407743: 3 controlled tests passed and all four
native tests separately executed/pass; full native Unicode/retry 0.55 s,
retirement 0.03 s, independent supervisor confirmed original provider exit
and absence of its bus identity. This qualifies the scope-borrow revision,
not the later deterministic in-flight cancellation review 639db88a
(run 47595355286, running at checkpoint). No production adoption.

The new `native-command-review.rs` is included only in the temporary
exact-0321f2cc runtime contract-test module. It uses the existing C1
native owner, pending request discovery, typed role/name query and focus
route (one broker, no new queue). The independent synthetic D-Bus peer
now provides numeric button role and a harmless Name property. The test
pins native bus ID, unique owner, and fixture revision; verifies reply
sender, rechecks role before name, rejects names beyond 64 bytes, and
returns the actual native scalar facts via query_command. It verifies
same original request target/revision/generation, two retained charges
at delivery, one output callback and complete final broker drain. The
existing synthetic command fixture supplies registration and input;
these IDs are not independently discovered production C1 authority.
No hardware input or acoustic output. The patched per-frame ceiling is
used, not full aggregate command transport accounting. The name bound
is checked after native deserialization; no universal privacy/revision
proof. Independent GIO role/name/revision and existing frame fixture
passed locally. New typed Rust test requires hosted compile/execution;
no combined pass claimed. Production registration and actual shared
activation/dispatch remain open. D0 has not yet approved updated W3 pin.

## Native typed activation: receipt versus independently observed effect

The isolated exact-pin native command fixture now exercises the existing
C1 Activate command plan through the existing NativeOwner action method.
Two separate private-bus cases submit one synthetic explicit-reader chord,
verify original request object/revision and native sender/bus/fixture
revision, then call the fixture's one allowed default action. Both must
obtain an actual positive native receipt. The provider in the observed
case records one independent application journal entry; the receipt-only
case deliberately returns success without recording an effect. The first
must yield Completed, the second OutcomeUnknown; neither may redispatch.
The independent supervisor verifies the provider's ActionCalls property
is exactly one and the expected journal state. Both independent GIO
protocol oracles and prior aggregate transport regression passed locally.
Combined Rust activation tests await exact hosted execution. The existing
synthetic registration is not a real foreground authority grant; the
fixture journal is not a universal AT-SPI effect detector. No active
interception, production dispatch or dependency adoption.

## Approved subordinate scratch pin 62065fc8

D0 decision 9d460f995f57ed3b719676ace93a6aef7e755ed0 permits isolated
migration to 62065fc8cff060c7174cc7310ab471265203ae24. Prior exact
0321f2cc review refs and results remain preserved. In particular
639db88a run 47595355286 all eight applicable jobs passed, including
three controlled and five independently executed native tests; log
145911615120 confirms actual pending at cancellation, original late
reply, retained charge, stale acceptance rejection and final drain.
This is historical scoped ownership evidence, not new pool qualification.

The new fixture converts the original DocumentCredit scratch once
and supplies the actual DocumentScratchPool to native receive ownership.
Each patched zvariant Data backing guard contains an Arc of a genuine
DocumentScratchLease. There is no separate allocation counter or new
budget. The fixed 8192-byte control reservation and per-frame wrapper
allowance of 64 bytes come from the same existing 16 KiB scratch
reservation; actual frame bytes and shared estimated lease overhead are
charged before full frame allocation. The control lease is shared
with retained backing guards. These are conservative fixture allowances,
not verified bounds on all handshake/header/ancillary/decoded/queue
allocations or allocator rounding. No unqualified full-memory claim.

Normal native read closes/drains its local scope, revalidates the
original pool and credit and retries admission without rereading.
Pressure and parent-close tests deliberately retain actual native
Data slices/clones across owner/parent/pool drop; the original scratch
and worker registration must remain charged until last backing owner.
Transfer metadata is measured separately from scratch; final transaction
drop must drain all cache usage. Parent-close race uses a concurrent
reservation contender and independently acquired pre-close lease,
checks closure notification and denies post-close reservations and
new frames. This tests sampled validation and ownership, not atomic
allocation prevention against every interleaving. Cancellation during
a manually held native request now requires new late frame reservation
to fail; an independent fixture-only control connection observes remote
Pending=1 at cancel, releases the original reply, then verifies Pending=0.
It never acquires document content. Independent provider retirement
retains the actual native reply through shared retirement and owner drop.
Tests remain synthetic provider/registration, no user desktop access.

New review ref starts from approved pin and adds only Linux-owned test
files and the isolated hosted job. Its tracked okur-core/okur-runtime
trees remain exactly the approved pin; test-only includes and dependency
overrides are applied to temporary archived source by the runner.
No new checkout, common CI, manifest/lock change, production dependency
adoption or active interception. Formatting, shell syntax, diff integrity
and prior aggregate dependency regression pass on aiserver. New combined
Rust fixture requires hosted compilation/execution; no pass claimed yet.
Earlier typed C1 action candidate retains its own exact CI evidence.
GTK long-line mutation, inotify and full production authority remain open.

## GTK long-line size sweep and foreground lifetime seam

The default 600000-scalar fixture and native call setting are unchanged.
`ALLALOUD_FIXTURE_SCALARS=25000|100000|600000` with the existing
`gtk-large-mutation` mode permits a diagnostic extent sweep (multiples
of four, 4096..600000). Samples use the same scalar sequence and bounded
ranges at start/middle/end. On aiserver, 25000 and 100000 single-line
mutations passed; the 600000 single-line mutation again committed its
application journal but failed the next CharacterCount request, with
no post-mutation idle callback. From the fixture-owned process stat,
CPU time advanced 3.660 s over 3.664 s of observed failed-call wall
time. The gdbus requested timeout remains 2 s, but observed wall time
was longer; it is NOT a measured two-second end-to-end guarantee.
The paragraph-delimited 600000-scalar case and ordinary GTK check
passed again. This supports a CPU-intensive provider-side main-loop
stall, not a precise GTK/Pango internal diagnosis. No fix to third-party
GTK code is claimed. Do not increase timeout, truncate, silently retry
or restamp the returned result. Production recovery must revoke original
provider work, remain responsive and account for true ownership drain.

The current xa11y Linux event mapping drops raw StateChanged(defunct)
and PropertyChange(accessible-role/accessible-parent) before the public
KindFilter sees them; it does not subscribe to daemon NameOwnerChanged.
Its existing event subscription also uses distinct connections and the
launcher falls back to an unbounded session connection after builder
failure. A normalized-kind-only authority grant cannot establish
provider/object lifetime or privacy. Request D0 approval for a narrow
additive seam in the existing xa11y provider layer (no second transport):
content-free raw boundary notification before payload decode, verified
daemon-origin owner loss for the exact registered bus ID/unique sender,
raw role/parent/defunct/unknown state invalidation, explicit loss/error
retirement independent of blocked callback, and bounded identity/state/
role acquisition on the same verified provider connection. Do not expose
unbounded native strings or silently infer roles from snapshots. The
approved bounded receive dependency and aggregate metadata accounting
remain prerequisites. Bind native X11 focus and independently established
process/window incarnation off the input callback, treat application-set
window PID properties as hints rather than authority, retain unknown
composition/secure state as unsupported. Only original registered scope
and current revision may enter C1. Existing passive normalized revocation
remains fail-closed; no vendor/shared code modification in this checkpoint.

## Independent real X11/AT-SPI foreground observation

`check-gtk-ranges.sh gtk-focus` runs an isolated real GTK3 application
with two runner-owned top-level windows and ordinary/protected entries.
The application journals its own XIDs and changes its own focus on a
fixture signal. The independent probe obtains XGetInputFocus directly
from the private X server before and after AT-SPI queries; checks daemon
ID, original unique sender, actual sender PID and UID; enumerates only
bounded indexed children and numeric roles; observes ordinary focus,
protected focus, and return to ordinary focus. No protected text/name
is queried. The final identical sampled facts cannot restore the
fixture's earlier observation epoch. The probe then terminates only its
own fixture application and verifies the unique sender is absent while
the original daemon remains alive. Three consecutive runs passed;
ordinary GTK and native action regressions also passed.

This is independent native foreground/lifetime evidence, not production
C1 registration. The application-supplied XID journal is a fixture
oracle, not an independently established general X client process
incarnation. XRes headers/library are not available in this lab; no
assumed PID authority from X window properties. Polling cannot detect
unobserved A-B-A transitions. Need the previously requested narrow
raw native lifetime seam, event witness, independent window/client
identity and composition/security evidence before any positive grant.
No physical interception, key synthesis or production transport change.
The duplicated extent diagnostic helper in gtk_range_probe.py was
removed without changing the previous size sweep or deadlines.

## Authorized raw lifetime provider review

D0 66ad1450 authorizes the narrow additive passive xa11y interface.
The existing event module now exposes borrowed RawLifetime notifications:
all AT-SPI event headers conservatively invalidate (including unknown
state/defunct/role/parent) without decoding detail, arbitrary variant,
properties or a legacy snapshot. The bus-scoped unique-owner loss is
decoded only from the daemon's exact signal sender/interface/path/member,
with a small identity-only body allowance. The bus identity comes from
the daemon's GetId reply. Strict launcher selection resolves its original
unique name and checks reply sender; a failed selection does not fall back
to a session connection. The raw subscription starts its drain worker
before installing matches/registering; it never enqueues content-bearing
events or performs native acquisition in the callback. Stream end/error
notifies the independent loss callback before cleanup. Connection close
releases registration without blocking foreign deregistration/Ping calls.

The Linux passive owner uses this raw mode instead of the inherited
normalized snapshot-filter path. Every boundary disarms conservatively;
transport end disarms before notifying the owner, which retires the
existing session. No positive grant or activation. Individual unrelated
sender loss currently disarms too; there is no authoritative scoped
registration yet. The old diagnostic GetState-on-focus-hint path is
not invoked in this review candidate (it used a separate connection
and lacked bounded role/lifetime proof). Its historical filter tests
remain as regression evidence, not the production raw path.

New opt-in test drives 128 ordinary raw signals from a persistent
independent fixture sender (defunct, role, parent, unknown state), then
retires the exact sender and independently checks daemon owner absence.
Assertions include all 128 notifications, exact bus/sender/path, one
matching retirement and no normalized event or command. Existing
passive startup and actual bus loss tests exercise the changed owner.
Initial additive seam compiled against the current locked dependency.
Final integration C fixture syntax, Rust formatting, OpenSpec and diff
checks passed; final Rust/native execution requires hosted CI because
local available space dropped below 6 GiB. No claim of final tests
passing yet. A count limit of 32 on the existing zbus queue is NOT a
byte ceiling or proof against every event loss/pressure interleaving.
The identity-only header/body bounds are post-receive on the unmodified
dependency. The existing bounded-receive proposal must be qualified
and adopted by D0 before production authority; strict callback must
remain nonblocking. No new scheduler, transport stack, budget, hook,
shared-runtime edit or main merge.

## Atomic scratch correction follow-up

D0 66ad1450 accepts the 75666f82 native and C1 qualification (all eight
applicable hosted jobs passed) and approves isolated dc09f2af5f0670b5d8563754414ea9f21badbe7a.
The exact-pin runner defaults to the corrected shared revision and
explicitly allows only that revision and the previously approved
62065fc8. Historical branches and evidence unchanged. The atomic
follow-up runs only retained backing/pressure, parent-close/native
backing race (16 independently registered rounds), and cancellation
with remote pending/drain; unrelated already accepted Unicode/C1
milestones are not repeated. This exercises actual native storage with
the shared corrected atomic reservation/close word. Observed post-close
denial and pre-close ownership are required; not an atomic effect fence
for opaque foreign calls. No shared source changes on this lane.
New exact qualification pending.

Follow-up local execution: cached package rebuilt after free space
recovered; 20/20 unit tests and four native opt-ins passed. Exact raw
boundary test subsequently strengthened to hold a real synthetic native
range call while processing all 128 signals. Independently observes
Pending=1 before and after the boundary burst, then explicit release,
actual Pending=0 and provider exit; passed in 0.18s total fixture time.
This establishes independent processing under that controlled stall,
not arbitrary callback blocking or production pressure/loss coverage.
No protected or real desktop content queried. Inotify warning persists.

## Event-driven X11 focus and X client identity

The real GTK focus fixture now uses a separate, passive C Xlib witness
of server-generated FocusOut/FocusIn and DestroyNotify on its two
runner-owned windows. No keyboard events, grabs or input synthesis.
It observes A-to-B-to-A without intermediate focus polling; the
original sample is stale even when the final sampled facts match.
Checks process birth ticks and existing independent AT-SPI bus/PID/UID,
then independently observes both window destructions and original
provider exit while the daemon remains. The new ordinary focus test
passed twice on aiserver. Application-journal XIDs are still fixture
oracles, not general discovery/authority.

Strict gtk-focus-xres mode builds the same witness with libXRes and
uses private authenticated Xvfb. It requires XRes >= 1.2, exactly one
local client PID for each XID, matching independent daemon-issued
AT-SPI PID; no fallback to application window PID property or ordinary
mode. This is the native library's server-issued client PID facility
(see X.Org resource protocol v1.2 and at-spi2-core atspi-device-x11.c).
Aiserver lacks libXRes development package and Xvfb; no host package
installation. The strict mode needs hosted compile/run; not yet a
positive production identity qualification. General object-to-window
mapping, native event continuity/queue loss, PID namespaces and
composition/security still require proof. No shared or production
dependency change.

## GTK long-line rendering diagnostic

The original 600000-scalar unbroken line mutation failed again:
3.677 s observed wall, 3.670 s provider CPU, no idle callback.
An optional eu-stack symbol-only diagnostic AFTER the failed call,
bound to the fixture-owned PID/UID/process birth, sampled the main
thread in pango_renderer_set_alpha / pango_renderer_draw_layout_line /
gtk_text_layout_draw / gtk_container_propagate_draw (incomplete
unwind, GTK 3.24.49 / Pango library 1.56.3). No core, raw addresses,
or user process data collected. Supports expensive drawing as part
of this particular stall; does not prove exact internal cause.

Added layout-only comparison gtk-large-wrapped-mutation (GTK_WRAP_CHAR).
Same full text, Unicode samples, extent and mutation/deadline; also
failed, 4.512 s wall / 4.500 s CPU, no idle. No successful mitigation
claimed. Preserve original and wrapped failures; earlier paragraph
case is not a correction for arbitrary document content. AllAloud
must remain responsive and revoke stale work even when third-party
provider rendering is slow. Actual GTK/Pango upstream correction
and independent resource retirement remain outstanding.

## Original registry incarnation and alias loss

The raw passive subscription binds the registry's unique D-Bus owner
before registration; each RegisterEvent request targets that exact
unique name and its receipt sender is verified. After installing
matches and registering, the daemon's GetNameOwner must still report
the original registry. No replacement registration or fallback.
An exact daemon-origin unique-name loss for the registry, loss/change
of its well-known registration alias even if the old client survives,
or an uncertain raw notification terminates the passive subscription.
The existing independent transport-loss callback disarms and retires
the passive owner. Other application owner losses remain conservative
boundary invalidations. The borrowed raw callback stays content-free.

Local locked Linux package 20/20 unit tests passed. Disposable native
supervisor check-bus-loss.sh <binary> registry terminates only the
runner-owned actual registry and verifies original unique name absent
while original daemon ID survives; passive owner retires and drains.
registry-alias mode uses an opt-in fixture-only registry interface
on the existing private launcher shim, releases only its own alias,
and verifies the original unique name is still present while the
registry alias is absent; passive owner retires and drains. Both new
cases observed retirement in 50ms including supervisor delay; whole
bus loss 25ms. These are individual fixture measurements, not hard
latency bounds. Existing passive and raw pending-call tests rerun.
This is a narrow existing-provider review change, not positive
registration or fully bounded native receive. There remains no
qualified event-continuity proof through an arbitrary stalled receiver,
same-owner scalar registration, general object/window identity or
composition/security proof. No production adoption or shared change.

## Same-owner content-free scalar observation

The existing raw lifetime provider now also offers an additive
PassiveObservationOwner for independent registration evidence.
It owns the original subscription and a handle to the SAME connection,
not another provider connection. The lifetime worker advances a
checked observation epoch before notifying the passive callback and
marks terminal loss independently. An exclusive mutable borrow permits
one scalar observation at a time; returned evidence borrows the
original owner and source strings, and is_current checks the original
observed epoch and terminal flag. No positive C1 grant, native action,
or automatic retry. Existing production passive path still uses the
subscription-only API.

The candidate requires the exact original bus ID, a unique sender,
bounded object path, exact daemon-sender PID/UID replies, exact
provider-sender numeric role and state replies, and role/credentials
rechecks. Only scalar numeric facts, no Name, Value or Text. State
body must be exactly 12 serialized bytes (array header and two u32s),
with matching signature and no attached FDs before decode. These are
post-receive shape checks, not complete transport memory bounds.
Observed raw boundary/terminal loss invalidates an old sample; an
unchanged sample cannot prove that all native events were delivered
or that there is no race with a later native effect. It remains a
sampled witness, not a foreground/IME/security or object-incarnation
grant. Independent X11 mapping and production registration still
require review.

Local locked package 20/20 unit tests passed. Private native fixture
verified wrong bus and well-known alias rejection, actual PID/UID,
role and two state words, and invalidated the original sample after
128 independent raw events. Existing passive startup/prefilter and
independently pending native-call revocation tests passed. Subsequent
MSRV-preserving scoped compiler deprecation annotation and removal
of unused fixture mode require exact hosted confirmation. No production
dependency adoption, shared API change or additional budget.

### Scalar consistency and in-flight boundary rejection

Same-connection scalar evidence now rechecks state as well as role
and daemon credentials. The state decoder requires the exact
two-word native body; one and three state words fail before decode.
The controlled independent peer can return different focus state
on its second GetState without emitting a notification; the original
sample is rejected, not silently updated. A separate mode holds a
real GetState reply and emits one raw boundary from the exact original
sender/path. Independent fixture supervisor waits until the raw
callback observed the boundary, confirms Pending=1, releases the
reply and confirms Pending=0. Original observation is rejected.
Provider StateCalls independently verifies one read for each invalid
extent/held reply, two for the silent state transition. A fresh owner
can then obtain a distinct sampled observation after remote drain.
All these new negative cases passed on aiserver, along with 20/20
unit tests and existing passive integration cases. This is sampled
consistency and observed-boundary rejection, not atomic native effect
fencing or complete event continuity. No positive C1 registration.

## Linked real GTK scalar observations and actual stall recovery

The original same-connection Rust observation owner is now tested
inside the independent real GTK/X11 focus fixture. A private launcher
shim selects the exact fixture accessibility daemon; the Rust process
has no DISPLAY and never reads content or acquires input. It samples
ordinary role/state/credentials, then the independent X11 witness
observes the actual transition to the protected window. The Rust
owner must observe an original-source raw boundary and mark its
original sample stale. A distinct sampled observation on that same
owner checks protected numeric role/state; X11 and GIO supervisor
verify the protected foreground and original process birth. No positive
C1 grant. The initial test rejected a sample during startup event
activity, as designed; the fixture now waits for a bounded 250ms quiet
setup interval before starting NEW observations, not retrying failed
acquisitions. Combined local execution passes (Rust test 0.94s).
Strict XRes combined hosted test pending; fixture window IDs still
come from its application journal, not general object/window mapping.

On a native scalar acquisition failure the original observation
owner now becomes terminal before closing its exact connection.
Identity-input rejection does not start native work. No retry or
reuse of a failed owner. Existing synthetic negative test independently
verifies no added state calls on reuse. This is local retirement,
not cancellation of opaque provider work.

The gtk-large-recovery mode preserves the actual GTK3 600000-scalar
unbroken line, unchanged mutation and independent requested 2s
CharacterCount timeout. Starts the real Rust observation owner before
mutation, then independently observes mutation commit and provider
stall. On aiserver the original count failed (3.647s observed wall,
3.640s provider CPU, no idle); original Rust scalar observation
failed and owner retired in 1.000625s, no redispatch. Both the
original provider unique name and daemon survived. This passes the
local failure-recovery assertion, NOT the original GTK mutation
acceptance case or remote provider drain. Original failing mode
unchanged; recovery mode is a separate assertion that requires the
stall to reproduce, so it is not a universal hosted workload.
Exact final local batch: 20/20 unit tests, real foreground, real stall
recovery and all five native passive checks pass. No new local target.

## Bounded receive primary header

The additive source-verified header-zbus patch keeps the bounded
receive's primary 16-byte header inline in the receive future,
including bytes left over from handshake. The full frame Vec starts
empty and is allocated only after the existing exact size/limit and
shared reservation checks; no separate heap header or header-to-frame
reallocation. Default unbounded read path retains its original
algorithm. Existing fixed frame metadata and original control
reservation remain; this does not bound handshake reallocations,
ancillary/native dynamic decoding, async future/queue metadata,
allocator rounding, outbound storage or provider memory. Patch
hash/reapplication and fixture syntax checked. New exact hosted test
requires oversized-frame refusal, owner retirement, retained original
backing through final release and fresh distinct test registration,
plus affected pressure and in-flight cancellation tests. No production
dependency change.
