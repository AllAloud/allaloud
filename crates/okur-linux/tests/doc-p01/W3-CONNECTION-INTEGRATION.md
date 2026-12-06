# Linux integration candidate for shared provider-wide connection ownership

## Decision boundary and exact reference

Reviewed W3 0c4a876f1c89ae70627c7281a311a0748080d03b directly,
including native_connection.rs, live_state.rs and its tests. The
published source uses an existing known-provider incarnation one-shot
claim, existing active-provider ceiling and actual shared CacheBudget;
not a second provider registry. Actual native binding requires D0
approval of an exact common pin. Do not repin dc09f2af on this proposal.

The isolated Linux fixture's temporary ControlLease/SourceOrder
field is not proposed for production. Replace it with W3's owner,
pool and lease. w3-connection-binding-review.rs is an actual
source-only adapter and targeted test using the existing Cursor,
Pending and accept path. It is intentionally not included in the
current approved runner. Compilation and native test execution are
not yet verified. After D0 approves a shared pin, adapt the runner
for that exact pin without editing tracked common sources or
introducing a duplicate fixture provider registry. Do not adopt
dependency patches or positive native authority on a test pass.

## Binding and accounting

- Before builder, use existing EventSink.reserve_native_connection
  on the registered source/generation/epoch. W3 owns provider-wide
  exclusion, capacity and actual retained connection count.
- Initial experimental partition 112 KiB storage/16 KiB control
  within the unchanged shared ledger. The storage child reserves
  111 KiB payload plus its actual W3 lease overhead before builder;
  wrapper/cell, builder, native inner, executor and metadata must
  fit this allowance to qualify. Capacity is provisional, not a
  measured bound. Do not raise cache/page budgets.
- Native builder and existing driver receive the original storage
  lease wrapper. Serialized page Data retains original scratch
  child and storage wrapper. Signals use W3 control child lease
  before full frame allocation; raw header type selects backing
  only, never source identity or authority.
- One noncloneable W3 owner, one connection, one original
  DocumentTransferKey and existing Cursor. W3 validates actual
  runtime/source/generation/epoch credit; adapter additionally
  binds transfer key, and existing acquire/accept checks exact
  sequence/continuation and original noncloneable credit. Page
  routing cell attaches only one pool, detaches only after its
  actual child backing drains. No arbitrary delayed-reply
  correlation proof. Failed acquisition retires original owner.
- Shared owner retirement closes new reservations before native
  close; backing leases retain shared charges through true drop.
  No local close notification constitutes remote drain.

## W3/C1 interface review findings

W3 control partition is independent of payload capacity, but
try_reserve_control calls validate, which tries the shared live
state read lock. A contended live-state writer can reject a control
frame with WouldBlock, even when the control partition is empty.
Linux transport must treat this as terminal delivery uncertainty,
not silently drop/retry or use stale authority. Actual same-owner
independent terminal observation needs to stay live even when
shared publication is Busy. Do not weaken authority checks.
Review whether pre-reserved original connection teardown/terminal
notification storage can be consumed without a fresh authority
read, strictly without acquiring content or granting actions.
W3 retire closes both partitions, so all teardown allocations that
must survive retirement need actual prior charges and real owners.
The pool's revoked future is a revocation observation, not native
close or local drain. Ensure the approved host worker owns the
actual close/join and original transfer termination.

General provider authority, native request correlation, dynamic
metadata, allocator overhead/rounding, handshake, outbound buffers,
executor/worker and ancillary storage remain unqualified. Existing
bounded receive/queue failure remains terminal. No positive C1
grant or general event-continuity claim.

## First exact approved native qualification

Run the new two-page shared-binding fixture only after D0 approval,
plus affected ownership/default compatibility tests as needed.
Expect original provider-wide claim, pressure before builder,
unchanged shared ceiling, actual storage and signal leases, one
native connection, original Busy page and per-page drain, final
ledger zero. Existing native fixture results at dc09f2af remain
valid and are not repeated just for a status report. Then review
native lifecycle/teardown allocation accounting and exact provider
registration with D0/W3/C1. No production adoption or main merge.

## Approved implementation successor

D0 b46d5ab3 approved exact 0c4a876f. The existing runner now
selects the common adapter only for that exact approved pin;
the temporary local ControlLease module and SourceOrder injection
are excluded. Historical fixture pins remain unchanged in purpose;
shared native source helpers are extracted rather than duplicated.
The new four-case targeted run covers actual two-page Busy handoff,
pressure before builder, alias and foreign-runtime credit denial,
native retained Data and Connection through separate drain,
missing private socket setup failure and no provider-incarnation
retry, and live-writer contention during actual control delivery.
A 2048-byte payload child of existing W3 control capacity is
pre-reserved before construction and held by actual storage/driver/
observer wrappers; its overhead is charged by W3. This is a
provisional teardown allowance, not a bound on native thread stack,
allocator or close path. When control admission fails under the
live writer, bounded transport closes; the existing matched test
observer uses original DocumentCancellation to retire the original
transfer without acquiring the live-state lock or a new control
lease. This is fail-closed negative authority, not successful
signal delivery under contention. Existing production/shared code
not modified. W3/C1 coordination comment 7452949936 asks for the
monotonic provider-level negative retirement interface and actual
teardown ownership review. No additional scheduler or transport;
test-only observer worker follows earlier isolated pattern.
Exact hosted compilation/execution required; no production adoption.

## Native receipt and retirement successor review

Reviewed W3 d9f4da66e438377cec9c2ea7a9b4e3bfc5a77e97 directly.
Its NativeConnectionRetirement is a fixed negative-only capability,
created through pool.reserve_retirement(&original_credit) before
native work, retaining the exact original TransferState and a
charged control lease. signal_loss retires both original partitions
and commits ProviderLost on the existing terminal fence, without
the shared live-state read. It cannot acquire payload or renew
authority. Existing transfer termination includes Notify/tracing;
no complete allocator-free claim. Native close/join remains outside
the commit fence. Replace the fixture's cancellation-only observer
with that exact capability after D0 approves its successor pin;
keep actual storage/teardown ownership through drain. Do not use
the unapproved interface on 0c4a876f. Coordination 7453060346.

Source review found the witness helper remained in the historical
NativeSource trait impl excluded by the common-pin runner. Moved
it into the shared native source helper so both paths resolve the
same original source/revision. Tightened bounded native receipts:
original method-return envelope, unique sender, reply-serial
presence, no attached descriptors, existing frame extent, exact
borrowed string signature and serialized extent, fixed u32
revision variant shape/byte order instead of generic owned-value
decoding. The original dependency pending map correlates replies
by serial; these checks do not replace that map or establish
receive-order continuity, arbitrary delayed-reply correlation or
complete metadata allocation accounting. Corrected approved-pin
hosted native compilation still required.

The first approved-pin native compilation 6706d1b5 / 47618106549
job145982798467 failed with one compiler error. The historical
runner redirected Cargo JSON diagnostics to its temporary archive,
so the exact diagnostic was not visible in the hosted job log.
Missing inherent witness helper was identified separately by
source inspection and corrected in successor bcc5aecb / 47618778155.
Do not infer that it was the only cause. Runner now explicitly
prints actual structured compiler errors/failure notes before
temporary cleanup. Diagnostic extraction tested independently;
no previous accepted native milestone rerun. Existing successor
was dispatched before this runner correction; retain its exact
evidence and use the improved diagnostics in subsequent runs.

## Common binding qualification and next retirement seam

Corrected exact bcc5aecb / 47618778155 passed all eight applicable
hosted jobs; native145986644880 passed all four targeted actual
W3 binding tests, including original two-page Busy handoff, pressure
and provider alias/foreign credit denial, actual retained Data and
Connection independent drain (charge131416 B), failed construction
and original registration nonreuse, actual control refusal while a
live writer is held and cancellation before release. The earlier
6706d1b5 compiler failure is retained, not treated as a passing run.
No equivalent reruns required. D0 evidence/approval request
7453426477.

W3 d9f4da66 all seven standard jobs passed (47618361506).
w3-retirement-binding.patch is a source-verified, zero-fuzz
reapplied successor to the existing common binding. It reserves the
exact NativeConnectionRetirement from the original credit BEFORE
Builder, passes that actual noncloneable capability to the existing
negative observer, signals ProviderLost and common partition
retirement before close/join, retains existing teardown charge.
It replaces cancellation-only notification rather than adding
another registry, transport or worker. Two targeted cases cover
actual native control refusal during live writer contention with
remaining control capacity and with BOTH shared partitions full,
original Busy page rejected, no reread/advance/new credit, retained
child charges until actual release and final drain. Full case uses
the existing exact W3 lease overhead oracle. The charged pressure
fill is not a claim of physical heap allocation. This is a
source-only delta, not compiled/installed; apply only in an isolated
review against D0-approved successor pin. The current runner still
rejects unapproved pins; do not change that gate before approval.

D0 e03a2e08 formally accepts bcc5aecb and approves exact
d9f4da66e438377cec9c2ea7a9b4e3bfc5a77e97. Runner admits that
pin only with both common-binding and retirement flags. Applies
the already verified retirement patch to the temporary fixture
source; exact shared registry/runtime remains untouched. Only
the two newly affected negative-retirement cases are selected.
Original pre-reserved retirement and teardown lease, observer
close/join and retained child drain remain mandatory. Negative
scope is original transfer/connection only, not all provider
command or output authority. Hosted compilation and execution
required; no dependency adoption.
