# Native dependency and production integration acceptance gates

Exact zbus 5.19.0, zvariant 5.15.0 source and approved W3
d9f4da66 interfaces reviewed. The existing provisional 112 KiB
storage / 16 KiB control partitions are not a comprehensive native
allocation bound. The shared ledger measures reservations; the
test allocator measures process-wide requested Rust heap layouts,
not per-owner usable allocator size, thread stacks, native C/kernel
storage, or remote provider memory.

## Allocation ownership inventory

| Actual owner/path | Current evidence | Required before adoption |
|---|---|---|
| Serialized incoming frame and final Data owner | Checked frame extent; preallocation page/control lease; clones/slices retain original | Actual allocator capacity and all wrapper/header allocations; failure and multiple simultaneous owners |
| Handshake common.rs | Bounded incoming handshake extent in experimental patch | Outgoing command buffers, recv capacity/realloc and parsed command storage before allocation |
| Unix ancillary receive | FD negotiation disabled and bounded wrapper rejects descriptors | Native fd_recvmsg allocates descriptor vector before wrapper refusal; account or eliminate before adoption |
| Connection builder/inner, executor, observer | Original storage/teardown lease retained through driver and observer | Actual heap capacity and native stack mappings; existing worker stack is NOT measured by Rust GlobalAlloc. Explicit common accounting policy required, no hidden extra budget |
| Main receive queue | Guarded initial one-slot construction, native qualified | Dynamic matched queues and listener metadata, actual queue backing, aggregate growth |
| Pending calls and outgoing serialization | Existing dependency serial map; exact sender and scalar/string envelope | Pending map/reply channels, outbound message builder allocations, error payload ownership, cancellation and late reply correlation |
| Terminal failure | Original common retirement capability and real native close/join/drain | Notify/tracing, error cloning, close and actual final native backing. See teardown-zbus.patch below |
| Original page traversal and publication | Exact page credit, Busy retains same acquisition, shared ledger drain | General object/tree provider identity and native refetch; actual traversal storage |
| External provider and OS | Independently checked remote pending work drain in controlled fixture | Do not claim native allocator controls opaque application memory or kernel buffers; separate bounded-work/health policy |

Source inspection: zbus connection/builder.rs start_internal_executor
spawns its existing driver without an explicit stack size; the
fixture observer also uses the default thread stack. Neither is
counted in the requested-layout heap diagnostic. A small
provisional heap reservation cannot justify a physical memory
ceiling. Do not blindly shrink thread stacks or enlarge existing
budgets. Coordinate an explicit common allocation metric and owner
policy with W3/D0; qualify capacity and concurrency under original
global/active-provider ceilings. Unknown paths remain ineligible.

The proposed teardown-zbus.patch transfers the already allocated
pending-call HashMap out of its original terminal mutex via
mem::take, avoiding the temporary Vec of reply senders. All
notifications remain outside that mutex, and the recorded first
terminal error is retained for subsequent registrations. Exact
source SHA and zero-fuzz reapplication verified. Includes a
dependency unit regression for multiple original pending callers,
repeat terminal failure and later registration. This is a
source-only dependency proposal, not yet compiled or applied to
the qualified fixture runner; Error::Failure(String) clone and
notification internals still allocate. It does NOT prove
allocation-free teardown or alter serial correlation.

## Staged production adapter integration

The actual existing AtspiEventSource::start selects the passive
owner when command admission is present. It refuses an existing or
retired passive owner; no legacy fallback in shared mode.
PassiveAtspi currently disarms on content-free lifetime observations
and retires on terminal health failure. Its existing health and
shutdown paths must remain independent of provider calls. The
legacy snapshot/PageReader/RegionReader branches are not qualified
shared document acquisition and must not be enabled as a fallback.

Before any production host can use the bounded common connection:

1. Independently establish original bus incarnation, daemon-issued
   process identity and exact object/window lifetime, real foreground
   authority, permission, ordinary sensitivity and composition status.
   Sampled PID/UID/role/state or X11 PID alone do not grant any of them.
   Ambiguous identity, unsupported compositor and unknown security
   state remain negative-only. Preserve same-owner event retirement.
2. Use existing C1 quiescent resynchronization and original
   EventSink source registration, not a new registry, generated
   fixture IDs, health renewal or inferred authority. Coordinate
   W2 output fence before any capture. Keep native input disabled.
3. Begin the actual existing document transfer and original credit,
   reserve its common connection/retirement before constructing
   the bounded native owner; share the original cursor and page
   credit, original receipt correlation and exact Busy ownership.
   Existing fixture success does not authorize a general production
   backend or a second native transport.
4. On loss or uncertain delivery, retire the original observation
   independently, use pre-reserved negative transfer retirement,
   close/join original native owner outside terminal fence and hold
   actual backing charges through final drain. No replacement while
   original owner outstanding. No positive command/output grant
   from a negative-only signal.
5. D0 reviews exact production source, dependency provenance,
   accounting, compatibility and recovery before adoption. No
   production manifest/lock/CI modifications or activation yet.

Separate outstanding native platform gates: GTK 600k unbroken-line
mutation provider stall; inotify per-user exhaustion on aiserver
requires host-owner-approved scoped remediation. Preserve prior
failure evidence and unchanged deadlines.

## Native pending-map qualification successor

The exact d9f4da66 retirement candidate 6a079692 completed all
eight applicable hosted jobs. New optional isolated runner mode
ALLALOUD_PENDING_DRAIN_REVIEW=1 applies the exact teardown patch
only on that approved retirement pin, and selects a distinct
three-call transport regression. The private peer holds at most
three ordinary GetText calls and releases in reverse arrival
order. Each caller must receive its own Unicode scalar; then
three subsequent actual pending calls remain held while the
original pre-reserved negative retirement fires under a live
writer. All local callers must fail before the two-second native
deadline and before remote Release, then original provider
Pending=0 is independently confirmed and common charge drains.
This is bounded private test concurrency, not a production
parallel acquisition policy, new scheduler or general provider
authority. No new budget. Dependency unit regression remains
unexecuted; this targets actual dependency map completion and
terminal cleanup in the original native connection. Source/C
syntax/format/OpenSpec checks passed, hosted compile/run pending.
