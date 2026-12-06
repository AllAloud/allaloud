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
