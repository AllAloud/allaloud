# DOC-P01 — opt-in zbus bounded receive proposal (W1-LINUX)

Binding D0 review: be6d9c9cd3b0045571d4953d77cc59b002bfe28f.
Shared fixture pin: 0321f2cc5f6b34b177c1a224b1579d0b077c66b8.
Status: isolated compile-checked dependency proposal; not adopted or
production-qualified. No changes to workspace Cargo.toml/Cargo.lock,
registry source cache, existing provider, or shared ABI.

## What was implemented

`preallocation-limit.patch` targets exact zbus 5.19.0 files verified by
`source.sha256`. The additive blocking and async builder option restricts
standard Unix-address bus connections. Custom sockets, peer-to-peer,
non-Unix targets and descriptor negotiation are excluded. The standard
socket reader parses the existing primary header, performs checked total
frame-length arithmetic including header and alignment, checks the opt-in
ceiling before receive-vector reservation or resize, and returns
ExcessData on rejection. The rejected suffix is not reused as a frame.
The existing reader propagates the failure and stops. The prototype also
limits the handshake read buffer and the Hello frame, and rejects
unexpected received descriptors. The default builder remains unchanged
apart from checked arithmetic. Actual descriptor ancillary allocations
and malformed handshake behavior need separate review.

This is a *per-frame preallocation* facility, not a proof of bounded
aggregate retained allocation. The 4096-byte experimental ceiling is a
fixture choice, not a new production budget or a new protocol maximum.
`try_reserve_exact` avoids geometric Vec growth for the bounded receive
path; allocator rounding, header decode, native scratch, handshake copies
and all other allocations are not qualified by it.

## Reproduce independently

From the existing allocated Linux worktree, with the cached registry
sources and Rust toolchain on PATH:

    bash crates/okur-linux/tests/doc-p01/zbus-proposal/build-proposal.sh

The runner checks disk/build headroom, copies only the small dependency
source into temporary worktree target storage, verifies original files,
applies the patch without fuzz, and builds an isolated Cargo workspace
using a copy of the repository lockfile. No dependency source cache or
workspace manifest is edited. The test uses the existing independent GIO
peer on a new disposable bus. It cannot intentionally access an existing
user desktop. `check-frame.sh <binary>` reruns only the isolated live test.

Aiserver observed: compiled successfully with offline cached dependencies,
normal native frame 2373 bytes (body 2309), exact sender verified, oversized
8192-byte fixture text rejected by framing, subsequent normal call on
retired reader failed, explicit close independently removed the original
client's bus name, explicitly new connection used a different name and
normal read passed. A benign fixture signal was delivered, and an
oversized synthetic signal was rejected by the same receive limit. These
are actual protocol outcomes on a private bus, not peak allocation/RSS
measurements or independent proof of all protocol variants. Build dir
1015 MiB within 1.5 GiB allocation; inotify warning unchanged. Exact
patch was reapplied to pristine local sources and compared byte-for-byte
against the compiled patched files.

## Proposed aggregate ownership contract for D0 review

Per-frame caps alone cannot satisfy DOC-P01. zbus Message::Inner is Arc
owned; Message::body produces a Data slice plus Message clone; the public
Message::data and Body::data APIs expose cloneable zvariant::Data, whose
own Arc<Inner> owns the serialized bytes. A lease placed only on Message
can be released before a cloned Data or slice is dropped. A frame-count
queue limit also does not account for active receive, concurrent replies,
multiple match streams, error ownership, header decode or decoded copies.

Propose a reviewed additive backing-storage ownership hook in the existing
zbus/zvariant receive path (not another document queue). An aggregate
receive sub-allocation is backed by existing shared scratch/ingress
reservations, not new independent memory. The owner supplies the bounded
allowance before connecting/receiving; admission before allocating a
frame includes checked header/body/padding capacity and metadata. A
non-cloneable allocation charge must travel with the underlying serialized
Data storage until its final Arc owner disappears. Aliases/slices share
one charge; actual copies and decoded values charge separately. If the
upstream dependency cannot expose a safe backing-storage lease, restrict
access to a reviewed private provider-owned connection with mechanically
bounded message lifetimes or return Unsupported. Never infer a bound
from max_queued alone. The optional hook design needs zvariant review and
must not silently allow arbitrary Data extraction in the bounded mode.

Reserve and validate independent control headroom from existing limits;
include handshake buffers, ancillary descriptors and allocations,
partial receive, signals, header/QuickFields decode, pending calls,
broadcast queue metadata, all live clones, reply conversion and teardown.
Bound count of registered streams/pending calls separately; use one
registered native owner and one outstanding document request per current
lease initially. This is an accounting sub-allocation, not a second
semantic transport or scheduler. Nonblocking reserve failure must retire
or defer according to original credit/lifecycle contract, never consume
an unread rejected suffix or retry using fresh authority. Existing zbus
SocketReader error broadcast can wait for a full subscriber queue; a
production design needs terminal notification/close independent of held
consumers and all error broadcasts, with exact drain evidence. Explicit
owner close in this fixture is not that general guarantee.

For the approved W3 fixture interface: preserve original C1 transfer key,
sequence, continuation and owner-bound range. Use the consumer-issued
DocumentCredit and reserve_page_with_scratch; pre/post-call validate,
strict UnicodeScalar extent and UTF-8 offsets, allocate_bytes and
set_reply_len only for initialized bounded bytes, accept_bytes retry
without advancing native continuation. Never derive native revision from
counts/path. Do not publish after cancellation, even when the native call
returns successfully. A local frame rejection/call cancellation/connection
close releases local ownership only; remote provider work can continue
(as established by cb2439fa). Keep remote work quarantined under the
approved owner ledger and bound replacements; no automatic retry.

Next required qualification before production: actual aggregate backing
storage lease implementation and D0 approval, exact memory/capacity
instrumentation incl. allocator/RSS distinction, held consumers and
cloned/sliced data, multiple reply/signal interleavings, malformed or
unsupported reply and descriptor/handshake boundaries, independent
terminal notification under pressure, native owner retirement, original
sender/lifetime/revision registration, shared credit/terminal fixture
integration, supported actual providers. Existing GTK large mutation
failure, inotify exhaustion, Qt/browser matrix remain open. No active
input, document activation, budget increases or truncation.

## Aggregate serialized backing-store proposal (successor)

`aggregate-zbus.patch` is applied after `preallocation-limit.patch`;
`aggregate-zvariant.patch` is a narrow additive extension to the exact
existing zvariant 5.15.0 dependency. Both deltas are source-hash verified,
apply with zero fuzz, and are isolated from the production workspace.
Run the complete dependency proposal with:

    bash crates/okur-linux/tests/doc-p01/zbus-proposal/build-proposal.sh aggregate

The zbus builder takes an opt-in caller-provided nonblocking
`ReceiveStorageReservation`. The receive path computes the whole frame
length (including headers/padding), obtains the reservation before
reserving or resizing the complete frame Vec, and moves a noncloneable
storage guard into zvariant's actual Arc-owned backing `Data::Inner`.
Its guard field drops after serialized bytes. A cloned or sliced Data
retains the original backing charge after Message and Body disappear.
Error paths retain the local guard until after the frame Vec is dropped.
Reported Vec capacity is checked against the reserved frame length.
The initial fixed-size header and handshake buffers are still separate
scratch requirements. The fixture's atomic 8192-byte allowance is a
synthetic stand-in for shared scratch, not a second production budget.

The bounded SocketReader path uses nonblocking existing broadcast
operations: full queue or overflow triggers explicit retirement, not an
await on a held subscriber. On error it marks socket closed, wakes the
independent closed-event listeners, fails pending calls, attempts error
broadcast without waiting, then closes subscriber channels. A full
subscriber may see closure rather than the error item; terminal status
must be observed independently. Explicit owner socket close remains
required; local closed status is not remote provider completion.
No change to default non-bounded connections' delivery behavior.

### Native evidence

- Ordinary 2373-byte reply and original sender verification, oversized
  response and signal rejection, explicit bus identity retirement: PASS.
- Retain a Body Data slice and clone, drop Message/Body/first slice,
  retain two further replies. Exactly 7119 serialized bytes stay charged;
  fourth reply rejected at 8192-byte allowance. Client close does not
  release retained bytes. Drop two replies, then final Data clone:
  zero live bytes, acquired and released counts equal. PASS.
- Four concurrent outstanding native fixture calls, one shared allowance,
  exactly three retained replies and one rejection, 7119-byte peak,
  zero final serialized charges. PASS on three consecutive runs.
- Hold a one-slot signal subscriber without draining; send two ordinary
  fixture signals, independently observe terminal notification, close
  connection, release held subscriber, verify all guards drain. PASS
  on three consecutive runs. The enclosing fixture enforces 15 s total
  deadline; not a measured p95 or a general queue-fairness guarantee.

Offline compile and live tests passed. Both aggregate patches were
reapplied to pristine source copies and compared with compiled patched
files. No workspace dependency/lockfile changes. A separate source
proposal is needed for production adoption only after D0 reviews the
ownership API, error semantics and full accounting. The initial
isolated compile emitted a deprecated atomic-method warning in the
fixture, corrected to try_update and recompiled. The final native
fixture run used the corrected drop-order/capacity checks.

### Precise limits of the current proposal

Serialized wire backing bytes now have actual lifetime accounting in the
isolated dependency candidate. This is not yet aggregate native memory
qualification: allocator rounding, backing Arc/Box metadata, initial
header, handshake copies, ancillary receive buffers, decoded signature
and header objects, error conversion, queues, stream registrations and
pending call metadata remain to be reserved and measured. Borrowed
serialized storage is not equivalent to bounded decoded values. Full
consumer closure does not forcibly remove every outstanding OS/provider
object; remote work remains separately quarantined. The existing reply
routing precedes broadcast delivery, so a consumer must also enforce
original transaction cancellation/terminal authority after return;
production publication is disabled. No claim of preallocation bound for
all unsupported/malformed protocol shapes or all actual providers.

For shared integration, the fixture reservation hook is not itself a
DocumentCredit. An eventual reviewed adapter must derive its suballowance
from the original consumer-owned scratch lease and keep that exact lease
alive until final backing/decoded storage release. The approved 0321f2cc
credit is noncloneable and allocate_bytes consumes it. One possible
owner protocol is to hold it in the native owner while the borrowed
serialized reply is copied into its reserved destination, retire/drain
all receive guards before moving the credit into AcquiredDocumentBytes,
then set_reply_len and validate. This must not release the shared scratch
lease while a clone, queued reply or owner connection still retains it;
if overlapping retained storage is required, D0/W3 must approve a
mechanically charged subordinate lease. No native credit integration or
new shared ABI is claimed. Complete DOC-P01 remains gated.

## Fixed backing layout accounting follow-up

The approved dc09f2af atomic scratch correction passed its targeted
actual native job (7b5df04d, run 47600467958, job 145927259825).
The job log shows retained backing pressure sampled 15791/16112 B,
16 independent native parent-close/reservation race rounds and
independently pending cancellation/remote drain with refused late
receive. Original 16384 B scratch survived final backing ownership;
zero after release. Standard workflow completion still pending at
inspection. This is prior fixed-64-byte fixture allowance evidence.

New additive layout-zbus.patch and layout-zvariant.patch provide
read-only layout-size diagnostics for the actual compiled inline
Message::Inner and guarded Data::Inner types. Source hashes verify
the exact post-aggregate sources; both deltas apply without fuzz.
The native shared-credit fixture now reserves serialized frame bytes
PLUS both actual inline sizes, sizeof(Guard) and the previous
64-byte additional allowance from the same DocumentScratchPool.
This charges the known fixed backing metadata before allocating the
full frame; guard lifetime still follows the final Data owner.
It conservatively retains the Message portion even if a Data slice
alone survives. No second budget, no changed native queue, no
production dependency adoption. New pressure output records the
fixed charge and sampled pool usage; compile/run pending hosted.

IMPORTANT: size_of is not allocator usable-size, nor a peak memory
bound. The 64-byte extra allowance does not establish Arc internals
or allocator rounding. 8192-byte control reservation remains an
unqualified fixture allowance: pre-frame primary header storage,
handshake recv buffer/scratch/commands, transient reallocations,
Unix ancillary storage, dynamic Signature/Fields/QuickFields
children and header conversion, pending requests/outgoing messages,
queue slots/match rules/error ownership and connection/executor
metadata still require explicit bounded accounting. Decoded values
and native provider-owned memory are separate. Do not claim full
native accounting from this change. All source/lock/adoption
decisions remain with D0.

The additive header-zbus.patch (exact post-layout source SHA verified,
zero-fuzz reapplication) removes the temporary heap primary header
in bounded mode. Inline 16-byte receive-future storage handles the
header, then the original shared reserve precedes one full frame
allocation. Handshake leftovers retain their original buffer. The
legacy default path retains the old allocation algorithm. New
native header refusal/recovery fixture verifies oversized frame
rejection and original owner retirement, existing slice's original
charge retained, final drain, then distinct fresh test registration.
New exact compile/run pending. This narrows peak frame allocation
accounting; no full allocator, dynamic metadata, queue, ancillary,
handshake, executor or provider-memory proof and no production adoption.

## Actual requested-layout heap diagnostic

The isolated exact-pin test binary can run a process-wide Rust
System allocator observer, with the original allocator delegated
unchanged. It records requested live/peak layout bytes and allocation
operation counts through actual shared-scratch transport construction,
bounded receive, borrowed Unicode decoding, retained backing, close
and final shared drain. It is not a resource-admission mechanism and
does not authorize increasing the original cache or scratch allowance.
The diagnostic reports whether sampled peak delta exceeds the
original 16 KiB scratch reservation, rather than hiding a discrepancy
or claiming that a successful diagnostic is a memory-bound pass.
The measurement includes Rust test/runtime/executor activity and
has concurrent sampling limitations; excludes allocator rounding,
internal realloc transient peaks, C/native/OS/provider memory.
Independent standalone allocation/reallocation/peak/final-release
observer test passed on aiserver. Actual exact-pin native measurement
requires hosted compilation and execution. Use the result to establish
whether control/executor allocations require separate same-ledger
connection-lifetime ownership, coordinated with D0/W3; no unapproved
new shared API or allowance. Historical exact evidence remains intact.

## D0-authorized isolated connection/control lifetime proposal

D0 a8506006 independently accepted consolidated d7292328 (all nine
applicable jobs) and exact heap ca4cb243 (all eight applicable jobs).
The process-wide requested-layout measurement: baseline 79530,
connected 152686, setup peak 170388, retained 156656, closed with slice
147874, drained 144789, peak delta 90858, 272 allocation calls.
Original scratch 16384, shared final zero. Neither exclusive transport
attribution nor native allocator peak proof; residual heap does not
prove a leak. Existing page scratch is not a complete control allowance.

The new isolated adapter reserves an experimental 128 KiB control
capacity plus inline lease metadata from the EXISTING CacheBudget
before calling the builder, with the original TransferState retained.
This is a provisional capacity experiment, NOT an established bound
or a new global budget. It is separate from the unchanged 16 KiB page
scratch. The temporary exact-pin archived runtime adds a test-only
one-shot ownership flag to the existing registered source records;
sources of the same provider incarnation share it. Original provider
identity/generation/epoch and exact page credit are checked. Duplicate
same-provider ownership and wrong page credit are denied. After the
last owner drains, original registration cannot be silently reused.
No tracked shared source/public API change; W3/C1 must review and own
the production provider-lifetime registration mechanism.

Source-verified control-zbus.patch holds an already acquired guard
through actual builder construction, ConnectionInner last field,
the existing internal executor driver and per-frame backing guards.
No separate task or transport. The unconfigured path has no guard
and retains existing default behavior. This proposal explicitly
charges the known connection lifetime, but does NOT enforce all
actual dynamic allocator requests against 128 KiB. The original
per-page pool is still held by the bounded reader; a persistent
multi-page owner with a distinct control-frame allowance and
independent lifecycle delivery is not yet implemented. Need real
capacity attribution and preallocation accounting for handshake,
outgoing messages, pending calls, dynamic header/decoded metadata,
ancillary and queue/executor allocations, allocator rounding and
opaque native allocations; measured diagnostic remains process-wide.

Targeted hosted cases: same-ledger pressure refusal before construction,
wrong credit, cross-source same-provider exclusion, retained actual
Connection clone independently holding control after page scratch
drains; actual missing private socket construction failure and
retained native Data slice; three repeated two-connection rounds
with separate independently supervised GIO providers on one cache
ledger, cancellation isolation and final shared drain; ordinary
unconfigured builder compatibility. All source hashes and zero-fuzz
reapplication, C syntax and runner Python/shell syntax verified.
New combined compile/run not yet executed. No production adoption.

Exact ec95929c / 47613337893 native job145967801299 passed all four
connection-control cases. Single connection charge131304 B, scratch
16384 B, observed requested-layout baseline80158 / setup peak171128 /
retained157292 / drained140900. Three repeated two-provider rounds:
shared charge295376 B each, peak184715; baseline80682 then141432 and
141432, drain140504/140651/140504, shared final0 every round.
Requested-layout measurements are process-wide, not precise per-owner
attribution. Default path and actual retained Connection and Data
lifetime tests passed; no complete allocation bound claimed.

Successor corrects cloned-control-lease reuse: exactly one construction
attempt can be claimed even if the caller retains multiple Arcs;
failed construction also consumes the attempt. No duplicate builder
execution on a single charge. Adds source-verified queue-zbus.patch:
the guarded path directly constructs its requested initial main queue
instead of allocating DEFAULT_MAX_QUEUED=64 then reducing the logical
capacity. Guarded initial count must be 1..64; the fixture selects one.
The new diagnostic exposes the count passed to the queue constructor,
not actual allocator capacity. Unconfigured default path retains 64
initial slots, including old unguarded explicit one-slot configuration
behavior. Exact patch reapplication passed. Successor native cases
verify the single-use and constructor-count behavior. This does not
bound all dynamic subscriptions, future queue growth or allocator
overhead, and is not production dependency adoption.

## Independent signal backing within the connection reservation

The additive signal-zbus.patch passes the already checked primary
header message type to a backward-compatible typed reservation
callback before full-frame allocation. A type is not sender or
semantic authority. Existing callback implementations default to the
same reservation behavior. The isolated connection adapter carves
16KiB out of its existing experimental 128KiB control capacity for
signal backing, with checked atomic subordinate allocation and final
Data-owner release. The remaining provisional control capacity is
112KiB; no global or page allowance increase. Non-signal replies still
require page scratch. Existing bounded receive terminal-on-pressure
behavior remains; no separate transport, queue or scheduler.

New independently supervised private fixture: hold actual native
document backing, exhaust remaining page scratch (even one-byte
subordinate reservation denied), issue one actual native StateChanged
signal from the exact original provider, verify sender/path/member
and unchanged page usage on the same connection, retain signal Data
through original transfer retirement and page drain. Final signal
owner releases remaining original control lease. Source SHA checks
and zero-fuzz reapplication, C syntax, fmt/diff/OpenSpec passed.
Native compile/run pending. This is limited isolated signal backing,
not complete control-frame classification, event-driven production
revocation or arbitrary congestion proof. Header type alone does not
distinguish benign/malformed/foreign signals; an oversized/overflowing
frame or delivery failure remains terminal. Persistent control replies
and actual per-page handoff still require shared-interface review.

## Persistent same-transfer page handoff (isolated)

Exact ec95929c and 22d6d506 connection-control reviews both completed
all eight applicable hosted CI jobs. In 22d6d506 the actual single
charge131312 B, process-wide baseline80166/peak163616 (delta83450),
connected145770, retained149748, drained140444, shared final0.
Prior peak delta90970 B, observed reduction7520 B (~8.3%); not
controlled attribution of every allocation. Repeated two-provider
peak169659 vs prior184715; shared final0. Single-use and default
queue assertions passed in the exact native job.

New isolated persistent adapter uses one original control lease,
one connection and existing shared Cursor/acceptance path. The
reader owns a routing cell for at most one exact original page
pool, not a permanent clone of the first page. Before acquisition
the existing noncloneable credit is validated against the original
TransferState. Page pool detached only after actual backing usage
reaches zero under the routing lock; old native backing never
transferred to another credit. Checked signal-type storage remains
in the connection reservation while no page attached; non-signal
receipt without a pool fails closed. Acquisition failure retires
the original connection, including failure after preparation.
No second cursor/transport/queue, no new budget. The fixture
uses only sequential requests, not a production demultiplexer;
arbitrary delayed replies require independent pending-call
correlation and event continuity before production adoption.

Targeted native test uses the same unique client name across three
accepted Unicode pages, one actual read per page, original Busy
retry without advancement or reacquisition, scratch drain between
pages, then independent provider revision change rejecting the
next page without another GetText or cursor advancement, terminal
retirement and final shared release. Exact compile/run pending.
All shared-source changes remain temporary fixture additions;
no production dependency adoption or positive authority.

The independent signal backing native job145972009638 at 91b0a196
passed the actual exact-source signal-under-exhausted-page-pool
test, including independent page release and final control release.
Standard Windows/macOS-neutral jobs remained running at inspection.

A targeted persistent successor adds an opt-in fixture event consumer
to the original connection while its first page credit is attached.
It uses the existing zbus single-slot matched stream and original
shared transaction terminal commit fence; there is no second native
transport or application event queue. After native backing drains,
the test deliberately retains the exact acquired Busy page with no
attached page pool. Independently emitted native StateChanged must
arrive from the original sender/path/interface, not merely a stream
failure (separate exact-source assertion). The observer terminates
the original shared transaction, closes its original connection,
and retains the original control charge until its actual owners
drain. The Busy retry must reject, with zero advancement or reread.
Stream loss/uncertain notification also retires; no positive grant.
This isolated observer uses one test worker thread, not a production
scheduler; its stack/metadata and general daemon/registry event
coverage are not comprehensively qualified. Existing native lifetime
interface remains authoritative for production review. New exact
native compile/run pending; no full event continuity or allocation
enforcement claim.

The exact independent signal review 91b0a196 has completed all eight
applicable jobs successfully. Exact persistent page handoff 73a55581
native job145974293075 passed: three native pages on original connection
and cursor, Busy preserves acquired page without reread, page backing
drains between pages, changed revision rejects next acquisition
before GetText or cursor advance, final control drain. Remaining
standard Windows job was still running at initial inspection.

The persistent in-flight successor targets a different boundary:
first native page accepted and released, second original page call
actually pending at the peer, independent control supervisor emits
one exact-source native lifecycle event. The original event consumer
must commit terminal and close the same acquisition connection;
local acquisition returns before remote Release is permitted. The
supervisor requires exact original boundary observation, Pending=1
after local return, then Release and Pending=0. The outer process
supervisor independently checks original provider still alive and
Pending=0. No new credit, accepted reply, reread or cursor advance;
original shared ownership drains. This does not assert opaque remote
memory cancellation or complete native allocator bounds. The new
test is separately selected to avoid repeating already qualified
handoff. Source checks passed; exact hosted compile/run pending.
