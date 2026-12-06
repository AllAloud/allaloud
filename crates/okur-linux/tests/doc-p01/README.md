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
