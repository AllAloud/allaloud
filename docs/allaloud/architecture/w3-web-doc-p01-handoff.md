# W3-WEB DOC-P01 — preliminary shared checkpoint (2026-12-06)

Status: review candidate, not D0-approved or production enabled.
Base: 4366c9f0c33423074961c8d6c831540131ab0634.
Binding: bounded-document-publication.md; tracking issue #3.
The authoritative OpenSpec change remains evolve-shared-document-navigation.
W3-TEXT is not active; this slice covers only document fragmentation.

## Shared vocabulary and portable harness

The additive okur_core::semantic_contract document_publication module reuses
C0 Scope, SourceRef, ObjectRef, RevisionRef, OffsetUnit and ProviderRangeToken.
DocumentTransferKey validates independent owner state and rejects every
non-ordinary sensitivity. DocumentBegin describes snapshot/delta intent;
DocumentPageHeader and DocumentPageOrder reject wrong transfer, missing,
duplicate or reordered sequence and mismatched continuation, without
advancing on validation alone. A declared producer end is expressly not
verified completeness. DocumentNodePosition describes object/parent/order
without creating a new semantic model. DocumentPageAllowance is an allowance,
not an actual resource lease: producers cannot use it as credit until D0
connects real runtime reservation ownership.

DocumentTextFragment borrows UTF-8 text with explicit logical UTF-8 start
and native numeric half-open coordinates or an opaque native token.
DocumentFragmentCoverage validates contiguous numeric units and text lengths
in UTF-8 bytes, UTF-16 code units and Unicode scalar offsets. Combining
sequences may cross transport boundaries and are not normalized or spoken
as separate logical fields. An opaque range needs independent owner
attestation; the boolean is not native proof, authority, or a token registry.
No complete logical field is copied by the verifier. The synthetic
producer/consumer regression deliberately reconstructs a reference copy
only in the test. The page allowance and ordering harness is not a
complete end-to-end resource test.

## Existing ingress diagnostics (proposed D0/W2 shared-file review)

event_budget.rs distinguishes first rejected retained allocation (prior
charge and requested charge), nesting limit and checked arithmetic
overflow. QueueBudget exposes exact atomic aggregate rejection occupancy
and requested bytes; events.rs logs correlation IDs on aggregate rejection,
slot exhaustion and legacy byte-budget fault. Slot availability is sampled
after rejection, not atomic with the channel's try_reserve. Existing fault
behavior, admission ceiling, queue ownership and replay remain unchanged.
This does not yet report maximum full-tree depth or total retained size
independently of an early cutoff, actual native allocation or RSS, or
in-flight builds. W1-WINDOWS independent native capture measurements remain
needed. No content is logged by the new diagnostic fields.

## Verification and open work

Commands: cargo fmt --all --check; git diff --check;
CARGO_INCREMENTAL=0 cargo test --offline -p okur-core --lib
document_fragment_lossless_numeric_coverage (one actual test passed before
the additional page-order test was added). Hosted full CI and the expanded
core test must be recorded by exact revision. No native acceptance claimed.

D0: review C0 interfaces, continuation ownership and admission seam before
pinning. W2: serialize the additive events.rs/event_budget.rs changes
against output work. W1-WINDOWS/MAC/LINUX: retain provider-specific native
revision/range proof; do not adopt the vocabulary as a qualified transport
before real credits and terminal handling are integrated.
Remaining: real pre-acquisition ingress/cache reservations, structural
coverage, exactly-once terminal and generation-fenced atomic installs,
incremental existing VirtualBuffer segments/indexes, demand scheduling,
eviction/refetch, resource/copy/handle accounting, deterministic large
document and saturation/cancellation/stall harnesses, native platform
adapters and all original acceptance gates. No budget changes, alternate
engine, private content spill, active interception or main merge.

## Shared credit and immutable-window checkpoint — 2026-12-06

Published credit baseline: 41e6c6f1c58310eeb48f02959cbe655e24a81eaf.
Hosted CI 47588456033 passed all normal jobs; optional soaks not selected.
Earlier 167c0b33 normal CI 47587128151 also passed. Both exact revisions
are review candidates, not the native product gate.

The subsequent change introduces real non-cloneable consumer credits and
a common acquisition request: original key, exact sequence and continuation,
page allowance and separately reserved scratch. The real existing channel
slot and byte ledger are reserved before acquisition, using 1 MiB byte and
one-eighth slot headroom (32 slots at 256). A single cache ledger accounts
page/metadata/scratch/coverage-stack/build/pinned storage across transactions.
Initial maximum eight live transfers and four build permits are provisional
stress-test choices, not increased global budgets. A stalled worker keeps
its credit after cancellation; a completed-uninstalled build keeps its
build-count permit. Retry returns the original acquired page, not another
provider request. A checked initialized reply length permits variable UTF-8
native replies without dropping allocated-capacity charge. Oversize replies
are rejected; providers must independently attest complete reply extent.
Native handle count/lifetime and opaque OS allocations still require actual
W1 integration. The common release Notify is a coalesced wake hint, not a
qualified demand/fairness scheduler.

The structural verifier uses caller-reserved iterative stack cells, absolute
preorder occurrences, parent/child ordinal and declared field obligations,
existing fragment coverage, checked totals and explicit unknown/depth
rejection. It can prove structural coverage but cannot attest native
provider end or independently verify an owner's identity/revision claim.
Repeated objects at independently attested disjoint positions are not
automatically duplicates; repeated active ancestors are rejected as cycles.
A synthetic 100,001-node wide document streams 40,000,000 UTF-8 bytes and
a separate 512-deep document verifies the iterative stack and exhaustion.
Neither fixture raises a production native query depth or token limit.
The verifier is not yet bound to every admitted page by a production
consumer. Deltas beyond matching-base admission remain unsupported here.

The immutable-window candidate holds an existing VirtualBuffer with
materialized lazy indexes and exclusively owned AOM, reserved derived and
scratch storage, and a shared cache lease surviving old pins and pending
results. Reuse existing buffer/AOM retained capacity accounting; distinguish
estimates from actual allocator/RSS. A short C1 read fence validates original
authority before a pointer swap. Return retired windows to the caller so
heavy destruction need not occur under the engine or lifecycle lock.
The legacy linearizer still creates potentially unbounded recursive state
and construction copies. Do not use its whole-tree builder as production
bounded segment construction. Synthetic window tests deliberately exercise
ownership, actual existing headings/links/indexes and stale-install
rejection, not arbitrary cross-window semantic equivalence.

Current terminal is one shared content-free OnceLock record; cancellation,
supersession and failure are observable even after the consumer drops.
Complete remains unavailable until the real provider end, admitted coverage,
semantic segment construction, revision-pinned eviction/refetch and install
obligations all hold. No premature Complete, no live enablement and no
W2 output/action authority is implied by a pin.

W1 evidence independently reported in issue #3: Windows native x64/ARM64
run 47586962799, 10,005-node original LargeDocument, conservative heap
10,172,221 bytes excluding actual private queue envelope; FullFault then
RuntimeFault both; no readiness/graceful-stop pass. Native acquisition
focus text deferral measured separately. Mac ARM64 run 47588203362:
1,100,000 UTF-16 units / 1,100,005 UTF-8 bytes in 270 pages, fixture-only
range/child evidence. Linux owner reports 100,001 native fixture child
identities/order and full 600,000-scalar hash; large GTK mutation timeout
still open. These do not establish integrated DOC-P01 success.

Remaining required: D0/W2 pinned shared API and integration review; actual
bounded AOM traversal and context-preserving incremental linearization;
directory, demand scheduling and revision-pinned refetch across evictions;
complete structural/page/end/publication linkage; exact native memory/handle
and build/copy/RSS diagnostics; all combined platform and safety gates.
No change to the 4 MiB / 256 / 1 MiB / 1,000 / 32 MiB ceilings, no main merge.

Local exact source candidate verification (before this documentation-only
addition): CARGO_INCREMENTAL=0 cargo test --offline -p okur-core -p
okur-runtime --lib: core 792 passed / 3 ignored; runtime 176 passed /
2 ignored; zero failed. Eight runtime DOC-P01 fixtures and four C0
document fixtures included; existing buffer accounting test passed.
Workspace formatting, git diff --check and strict OpenSpec 29/29 pass.
Earlier single failed stress expectation incorrectly assumed a full
bulk page could be issued while a critical event still occupied the
shared byte ledger; corrected test preserves conservative headroom
and demonstrates progress after draining the critical event.

## Implementation after D0 interface review be6d9c9c — 2026-12-06

The binding review approves the fixture interface at 0321f2cc, not production
activation. Its hosted run 47589602185 passed every standard job (optional
stress/soak omitted). Preserve the pinned producer/consumer API for W1.
This branch proposes a narrow events.rs epoch wake change for D0 to serialize
with W2; no other lane worktree or common integration revision changed.

New code and fixture results:

- Per-transfer independent cancellation handle and broadcast wake for each
  terminal observer, plus a shared DocumentEpoch broadcast on retirement.
  Explicit cancellation and epoch revocation wake all fixture waiters without
  a credit return. The short per-transfer commit fence serializes cancellation
  with admission and window installation. No provider call, build or speech
  under the fence; not for use on a keyboard callback. Health lease expiry
  is separately observed at the existing lease interval. Release Notify
  remains only a wake hint. Fairness and measured interruption latency under
  concurrent native load are still unqualified.
- One cache-charged bounded sparse directory per transaction, with at most
  256 caller-selected entries (provisional metadata limit, not logical
  document length). Demand and prefetch requests carry original revision,
  range, continuation and monotonically checked serial. Existing scheduler
  may pull demand first; there is no new task/queue/scheduler. Older
  overlapping prefetch cannot install after newer demand. Retired buffers
  remain charged while pinned; eviction keeps the original anchor; forgetting
  an evicted entry means Unknown, not logical end. Directory saturation
  returns original pending ownership for retry. Native refetch itself and
  scheduler integration are not yet qualified.
- PlainParagraphStream is a genuinely constant-space primitive in the
  existing linearizer: raw UTF-8 normalization and legacy wrapping over
  bounded input/output slices, preserving Unicode scalar boundaries and
  leading/trailing whitespace. Legacy wrap_lines now uses a borrowed
  iterator, squash no longer collects a temporary word vector. Tests
  compare streamed lines against existing VirtualBuffer for multiple input
  and output sizes, Unicode, whitespace, wrapping and a long unbroken word.
  A separate 1,228,800-byte single logical line is streamed in 127-byte
  output storage with exactly one logical boundary. No arbitrary rich
  AOM window support, no semantic truncation, no transport-fragment speech.
  Rich flow marks fail explicitly; tables, list/container context,
  cross-window indexes and complete logical line/word/paragraph integration
  remain to be implemented. Existing arbitrary whole-tree builder remains
  unqualified for production bounded construction.
- StructuredDocumentPage charges decoded structural records against
  original acquisition credit as well as text storage. Exclusive
  LinkedDocumentConsumer validates actual bytes, ordered Enter/Fragment/Leave
  records, native-coordinate obligations, real Enter count and final
  structural closure before admission. Busy retains original page and
  verifier state without replaying acquisition. Invalid mutated coverage
  terminates the transfer. The admitted structural receipt is bound to
  exact final accepted sequence, not a declaration of final provider
  authority. Fixture streams 100001 nodes / 40000000 UTF-8 bytes through
  actual credit, validates independent rolling hash, and rejects missing
  fields and unconsumed bytes. Native end attestation, full role/state
  payload coverage, semantic segment equivalence and final publication
  still need linkage. Complete remains deliberately disabled.

Local candidate: core 794 passed / 3 ignored, runtime 180 passed / 2 ignored,
zero failures. Includes twelve runtime DOC-P01 regressions and two new
bounded plain-paragraph regressions. Workspace formatting, diff checks,
strict OpenSpec 29/29 passed. Initial Rust borrow conflict in directory
commit was corrected; no test gate was weakened. Hosted CI required for
this exact revision. No active interception, main merge, budget increases,
alternative transport, new scheduler or native product claim.

## Admitted rich windows and subordinate scratch — 2026-12-06

D0 binding review be6d9c9c remains authoritative; follow-up 66e60f1d
authorizes the narrow shared subordinate scratch proposal. The approved
native fixture API at 0321f2cc remains additive and compatible. Prior
cbe8b4e3 hosted CI 47591510540 passed all standard jobs; optional
stress/soak jobs were not selected.

AdmittedDocumentPage retains structural records, original header and bytes
under their original page lease. Fragment occurrence is explicit and must
match the verifier's active occurrence. No native reacquisition on Busy;
accepted metadata cannot be separated from its charged payload. The
bounded plain-field worker consumes those exact records, using reserved
output capacity, original occurrence/sequence/index and contiguous UTF-8
progress. Prepare/take separates work from final staging delivery;
contention retains the original prepared output; stale/denied authority
rejects it. A 300-page, 1,228,800-byte logical line is verified by independent
rolling hash, using 127-byte output capacity and one logical boundary.
This is a plain-paragraph primitive, not an arbitrary role interpreter or
a W2 speech authority.

The closed rich-unit fixture path moves bounded original AOM metadata
headers into the same charged structured page. Name/text/value are copied
from admitted fragment ranges, not a separate provider read or new
semantic schema. Root metadata is retained once under a separate cache
lease; each bounded complete top-level unit is assembled into the
existing AOM/VirtualBuffer with original settings and one document title.
ClosedDocumentAssembly accepts consecutive admitted pages only, reserves
build credit before assembly, installs the original requested window
through the existing directory, and advances coverage only on successful
installation. Busy retains the same pending window. Closed-mode directory
ranges are preorder occurrences, with distinct global normalized byte,
line, word and paragraph bases. Generic caller-supplied build/request
paths cannot enter closed mode. The final semantic receipt requires the
exact accepted structural receipt, sequence, nodes and source bytes.
It is not native provider-end attestation or a Complete terminal.

Portable exact oracle: 1,000 rich pages / 12,001 nodes / 70,397 source
UTF-8 bytes / 139,397 normalized bytes. The assembled window output matches
the legacy whole-document oracle for text, lines including speech, words,
paragraphs, spans, headings, links, list and table indexes/headers. Nested
lists are additionally covered by the separate core closed-unit reference
test. Bounded directory capacity two; actual eviction and saturation
retry; old pin retains its charge through retirement. Final proof is
rejected before final semantic installation. The independent oracle and
its whole-document allocation are test-only. Latest measured charged
cache peak 22,094,560 B; largest retained window estimate 31,090 B;
148.024 ms elapsed including the local oracle (one run, not native
latency, not actual allocation high-water or RSS). Existing 32 MiB cap
unchanged. 19 targeted DOC-P01 runtime tests passed, including actual
eight-transfer concurrent bulk credit contention, critical event service,
fixture-level fair revisiting and exact drain. No claim of actual host
scheduler fairness or atomic critical headroom under all interleavings.

The closed rich shape is deliberately restricted: at most 32 nodes
(including root context), depth eight, 1,024-byte field capacities and
4,096-byte combined string capacities, finite supported attributes and
context-complete headings, paragraphs, links within blocks, lists,
tables, landmarks and quotations. Open rich containers, oversized rich
units, unsupported attributes/formatting and cross-window flows reject
explicitly; they must not become false completion. Before entering the
existing builder, allocation-free shape preflight rejects unbounded work.
Provisional per-build reservations are 4 MiB retained + 4 MiB scratch
within the existing shared cache, deliberately conservative, not final
sizing or allocator/Fluent high-water proof. General resumable rich
linearization, native acquisition/refetch, cross-window navigation/indexes,
and actual allocation qualification remain outstanding. Plain oversized
fields use the separate bounded stream, not this small-unit builder.

D0/W1-LINUX proposed subordinate scratch API:

- `DocumentCredit::scratch_pool(&mut self)` converts the original direct
  scratch reservation once; `DocumentScratchPool::try_reserve(bytes)`
  returns `Arc<DocumentScratchLease>`, charged from the original
  allowance including lease metadata. The pool itself consumes its own
  metadata within that allowance; repeated handle calls do not add capacity.
- Attach the Arc to the final native allocation/backing Data owner,
  including slices/clones. No independent cache/receive ledger; child
  reservations never raise the parent charge. A child lease's final drop
  returns only its suballocation capacity. The original scratch ledger and
  worker registration remain held until every backing/pool owner drains,
  including after parent admission/drop/cancellation. This is conservative
  whole-pool retention, not remote-provider drain.
- `validate`, `terminal`, `wait_closed`, `usage`, `payload_bytes`
  expose original authority/lifecycle/diagnostics; independent parent
  release/cancellation wake does not depend on storage release. No new
  allocation after closed parent or revoked authority. Nonblocking
  pressure is WouldBlock, not native retry or implicit recovery.
- Direct header/decode scratch and a converted pool cannot both spend the
  same capacity. Connection-level unsolicited/control frames, actual
  native ancillary/handshake/decoded/queue allocations, remote opaque
  work and actual D-Bus backing-lifetime integration are W1/D0 gates.
  No production transport dependency change. Request D0 pin of this
  additive seam before W1 changes its isolated adapter base.

All work remains isolated on the W3 branch. Complete, active interception
and production typed document navigation remain disabled; no budget
increase, truncation, new scheduler, alternate engine/transport or main
merge. D0 owns common runtime integration.

Final local candidate verification: core 796 passed / 3 ignored, runtime
187 passed / 2 ignored, zero failures. Strict scoped Clippy of core/runtime
lib and tests passes with -D warnings -D clippy::indexing_slicing
-D clippy::string_slice. Initial strict lint flagged the fixture's manual
modulo check; corrected to is_multiple_of and reran the exact rich fixture
(12,001 nodes, 22,094,560 B charged high-water, 31,090 B largest retained
estimate). Workspace formatting, diff checks, strict OpenSpec 29/29 pass.
Full workspace all-target/all-feature and native acceptance still require
hosted qualification of the exact published candidate.

## Transport-independent closed units and partial navigation — 2026-12-06

Previous exact hosted CI 47594401415 failed the localization catalog gate
on Windows and both platform-neutral jobs. New closed_block.rs compares
existing provider attribute identifiers; the precise per-file non-spoken
literal declarations were missing. Added only the reported identifiers
to tests/literals.txt, no wildcard or gate weakening. Local catalog
7/7 passes. Prior native workspace and format/security jobs passed.

ClosedDocumentAssembly now retains a cache-charged open AOM unit across
original admitted pages, with a separate 1 MiB provisional staging
reservation inside the existing cache. It also consumes multiple
bounded top-level units from one page via an exact record cursor.
Release a page only when needs_same_page() is false. No synthetic
semantic boundary at a transport cut. Build pressure retains the same
staged unit; compatibility prepare rejects incomplete/multiple units
without consuming them. Retirement explicitly drains unpublished staged
and pending work without releasing unrelated source pages or old pins.
Exact record extents, global logical line/word/paragraph/byte bases and
original page headers survive eviction in the bounded directory.

Four rich pipeline tests passed: 12,001 nodes/1,000 windows legacy
reference equivalence (23,147,792 B charged peak, 32,186 B max retained
estimate), every structural record and Unicode fragment split, open
unit cancellation with a held source page, and multiple units in one
page with forward structural navigation and logical-line lookup.
Navigation returns an exact Demand descriptor for evicted intervals
and explicit Unknown for forgotten/uncovered intervals; never skip a
gap or report end. It is read-only and still requires W2 authority
before output. Source extents are admitted coordinates, not permission
to reuse consumed native continuation tokens. No actual native
refetch or full host integration yet.

Exact local core 796 + runtime 190 passed, five ignored, zero failures;
catalog 7/7; scoped strict Clippy, formatting/diff and strict OpenSpec
29/29 pass. Raw accept_bytes now additionally matches the original
consumer-issued request key/sequence/continuation before admission.
Arbitrary oversized rich units, allocator proof, complete native
provider-end and refetch/scheduler gates remain open. Complete disabled.

## Revision-pinned closed-window refetch consumer — 2026-12-06

The portable closed-window consumer now supports restoration after eviction.
DocumentDirectory::request_closed_refetch accepts only an existing evicted
descriptor and schedules through the existing directory demand slot.
The opaque request carries a fresh checked serial, original transfer
revision/source and exact admitted extent. The original forward continuation
is descriptive only; never send it as a fresh provider token.
reserve_closed_refetch reserves the existing ingress slot/byte allowance,
cache/scratch and single native worker registration, plus existing build
credit, before a bounded fresh query. Its internal acquisition carrier is
private and cannot advance the sequential page order.

The native adapter must independently observe the original resolved root
revision/source and exact range before/after acquisition. The new
ClosedRefetchObservation API is an isolated owner-fixture seam, not proof
of actual native acquisition or independently registered native ownership.
A fresh complete bounded AOM unit with original root context is checked
against the original closed unit's canonical SHA-256 digest. Canonical
serialization sorts all object keys, rejects nonfinite numeric values,
and runs only after bounded shape preflight and under the existing build
scratch reservation; no whole document, digest logging or persistent
spill. The digest is a content equality guard, not a substitute for
provider authority, object mapping or range proof. Existing pinned
workspace SHA-256 dependency reused (one runtime lockfile edge).
Stable AOM ids/metadata must be preserved; adapters unable to establish
that exact extent and revision must return unsupported/resnapshot.
The finite shape and provisional allocation reservation remain subject
to allocator-level qualification.

Refetch reconstructs via the existing VirtualBuffer builder, compares
the global logical bases/end, and installs only into the exact still-
evicted entry with original digest/extent. The common C1/transaction
commit fence rejects stale/protected authority; Busy returns the same
pending result. Forgotten entries cannot be recreated by a late reply.
No new scheduler, transport, budget or forward continuation semantics.
A failed/abandoned owner query must abandon its directory request.
The current candidate yields WouldBlock when another directory request
already exists; existing scheduler arbitration remains to be integrated.

Extended rich-pipeline fixture passed with actual eviction, fresh synthetic
AOM acquisition under original credits, successful restore, equal text/
line/table semantics and exact coordinates, wrong revision and same-length
content mutation rejection, protected response rejection, competing-worker
backpressure, Busy install retry, forgotten late result rejection and
in-flight cancellation with exact resource drain. 12,001-node/1,000-page
reference regression still passes (23,147,872 B charged peak, 32,226 B
largest retained estimate). Full latest runtime test executable: 190 passed,
2 ignored, zero failed; formatting, diff and OpenSpec 29/29 pass. Core
sources unchanged from 62065fc8 (796 passed, 3 ignored); strict lint,
cross-platform and complete exact-source hosted verification dispatched.
Server disk preflight now prohibits further disk-intensive work at
approximately 6 GiB available; no other lane artifacts removed.
Actual native pinned refetch/authority, general oversized rich containers,
provider-end/Complete, host integration and production acceptance remain
open. This does not enable production document acquisition or interception.

## Closed provider-end evidence and root-only documents — 2026-12-06

Added an isolated owner-end observation seam that binds independently
observed native exhaustion, original source, pre/post resolved revision,
permission and sensitivity, final sequence, node and UTF-8 extent counts
to the actual accepted structural proof and installed semantic coverage.
The receipt is tied to the exact live transfer instance, cache charged,
and issued only under the common lifecycle/commit fence after native
worker drain. It is not a production native-owner attestation or output
authority. The caller must independently observe these facts, never echo
the request or treat next=None as native exhaustion.

Directory coverage status separates verified logical end from actual
resident coverage. It returns demand for the first evicted interval and
unknown for the first forgotten interval. Gap-aware structure search can
report the verified end only after traversing committed adjacent intervals
from a known original range. Invented origins cannot produce end.
Cancellation invalidates the receipt. Complete terminal remains disabled
pending actual native authority/refetch and host integration.

The existing closed-unit builder and assembly also support the original
empty or title-only document root without manufacturing a child or
normalizing its semantics differently. Root-only input follows actual
admission, staging, reserved build and fenced install. Tests compare
text, lines, words and paragraphs with the existing whole-document
oracle. Extended rich-pipeline tests verify wrong end/count/sensitivity
rejection, all-resident versus evicted/forgotten status, verified end,
invented origin rejection and cancellation. Five rich-pipeline tests
passed; latest runtime 191 passed / 2 ignored, no failures; scoped strict
Clippy, formatting, diff and OpenSpec 29/29 pass. Prior 62065fc8 standard
hosted CI passed. cded559c hosted CI was still running at local review.
D0 approved additive scratch interface at 62065fc8 for isolated Linux
fixture integration only (binding 9d460f99). No active interception,
production enablement, new transport/scheduler, budget changes or main
merge. General oversized rich units, native end/refetch and production
host integration remain open.

## Atomic scratch close/reserve follow-up — 2026-12-06

Addresses D0's specific parent-close/sublease race review at 9d460f99.
The original scratch pool's used count and parent-closed flag now occupy
one atomic word, bounded by the same existing allowance. Close and
reservation have one atomic linearization order; a reservation cannot
win after close, and subtraction of a live lease never clears the
closed flag. A reservation won before close remains charged until its
owner drops, including if post-reservation validation rejects it.
Native permission/revision and cancellation still require checks at
actual allocation/use and final admission. This is not an atomic native
effect fence or remote drain proof. No interface signature or budget
change. Request D0 approval before repinning the isolated native lane.

New 32-iteration concurrent parent-close/reserve regression passes,
including previously held sublease, no new allocation after close,
worker exclusion while backing survives and exact final cache drain.
All four scratch tests, latest runtime 192 passed / 2 ignored, strict
scoped Clippy, formatting, diff and OpenSpec 29/29 pass. Previous
cded559c hosted 47596772688 all standard jobs passed. End-evidence
checkpoint hosted 47597334594 queued. No main merge or activation.

## Wide list incremental publication — 2026-12-06

The existing Builder list entry/exit, list-item semantics, page settings,
word/paragraph finalization and AOM sealing are now reused by a bounded
list-item window path. A known wide top-level list (32+ direct items)
requires a separate original owner-observed all-items count on its
admitted metadata page, not just a raw child count. That fixture seam
must be reviewed and independently established by actual native owners.
Each original child must still be a ListItem in verified order.
The existing limits on individual closed units remain unchanged.
Announced list mode only; unqualified open shapes fail explicitly.

Original root/list context is retained in the existing assembly allowance;
the staged item uses existing staging credit. The original list count is
announced once, nested list depth preserved, and the closing announcement
and global span are emitted only after the admitted actual outer leave.
Transport cuts, including between last item and list leave, do not
introduce logical boundaries. Progress advances only after fenced
installation. Original extent, list request and closed-list global
extent survive bounded directory eviction and are verified on isolated
refetch. No full-list AOM or second linearizer; the full tree is used
only by the reference oracle. Persistent context copies are checked
within the existing 64 KiB context reservation.

Core 2,500-item / 12,502-node oracle matches text, speech lines, words,
paragraphs, spans, list and item indexes and bounded ranges. Runtime
same-sized admitted fixture installs 2,500 windows, directory capacity
two, evicts/forgets older entries, refetches last window with exact
global extent and equal lines; charged peak 18,955,256 B (not RSS).
Additional split-record/Unicode test includes preceding/following
paragraphs and waits for actual outer leave; missing count evidence
rejects before first publication. Core 798 passed/3 ignored, runtime
195 passed/2 ignored, catalog 7/7, strict scoped Clippy, fmt/diff and
OpenSpec 29/29 pass. Both prior exact standard hosted runs 47597334594
and 47597595035 green. D0 approved dc09f2af for isolated Linux scratch
pin per 66ad1450; this new list seam is proposed, not a new native pin.
No production Complete/activation, budget changes or main merge.
General large tables, arbitrarily oversized individual rich units,
native refetch/end/host and actual allocation qualification remain open.

## Tall-table row windows — 2026-12-06

The original Builder table entry/exit, cell rendering, header resolution and
finalization now serve both the ordinary full table and bounded row windows.
The isolated wide-table path requires independent original-revision evidence
of direct-row count, maximum columns and first column header/absence per
column before announcement. The bounded column context is immutable and
checked against actual row traversal. Unsupported dimensions, non-row
children, oversized individual rows and inconsistent evidence fail closed.

Original row numbers and cell speech/text/header fields are retained in
a charged row payload, not a counterfeit full TableGrid. The directory
supports resident cell, demand for an evicted row, missing cell in a
verified resident ragged row and unknown for forgotten row coverage.
Original row request, global table closure and digest of AOM plus column
context survive eviction. Refetch requires fresh independently observed
original row and column context, not a consumed forward token. Existing
root/context/staging/build/cache/ingress reservations are unchanged.

Core 3,000-row reference oracle including late column header matches
all text, lines, words, paragraphs, spans, cells and table indexes.
Runtime 12,001 nodes / 3,000 row windows with late header and ragged
last row matches original oracle, directory capacity two, exact final
row eviction/refetch and altered header rejection; peak charge
18,955,736 B (not RSS). Core 800 passed/3 ignored, runtime 196 passed/
2 ignored. Scoped strict Clippy passed before a test-only correction;
fmt/diff/OpenSpec 29/29 pass. Local catalog rebuild timed out after
the passing runtime suite; exact hosted CI requested. Prior wide-list
0d3fe10a standard CI 47599790136 green. New table observation remains
fixture-only pending D0/native qualification. General oversized rows,
other open rich units, native owner/refetch/host and allocator proof
remain open. Complete disabled; no activation or main merge.

## Transfer-lifetime native traversal reservation — 2026-12-06

Implements the narrow D0 authorization 0353942d for isolated native-owner
integration. DocumentTransaction::reserve_native_traversal takes a checked
DocumentTraversalAllowance (bytes and handle capacity, existing global
cache and native-token ceilings). A non-cloneable unbound permit may be
handed to the native owner thread; bind requires the original page credit
before native storage construction and revalidates after construction.
The bound DocumentNativeTraversal<T> is thread-local and owns T ahead of
its reservation in drop order. The adapter must account for actual frame/
identity storage, release native handles synchronously in its own apartment,
and not detach or clone uncharged native ownership. Opaque COM allocation/
deadline/drain remains unqualified.

The owner registration is exclusive and one-shot for the original transfer;
no new forward acquisition after its drain. Native mutable access borrows
both owner and original page credit, preserving the existing worker exclusion.
The traversal charge remains across page admission and retry without blocking
the next page worker. Cancellation and epoch revocation wake independently
of actual native drain. A new transfer cannot reuse the old credit/owner.
End-evidence confirmation rejects while the traversal owner remains alive.
Distinct fresh refetch queries do not revive the original forward owner.

Three new traversal regressions and the extended rich end-evidence test
pass: pressure rollback, duplicate owner, foreign credit, two accepted
pages with preserved owner, retry without reacquisition, constructor-time
cancellation, exact drop-order and charge checks, independent cancellation
wake, no same-transfer restart, new-transfer isolation, end receipt only
after actual owner drain. All 31 document publication tests, 199 runtime
tests (2 ignored), 800 unchanged core tests (3 ignored), scoped strict
Clippy, format/diff and OpenSpec 29/29 pass. No production native pin
adopted; W1-WINDOWS requires D0's exact revision approval before using
this seam. No additional budget, native parallel-call permission,
Complete terminal, activation or main merge.

## Demand ordering, reverse/text navigation, accepted native page receipt — 2026-12-06

Fixed a concrete closed-assembly scheduling conflict: a queued refetch
demand could be overwritten by preparation of a later forward staged
unit. The original staged unit now returns WouldBlock without replacing
the existing request; the caller services/abandons that request before
resuming. The regression uses actual eviction, accepted original page
ownership, pending refetch, fresh fixture reconstruction/installation and
then the unchanged staged forward unit. This is serialized selection in
the existing directory, not host scheduler fairness, preemption of
in-flight builds or new task/queue infrastructure.

Added gap-aware global line/word/paragraph ordinal lookup and strict
backward structural-index search over the existing committed VirtualBuffer
indexes. Existing line API delegates to the same ordinal lookup. Reverse
traversal checks adjacent original occurrence intervals; None proves
reached document start, not a forgotten range. Evicted windows yield
Demand and unknown windows remain Unknown. Strict index search is not
the legacy keyboard command's higher-level current-container policy.
Full two-window text/offset/speech oracle and reverse/eviction/refetch
tests pass. No output authority or command routing added.

W1-WINDOWS reported that requiring the next original credit for local
cursor acknowledgement cannot handle the final page. The proposed
AcceptedTraversalPage receipt is minted ONLY by actual accept_bytes
for a transfer with a traversal owner, carried inline in the already
charged retained payload and exposed by borrowed traversal_receipt()
on retained bytes and admitted structured pages. It has private
construction, exact TransferState, original page header and unique
acquisition serial. The owner tracks the original forward order and
pending acquisition serial. DocumentNativeTraversal<T>::acknowledge_accepted
requires T: NativeTraversalCommit and validates the receipt against
the actual pending original acquisition and authority before invoking
the native adapter's local commit. A busy precheck preserves the receipt;
duplicate, foreign, cancelled or reacquired same-sequence receipts
cannot acknowledge old native work. No next credit is required.
NativeTraversalCommit::commit_accepted is restricted to local cursor/
frame retirement and synchronous charged release. Rust does not prove
adapter compliance: no fresh native query/acquisition or actions in
that callback, require exact native review. Callback failure retires
the transfer instead of replaying mutated work. Subsequent native
acquisition requires the next original credit, not a receipt. Final
end evidence rejects an opted-in traversal drained before final
acknowledgement, and still waits for actual owner drop. This does not
constitute native end attestation or enable Complete.

AcquiredDocumentBytes::native_destination returns a borrowed original
credit alongside its already reserved mutable byte slice after
validation. It avoids cloning the credit, extra destination storage
or native access without the original worker. Native owners must
revalidate after opaque work before marking initialized length. Tests
cover final and intermediate acknowledgement, busy precheck retry,
duplicate/reacquisition rejection, direct bounded destination,
cancellation and exact resource release. No increase to global
budgets; inline receipt size is included in carrier overhead.

Previous f01de56a hosted 47601742615 failed the catalog gate because
two existing non-spoken attribute literals ("grid", "true") needed
precise per-file declarations. Corrected those declarations without
relaxing the gate; local exact catalog 7/7 passes. D0 e97c6eb5 approved
3cb47061 as the isolated Windows lifetime fixture pin, hosted pending,
and combined candidate cc052a64 dispatched. This follow-up is a new
proposal, not a repin or modification of the approved revision.
General arbitrary oversized rich units, native positive authority/
bounded memory/refetch, native provider end and host integration
remain unqualified. Complete and production activation remain disabled.

Final local verification: runtime 200 passed / 2 ignored (32 DOC-P01
tests), unchanged core 800 passed / 3 ignored, exact catalog 7/7,
strict scoped Clippy, fmt/diff and OpenSpec 29/29. Local compilation
required removing one obsolete 137 MiB test executable in this
worktree; no other lane artifacts were touched. Hosted CI requested.

## Announced wide landmark and quotation windows — 2026-12-06

The original classifier and container-entry renderer now serve bounded
landmark and quotation windows through the existing admitted-record
assembly and directory. Opening and closing occur only at original
boundaries, with a global closed-region extent. Eviction descriptors
preserve the original request/extent; refetch reuses the existing
revision and digest checks. No new native interface or resource ceiling.
The supported subset requires announced top-level containers with known
direct child count and bounded closed block children. Open inline runs,
empty children, suppressed announcements and arbitrary oversized nested
units remain unsupported. Added 2,000-child full-reference fixtures,
invalid-boundary checks and a split-page runtime regression with actual
eviction and refetch. Production cargo check, formatting/diff and OpenSpec
29/29 passed. Local test compilation previously timed out and disk
preflight subsequently blocked retry. Test results remain pending.

## Consolidated region, word boundary and reading-binding qualification — 2026-12-06

Exact region commit 0ebb50dd hosted run 47604362734 passed all seven
standard jobs; optional stress/soak not selected. Both 2,000-child core
reference comparisons and invalid inline/empty boundary check pass.
Actual admitted-record split landmark with before/after paragraphs,
capacity-two eviction, final enclosing span and exact fixture refetch
passes. Region support remains the explicit bounded announced subset.

The original segment_words now shares WordBoundaryStream: one delayed
Unicode scalar, two predecessor scalars, original word start and checked
logical offset; no whole-line character vector. It preserves the former
whitespace, decimal/hyphen and colon rules exactly. The admitted plain
field builder emits complete line-relative word ranges through the
optional next_piece_with_words/take_piece_with_words callback, using
the same charged staging owner. Busy does not advance the word scanner
or emit duplicates. The original line-end flag alone resets the scanner.
Independent previous-algorithm comparison across UTF-8 cuts and a
1,228,800-byte logical word over 300 pages pass; the latter also uses
actual admitted records and 127-byte normalized output storage. This
is bounded staging and word-boundary metadata, NOT full publication
of an arbitrarily long logical line or its speech/session authority.

At W2's request on issue 3, proposed the isolated DocumentReadingBinding
seam. DocumentTransaction::bind_reading accepts an original
DocumentReadingOrigin (root revision, scope, C1 generation and document
epoch) and the actual registered CommandAdmission. Exact Arc identity
comparison uses one narrow command_admission.rs method; no command
route or policy change. The binding is non-cloneable, cache-charged,
holds the exact transfer instance, and does not own CommandAdmission
strongly. validate checks the same registered lane and original live
authority; validate_transaction rejects even equal keys from another
instance. line uses the existing directory under original transfer
checks before and after lookup; resident/demand/unknown remain distinct.
terminal/revoked expose independent original transfer retirement.
Tests prove cross-runtime identical-key rejection, wrong root/revision/
generation/epoch, lock contention, unknown lookup, independent cancel/
epoch wake, replacement isolation and final metadata drain. W2 must
still establish original command/session authority and repeat validation
at its final commit/dispatch/cursor fences. The binding does not itself
provide speech or native authority or atomicity with external effects.
D0 owns merging this narrow shared command change into the common
W2/W3 candidate; do not repin native owners or activate live routing.

Consolidated local core 804 passed/3 ignored; final runtime 203 passed/
2 ignored, including all 35 DOC-P01 tests. Exact core localization 7/7,
strict scoped core/runtime Clippy and final runtime lint pass; formatting,
diff, strict OpenSpec 29/29 pass. Server free space ~6 GiB. Removed only
superseded generated executables in this lane after recording results
and checking no open use; no unrelated worktree or source touched.

Remaining acceptance gates: arbitrary oversized rich units/nested
containers and complete huge-line publication, native positive
authority and bounded allocations, actual native revision-pinned
refetch/end, complete host demand/recovery integration and contention
qualification, W2 final reading dispatch/session linkage, native
cross-platform readiness and release gates. No Complete terminal,
production activation, budget increase or main merge.

## Sentence windows, connection lifetime and exact CI correction — 2026-12-06

94a31455 hosted run 47605345433 completed: six standard jobs green,
Windows stopped at the source gate because the new Busy regression
used a forbidden panic macro. Replaced it with an explicit callback
counter and equality assertion. Nonvendored source panic/unwrap scan
is clean; no gate exemptions or baseline changes.

The original cursor sentence rendering now delegates to a borrowed
visitor over original line text, list marks, link punctuation and
speech prefixes/suffixes. The editing sentence splitter delegates to
the same allocation-free range iterator. Bounded windows carry a
global sentence ordinal in their existing ClosedBlockPosition; original
refetch checks include that ordinal, and directory/reading-binding
lookup distinguishes resident sentence, evicted demand and unknown.
No new cursor or output authority, no copy of the resident buffer.
Extended the full reference oracle and navigation regression for
sentence offsets/speech. Transfer validation also checks epoch and
closed state before the contended live-state lock, so known revocation
cannot appear as Busy. Added original reading-binding regression.
The shared pinned VirtualCursor ownership change still requires D0
review with W2; this proposal only provides exact borrowed unit lookup.

Implements D0 a8506006's isolated connection/control lifetime accounting
proposal with original C1 SourceOrder identity and generation/epoch.
EventSink::reserve_native_connection takes NativeConnectionAllowance
(storage/control capacities including overhead) before connection setup.
Both partitions are pre-reserved from the SAME existing document cache;
control cannot be spent by data allocations. The original registered
source is single-use for this owner, and a failed capacity reservation
does not consume its claim. Outstanding connection backings are bounded
by the existing active-provider ceiling, including retired backings.
NativeConnectionOwner retires its shared NativeConnectionPool;
try_reserve_storage/control returns an Arc<NativeConnectionLease>.
Actual transport allocations must attach that lease to their last
owner; no accounting for an uncharged external allocation is implied.
Retirement prevents new allocations, wakes independently of payload
pressure and does not return the reservation until all backing owners
drain. Pre-reserved control storage supports local retirement; there
is no post-retirement native-query grant or remote-drain claim.
No new page-worker capacity, independent ledger, channel or scheduler.
Added same-ledger global pressure rollback, separate control partition,
actual bounded backing retention, duplicate-source rejection, page
credit coexistence, owner ceiling/drain and epoch retirement tests.
Native integration and requested-layout attribution remain W1-LINUX
and D0 qualification gates; do not adopt a production dependency or
change native pins on this proposal alone.

Local fmt, diff, source scan and strict OpenSpec 29/29 pass. New
code and tests are NOT locally compiled or executed: concurrent host
use reduced free space below 5 GiB. Preserved prior committed evidence
and reclaimed only idle, generated target files in this lane via
cargo clean (reported 1.4GiB removed); free space still below the hard
floor. Use hosted exact-revision verification. Existing accepted
259aaee0 native pins unchanged. No complete huge-line publication,
general nested rich unit claim, Complete terminal, production activation
or main merge. D0 common integration and actual native/host acceptance
remain required.

## Provider-wide connection exclusivity correction — 2026-12-06

Exact preceding 41afb461 / 47613331263 completed all seven standard
hosted jobs, including Windows. W1-LINUX identified a narrower
ownership requirement: distinct source IDs within one provider
incarnation must not reserve competing connections. Replaced the
per-SourceOrder claim with a one-shot atomic flag in the existing
bounded C1 known-provider registry. This is not an extra registry.
The claim survives foreground replacement and cannot revive a retired
provider. Pressure rollback remains before claim consumption; source
identity and original authority are checked again before return.
NativeConnectionOwner/Pool::validate_page now verifies exact runtime
instance, original registered source, generation and document epoch,
plus the existing page credit's live authority. It does not authorize
native requests without that original credit or bind multiple
transfers to one outstanding page operation.

Updated the real capacity/retirement regression to use distinct
provider incarnations, rather than same-provider aliases. Added
alias and equal-key foreign-runtime rejection, exact page validation,
and retained-owner drain checks. Both targeted connection tests passed.
All 206 runtime tests passed (2 ignored), including 38 DOC-P01
regressions; fmt/diff/OpenSpec29/29 pass. The initial full local
rebuild of 41afb461 timed out after 300s; removed only 15 abandoned
object files (189035264 bytes) in this lane after checking idle use.
Fresh targeted build succeeded; free space now ~5.7GiB, so no
additional heavy local lint rebuild. Exact hosted CI requested.
W2 owns the coordinated shared cursor Borrow<VirtualBuffer> work;
do not independently duplicate it. Native allocator/transport proof,
actual production host integration and general oversized-unit
publication remain open. No production activation or new pin.

## Sealed-window reservation and verified unit end — 2026-12-06

0c4a876f / 47614597656 passed all seven standard hosted jobs.
For the isolated closed-window candidate, the original 4 MiB retained
and 4 MiB scratch reservations are acquired before build, as before.
After sealing a unique immutable segment with eager indexes, exact
extent, global end and digest, return the unused portion of its retained
reservation to the SAME cache ledger. Keep twice the checked retained
capacity estimate, with a 64 KiB floor, capped by the original full
reservation. This provisional margin is a requested-layout accounting
experiment, NOT an established allocator bound. Generic build finish
still holds its full reservation. No actual owner is cloned or dropped
by the reduction; the surviving segment lease remains charged until
its last pin is released, including pending or retired revisions.
The same rule applies to exact refetch; releasing unused reservation
wakes existing waiters. No increased ceiling or separate budget.
D0 must review the revised charge before any native pin or production
adoption; actual allocator attribution and opaque native bounds remain
open.

The 12,001-node / 1,000-window admitted rich reference fixture now
retains 128 windows concurrently instead of two, with exact legacy
lines, speech, words, sentences, paragraphs, spans and structural
indexes. Maximum retained capacity estimate 32,538 B; maximum
remaining charge 65,536 B; aggregate charged peak 19,233,736 B
(includes construction, staging and old pinned window). These are
ledger measurements, not RSS. All 38 DOC-P01 and 206 runtime tests
passed (2 existing ignored), strict scoped runtime Clippy, formatting,
diff and OpenSpec 29/29. Added same full-reference tests at the
25,009-node and 100,009-node tiers.

New closed_text_unit_to_end requires the original verified end
receipt, provides exact line/word/paragraph/sentence total bounds,
and preserves Demand/Unknown within that total even after eviction
or forgetting. No fresh native authority or output policy. W2's
borrowed cursor implementation remains independent pending D0 common
integration; no competing cursor or new scheduler.

Final tier qualification: 12,001 / 25,009 / 100,009 nodes, respectively
1,000 / 2,084 / 8,334 original admitted windows, all exact reference
comparisons passed. All retained 128 resident windows, maximum charge
65,536 B, peak ledger 19,233,736 B. Maximum capacity estimate at 100k
32,553 B. Source bytes 594,778; normalized bytes 1,169,824 at 100k.
Elapsed 0.305/0.958/2.811s including independent offline oracle in
one local optimized test run (not native latency or percentile data).
The initial 100k fixture's offline oracle expired the original 250ms
health lease before the last live lookup; fixed fixture ordering to
complete live checks and drain before offline comparison. No production
lease extension or health rule change. Final runtime 208 passed,
2 ignored (40 DOC-P01 cases), scoped strict Clippy, fmt, diff,
OpenSpec 29/29. Server ~14 GiB available. D0 independently accepted
restricted Mac native traversal/refetch at 259aaee0; W2 portable
combined reference qualified separately. Neither is repinned here.

## Oversized plain-field publication and negative native retirement — 2026-12-06

Prior a8c3f47f exact hosted CI47615987636 all seven standard jobs
green. D0 b46d5ab3 approved 0c4a876f for isolated Linux connection
binding and authorized a narrow pre-reserved content-free retirement
notification; retained-window compaction still separately reviewed.

The original linked consumer can now reserve_published_plain_field
from actual admitted root/child headers and declared fields. Restricted
shape: unnamed document with exactly one ordinary plain paragraph,
no formatting/attributes, no other fields/children. It consumes the
same one-shot publication claim as the rich directory, not a parallel
publisher of the same transfer. The existing PlainParagraphStream and
WordBoundaryStream produce immutable, charged PublishedPlainPiece
owners with exact original page/record and raw byte intervals, logical
line ordinal and normalized field-local byte intervals. Normalized
field coordinates intentionally exclude inter-line separators. A
word can extend across any number of pieces. Reserve actual bounded
text/vector capacity before copying; no whole logical word allocation.
Commit Busy preserves the exact pending piece and advances published
progress only after the common C1/terminal fence. Incomplete publisher
drop retires the original transfer. The restricted path is not a
complete VirtualBuffer line, native text-position conversion,
resident directory/refetch or authorization to speak a fragment.

The 1,228,800-byte Unicode fixture publishes 10,200 immutable pieces,
one exact logical line/word, 300 data pages plus separate closing
page. Pressure fills the existing cache to 33,554,432 B; same pending
piece survives Busy with unchanged charge and no progress. Original
accepted structural proof is obtained directly from the same linked
consumer (not a caller-supplied equal-key proof). Distinguish field
end sequence from actual document closing sequence. Retained pins
remain charged through cancellation and drain to zero. Shared
confirm_observed_end validates original source/revision, permission,
sensitivity, final sequence, actual counts, exhaustion and native
owner/worker drain under the existing short commit/live fence.
Worker acquisition claim now serializes with this fence, never
holding it across allocation or native work. Plain and rich modes
reuse the same check. Exact plain end receipt rejects incorrect
field-end-as-document-end, nonexhaustion, protected content, Busy
commit and post-cancel authority. No Complete terminal.

NativeConnectionPool::reserve_retirement(&original_credit)
pre-reserves fixed content-free NativeConnectionRetirement metadata
from the existing control partition after exact page validation.
signal_loss() closes original connection reservations and commits
ProviderLost on original TransferState, independent of live-state
writer contention. It grants no positive authority, no new native
call, no new budget, no post-retirement allocation, and does not
close/join native objects under the commit fence or certify their
drain. Real observer/teardown owner must retain the handle until
actual drain. Regression fills both original partitions, forces
actual Busy page acceptance under live writer, signals loss twice,
rejects original pending page without advancing, verifies independent
terminal and connection revocation and final retained backing drain.
Native Linux attachment and actual event-loss qualification are
still required; do not change approved pin without D0.

Final local runtime 210 passed / 2 ignored, all 42 DOC-P01 tests,
strict scoped runtime Clippy, fmt/diff/OpenSpec 29/29 pass. No new
core changes. Free storage ~8.9 GiB. Fresh hosted CI requested.
Arbitrary nested rich units, huge-line directory/refetch and reading
dispatch, native allocation/owner authority/host and physical
qualification remain open. No production activation or main merge.

## Bounded oversized plain-field history and exact fresh recovery — 2026-12-06

Preceding d9f4da66 exact hosted run 47618361506 completed successfully.
This follow-up retains the original sole-plain-child shape restriction.
reserve_published_plain_field_with_history opts into fixed capacity
1..256 entries under the same exclusive publication claim, charged
builder and existing cache ledger. Capacity zero preserves the
streaming-only API. No second producer, task, channel or scheduler.
Full metadata or an outstanding recovery demand blocks forward
preparation without consuming the next piece. Eviction returns the
actual old Arc; explicit forgetting loses recovery metadata, yielding
Unknown rather than invented coverage. Resident lookup is by original
piece ordinal, concatenated normalized field byte, logical line
closure or global word ordinal. Word and line lookups locate closing
metadata, not necessarily all text of that unit. Word range starts
may precede the resident piece; no fragment may be spoken as a word
or line on that basis. Original end receipt adds exact outside-total
bounds, while forgotten in-range history stays Unknown.

For each known piece, capture the existing constant-size paragraph
normalizer and word scanner state before source consumption, original
admitted fragment numeric extent and digest, exact consumed offset
and output capacity. Original fragment digest is computed once per
fragment; piece text/word-range digest is computed off the commit
lock. The charged history entry retains the checkpoint on eviction;
no raw fragment copy or whole-line buffer. All actual resident pins
remain charged, including evicted owners held externally.

reserve_plain_refetch selects only a known evicted numeric extent,
reserving the existing actual acquisition worker, slot, cache and
scratch before giving the owner a bounded destination. No old forward
token is issued or admitted. Caller independently observes original
revision/source, permission/sensitivity and exact native numeric
field range before/after the fresh query and marks the actual reply
length. Opaque native tokens unsupported. The original raw digest
must match; replay the same existing normalization/word primitives
from the original checkpoint and check exact piece interval, boundary
flags and digest. On Busy keep actual acquired input, not reacquire;
non-retryable mismatch consumes the input and needs explicit abandon.
Result remains charged. Installation borrows the pending result and
checks exact original transfer, outstanding serial, still-evicted
descriptor and existing C1/commit fence; Busy leaves pending intact.
Forget/abandon forbids resurrection, duplicate install is stale,
no forward progress or semantic totals advance during recovery.

The extended actual admitted 1,228,800 B / 10,200-piece fixture uses
four history entries, keeps initial evicted metadata while forgetting
intermediate intervals, and restores first/final pieces from fresh
fixture-owned bytes under actual common acquisition credit. The
last word crosses all 300 original pages. Reject same-length changed
bytes, consumed failed reply, duplicate and forgotten late install.
Exercise pressure and commit Busy with actual original ownership.
This is a restricted portable recovery candidate, not native
AX/UIA/AT-SPI refetch qualification or approved production API.
Still needs W2 bounded logical-unit renderer cooperation: preserve
whole-unit dictionary/number/punctuation/role semantics, never
dispatch UTF-8 or transport pieces as independent speech units.
W2 owns reading progress and actual native invocation; D0 approves
combined integration. No automatic pin change, new budget, Complete,
production activation or main merge.

Final local qualification: core 804 passed / 3 ignored, runtime 211
passed / 2 ignored, including all 43 DOC-P01 tests; strict scoped
core/runtime Clippy, fmt/diff/OpenSpec 29/29 passed. Second fixture
publishes 41,943,040 bytes (40 MiB) as one Unicode logical line/word
over 640 original data pages and separate structural closing page,
1,920 immutable pieces, same four-entry history, exact first/final
recovery and pressure/commit/mismatch/forget cases. Targeted elapsed
1.07s in local optimized test run, includes reference rolling hash;
not native latency. Both tests intentionally fill the ledger for
pressure validation, so measured high-water is exactly 33,554,432 B;
no allocator RSS conclusion. Prior 47618361506 all seven standard
jobs passed; optional stress/soak skipped. Server ~7.2GiB free.
Fresh exact hosted CI requested.

## Retained rich refetch result across late Busy — 2026-12-06

Previous d319f780 exact hosted run 47619773996 passed. W1-MAC's
production adapter review identified that the compatibility consuming
ClosedRefetchCredit::finish/finish_table loses the original acquired
result on late Busy. Added ClosedRefetchCredit::stage/stage_table
returning ClosedRefetchWork, which retains actual original AOM root,
optional original table column context, independently observed native
source/range/revision and explicit Permission under the same original
acquisition and build credit. No payload copy, new worker, transport,
directory, or extra budget. Existing consuming fixture API delegates
to the new implementation; its previous consuming Busy behavior
is deliberately unchanged. Native callers requiring retry use stage.

ClosedRefetchWork::prepare validates authority, bounded shape and
actual retained capacity (including table context before hashing),
original digest and exact global extent; invokes the same original
closed block/list/region/table renderer once; stores the measured
unique rendered result under original retained/build scratch credit.
try_finish preserves original raw result on early Busy and rendered
result on late Busy. No reread or rerender is required. The original
bounded measurement and sealing logic is shared with ordinary build
finish; sealing consumes the credit only after final live validation.
Installation remains an independent original transfer/descriptor/
serial fence, and its Retry retains the same sealed owner. Stale,
protected, unsupported or invalid work is discarded, with payload
released before original reservations; abandon the outstanding
directory request explicitly. A staged result is not permission
to speak or perform native calls. The owner must still independently
validate its native revision witness before finish; this seam cannot
prove an opaque provider revision or allocator bound. Original
ClosedRefetchCredit::scratch_pool exposes only the existing scratch
reservation; attach leases to actual backing owners until real release.
revoked exposes the existing original transfer wake.

Expanded actual admitted rich-directory regression exercises early
Busy under live writer with unchanged cache and ingress charge,
prepared result then late Busy, exact retry and installation Busy,
explicit native Permission::Denied rejection and cancellation of a
prepared result (retained charge until actual discard, no publication).
Existing list/region/table replay and 100k-node/40MiB fixtures pass
in targeted 43-case DOC-P01 suite. Tall-table regression additionally
uses retained stage_table with the independently supplied original
column context, no query or reconstruction on late Busy.
Production adoption and native proof remain D0/platform-owner gates.
No new approved pin, main merge, Complete, or activation.

Final local runtime 211 passed / 2 ignored, DOC-P01 43/43,
scoped strict Clippy, formatting/diff and OpenSpec 29/29 pass.
Core unchanged from d319f780's 804 passing tests and successful
hosted run. Server free space approximately 6.6 GiB; no unrelated
cleanup or changes. Fresh exact hosted verification requested.

## D0-approved retained recovery, nested region paths and W2 whole-unit input — 2026-12-06

D0 binding 53c14fa8 approved exact db35c0be for isolated W1-MAC
retained native rich refetch (optional Windows); hosted47621112603
all seven standard jobs passed. Immediate adoption/qualification
request posted in issue 3. Preserve original source/revision/
permission/native backing and actual acquisition/build ownership;
W1 must qualify real native retirement during raw/rendered retention.
Sealed-window charge reduction remains provisional, unchanged.

W3 extends the existing wide-region consumer from one enclosing
region to a bounded actual path of wide announced landmark/quotation
ancestors. No new semantic engine, arbitrary native acquisition,
scheduler or resource budget. Existing closed-block depth limit
(document + up to six enclosing region frames + actual leaf),
per-window node/string limits, root context/staging/build reservations
and original cache ceiling apply. Actual admitted Enter opens a
streamed wide region with known direct child count (32+); actual
Leave closes it. Parent child ordinal advances only after its
nested subtree's real close; final-leaf windows wait for every
required cascading ancestor close, even across admitted pages.
Small complete subtrees continue through the original bounded
path. Reuse original Builder classifier, entry/end renderer and
closed child semantics. Reject inline/empty/unknown or otherwise
unsupported splits instead of inserting announcements or boundaries.
The existing one-region builder delegates to the same path renderer.

New nested region window descriptor preserves actual opening/closing
flags and absolute extents in fixed-size slots, including all nested
closures. Refetch reconstructs exactly the original bounded path
and validates original digest, flags, closing offsets and total
extents. visit_region_window_spans produces borrowed original
ordered absolute spans: each global enclosure follows its actual
closing-line span, not all enclosures appended after a cascade.
The local VirtualBuffer never fabricates a locally starting span for
a container that began in another window. Single-region compatibility
descriptor preserved; nested request/extent metadata is new and
requires D0 review before native pin adoption.

New 1,126-node admitted-record regression includes wide initial
quotation, intervening paragraphs, nested quotation and navigation
landmark, 1,024 inner leaves, cascading three-region final close,
and surrounding paragraphs. Exact full-reference text, line speech,
words, sentences, paragraphs, spans in original order, landmarks
and bounded closures; capacity-three resident directory; fresh
exact original-path refetch through retained rendered Busy; separate
raw result held under live writer then original epoch retirement,
unchanged original charge until discard, stale result rejected with
no query/render/installation, final ledger drain zero. Peak charged
9,783,424 B (not allocator telemetry). Prior portable rendered
cancellation remains covered; actual native retirement and backing
release qualification belong to W1 owners.

W2 handoff: PlainLogicalUnit::Word/Line, PlainUnitExtent, and
non-cloneable charged PlainUnitReader from an actual resident
closing piece. Original closure fixes object/occurrence/logical
line/absolute normalized field extent. Demand if closure evicted,
Unknown if missing. Reader holds closure and at most one input pin,
borrows only contiguous scalar-boundary slices inside exact extent.
input never advances; consume requires exact pending range under
original short authority fence, Busy preserves ownership and
progress, eviction/forget cannot invalidate an already retained
pin, retirement rejects before advancement. Exhausted only at
original closed-unit end. DocumentReadingBinding::open_plain_unit
and plain_input validate original registered command lane/transfer
before and after lookup. No output authorization, dictionary/
number/punctuation rendering, native invocation or actual speech
progress in these APIs. W2 must retain its own renderer/session
identity and commit only on actual native progress; input consumption
is not native completion. No independent cursor or output queue.

New complete resident line/word test compares exact original legacy
word slices through actual registered reading binding, including
Unicode/punctuation/decimal word rules, multiple input pieces,
retained pin after forget, cancellation rejection and final drain.
Extended only the affected 1.17/40 MiB history cases: closed whole
unit extent, Demand -> exact original recovery -> Busy input retry,
wrong consumption rejected, forgotten interval remains Unknown.
The 40 MiB test does NOT claim complete replay/reading of forgotten
interior metadata. A general replay strategy and W2's bounded
whole-unit renderer remain required. Arbitrary nested list/table/
inline/unknown-count/small-ancestor oversized shapes, native
allocation attribution, final host/output acceptance remain open.
No main merge, Complete, production activation or budget change.

Final local verification of the successor: 804 core / 213 runtime
passed, 3 / 2 existing ignored, zero failures. All 45 DOC-P01 cases
pass. Strict scoped core/runtime Clippy, fmt, diff and OpenSpec
29/29 pass. Server ~6.7 GiB free, no unrelated cleanup. New hosted
verification requested. Exact approved db35c0be remains separate.

## Mixed streamed lists/tables, narrow ancestor attestation and two-pass input

Prior 892e33b2 exact CI47623121589 all seven standard jobs passed.
D0's separate combined W2/W3 isolated reference 86d57c5e corrects
the unified DocumentEpoch watcher in c0a33a0f; W3 has not edited or
repinned that authoritative integration branch.

The original bounded region path now supports a terminal streamed
List (one actual complete item) or Table (one actual complete row).
List uses the same announced list start/end, real independently
observed item count, and original list-item renderer/depth. Table
shares render_table_row_into with the existing top-level table
renderer; TableWindowProgress checks original dimensions, row order,
first column header/absence, and maximum columns in both paths.
A table closing extent ends at its actual closing line, before any
enclosing region's closing announcements. The original row metadata,
directory cell navigation and digest-bound table context are
preserved. Absolute ordered span projection interleaves each real
list/table enclosure with its actual closing line and enclosing
region closures. No synthetic complete TableGrid is published.
The current terminal list/row must still be a bounded complete
semantic leaf; arbitrary split list items, inline flows and tables
with oversized individual cells are explicitly unsupported.

New explicit attest_streamed_region/attest_streamed_list_items/
attest_streamed_table methods permit independently observed
nonempty narrow direct-child extents when total subtree size exceeds
one closed window. Existing wide methods preserve their old count
threshold. Without explicit observation, ordinary narrow subtrees
retain the existing whole-block path. One container observation per
original page, charged in existing page layout, actual Enter object/
occurrence/count/role required, original coverage verifier still
checks actual structural order and children. No new cache budget.
Native owners must independently establish the direct-child
eligibility/context before announcement; attestation is not proof
that an arbitrary native shape can be safely streamed.

New mixed fixtures use the same original admitted records and
full-reference oracle: 1,126 nodes with 1,024 list items; 3,174
nodes with 1,024 table rows and late column header; 99 nodes with
two narrow ancestors and 20-row table (total subtree exceeds
closed-window node limit). Exact normalized text, line speech,
words, paragraphs, sentence positions, original spans and bounded
closures, landmarks/list items; table cell offsets/header values
and exact row lookup/demand/refetch. Each retains three directory
slots, exact fresh nested-path recovery on Busy, original epoch
retirement with retained raw result, final drain zero. All three
new cases peak ledger 9,783,904 bytes (not RSS). Narrow fixture
initially used hardcoded wide last-row index; corrected test
parameter rather than weakening navigation semantics.

W2 requested repeatable original unit traversal. PlainUnitReader
now supports one rewind_after_preflight only after the complete
original unit has been consumed and no input pin is pending. The
same closure pin, state, range and original commit fence remain.
DocumentReadingBinding adds rewind_plain_unit and consume_plain_input
with exact original registered lane/transaction validation. Preflight
and render are distinct logical passes, not repeated acquisition
on Busy or native completion; no speech/cursor authority is granted.
The complete resident line/word fixture compares both passes to
the original reference, rejects premature/repeated rewind, preserves
the end cursor on Busy, and rejects retired authority. Unknown
interior remains Unknown on either pass. Need D0/W2 review for
authenticated bounded replay anchors spanning forgotten intervals;
do not infer original source ranges from normalized byte offsets
or introduce a second budget/cache.

PlainRefetchCredit now freezes the original reply when its
initialized length is reported (Busy allows retrying that length
acknowledgment, not reopening native destination), freezes the
original independent observation, and supports prepare/finish with
a retained immutable rendered piece. Early Busy preserves raw
input, late Busy preserves both raw and rendered owner and charges,
nonretryable rejection discards both, final installation retains
its independent exact descriptor/serial fence. The affected
1.17/40MiB tests check no writable reply after length, actual
pressure, live writer Busy after preparation, exact recovery and
drain. No repeated acquisition or render under late contention.

All 48 DOC-P01 tests and strict scoped core/runtime Clippy passed
on aiserver. Provisional sealed-window charge reduction unchanged;
larger descriptor sizes are included in existing checked capacity
measurement. New exact hosted verification required. No native
successor pin, production activation, Complete, or main merge.

Final exact local qualification: 804 core / 216 runtime passed,
3 / 2 existing ignored, zero failures. DOC-P01 48/48, strict
core/runtime Clippy, fmt/diff and OpenSpec 29/29 passed. Initial
OpenSpec invocation lacked npm-global PATH; reran successfully
with pipefail. Server approximately 6.6 GiB free. All work on
aiserver; no other worktrees or native pins changed.

## Next review candidate: bounded complete two-pass nonresident input

D0 accepted b13f9cf2 after exact hosted47651894914 (all seven
standard jobs green) and W2 restricted phrase/silent source
6e55e1b6; combined isolated 42c7ca92 is D0-owned and unchanged
by this lane. Previous portable 86d57c5e passed all nine jobs,
including stress and soak, and was promoted by D0 to d6c20810.
No new native or combined pin is assumed here.

Optional reserve_published_plain_field_with_replay_history
separates exact checkpoint capacity from the resident text owner
limit within the SAME exclusive original publisher and SAME cache
ledger. The old API retains its original equal limits (0..256).
New opt-in limits: resident 1..256, metadata at least resident and
at most 16,384 slots, or both zero. This is a proposed logical
metadata-slot ceiling, not an increase in the byte budget.
Reserve exact Entry capacity before allocation/one-shot claim.
Full metadata or resident capacity blocks forward preparation
without consuming original input; full resident capacity also
blocks refetch installation, preserving the exact pending owner.
Eviction retains the existing original descriptor, source page/
record, numeric fragment extent and SHA256, piece digest and
normalizer/word scanner checkpoint. Explicit forget still destroys
that metadata and gives Unknown; no resurrection of truly forgotten
intervals, guessed native coordinates or implicit snapshot renewal.
Monotone committed ordinals and logical endpoints permit binary
lookup by piece, normalized byte, closed word and line closure;
empty text/zero-word pieces never supply a false range. Count and
metadata-charge observers report exact logical slots and existing
ledger reservation, not physical RSS.

New actual admitted 40MiB plain-field fixture retains 1,920 exact
checkpoints, four resident slots; actual metadata lease 1,812,512 B
(944 B per entry plus 32 B margin). Distinct alternating interior
source pages, independently checked original numeric UTF-16
fixture range, same exact raw/piece digests. The original registered
DocumentReadingBinding/PlainUnitReader preflight and render traversals
each reconstruct all 41,943,040 original normalized bytes, matching
reference hash, true single closed logical word, without whole-unit
allocation. First/final owners retained between demands, at most
three directory entries during traversal (four at pressure test).
3,836 distinct fresh demand recoveries across the two passes.
The current recovery granularity can reread the same original
fragment for distinct pieces/passes; not a native performance claim
and no repeat acquisition/normalization due to Busy. Full directory
test retains the same pending owner/charge then installs after
eviction, no progress changes. Invalid limits and actual cache
pressure reject without claiming publication or leaking charge.
Changed-content, late writer/commit Busy, exact restore, explicit
forget/late install and final cancellation/drain checks preserved.
Prior 1.17MiB/40MiB explicit-forget cases remain unchanged in
behavior. Fixture publishes same live observation during the
long replay after an initial generic failure consistent with lease
expiry; no authority renewal to a different revision/generation,
freshness/deadline modification or bypass.

The bounded metadata option enables complete replay when all
original checkpoints fit; it does not solve arbitrary forgotten
history beyond reserved metadata capacity, opaque native coordinates
or native revision authority. Actual W2 pronunciation preflight/
render integration, original session/dispatch and native completion
remain W2/D0 gates. Native owner must independently observe before/
after revision/permission, and preserve backing and retirement.
A more compact per-fragment range checkpoint strategy may reduce
the 944-byte descriptor density and repeated distinct demands;
review before making this the default. Arbitrary oversized individual
list items, inline runs and cells remain unsupported. D0's opt-in
native real-writer contention seam is separately coordinated with
W2/W1-MAC; no new general lock access in this change. Provisional
sealed-window charge reduction unchanged. No new byte budget,
production activation, Complete or main merge.

Final local qualification: 217 runtime passed / 2 existing ignored,
49 DOC-P01 cases, strict scoped runtime Clippy, fmt/diff and
OpenSpec29/29 green. Core source unchanged from accepted b13f9cf2
(804 passing core tests). Old generated test executable cleanup:
435 MiB reclaimed after verifying no active processes or shared
links; current runtime executable rebuilt. Root free ~6.6 GiB.
Exact successor hosted verification requested; no approval implied.

## Practical navigation and stable semantic coordinates

D0-approved b3f44ca4 exact hosted47655721393 all seven standard
jobs passed. W2's independent controlled nonresident reading
581a91ba now demonstrates genuine controlled terminal checkpoints,
not global cursor commitment. This successor provides the requested
read-only coordinate mapping for common reconciliation.

PlainUnitReader.global_unit and DocumentReadingBinding.plain_global_unit
derive the exact normalized global byte interval and logical line from
the retained original closed-unit pin and original transaction. Only
the existing admitted unnamed Document with one unadorned plain
Paragraph is supported: each prior nonempty original line contributes
one actual newline in the legacy VirtualBuffer. The field-local offset
plus observed line ordinal is therefore the exact legacy byte offset
in this restricted shape. No arbitrary paragraph base, native offset,
or new authority is inferred. Wrapped Unicode line/word regression
compares all units and both passes against the full reference and
rejects retired original authority. Coordinates do not depend on
input progress; W2's genuine terminal/reducer fence remains mandatory.

Closed-window assembly records actual admitted Enter identities
(node ID, ObjectRef and original preorder occurrence) for all
bounded nodes, including retained real ancestor context. The fixed
32-slot original-node map shares existing staging/build/retained and
directory capacity reservations; no new cache, worker or budget.
It is retained in the exact directory entry across eviction and
digest-bound refetch. Repeated semantic IDs are ambiguous, not
converted into native tokens. Stored object identity is original
evidence, not a fresh native identity witness. Host owners must
independently validate current provider identity and authority.

ClosedCursorAnchor/ClosedCursorLookup provide exact global UTF-8
and line coordinates, original object/occurrence, local offset and
original transfer/range. closed_cursor_anchor maps the existing
buffer selection, closed_focus_anchor accepts an independently
observed object and occurrence, restore_closed_cursor preserves
the original selected identity even if an enclosing object and
child share the same text start. Invalid identity/coordinates
reject, evicted windows return Demand and forgotten windows
Unknown; unsupported shapes remain explicit errors. Reading binding
wrappers check original registered lane/transaction before and
after lookup. No independent cursor, focus action, command route
or new host runtime. Actual native focus synchronization and
reducer adoption remain W1-HOST/W2/D0 integration gates.

Existing structural search adds original list-item, block-quote
opening, form-control, button, edit, checkbox, radio, combo, slider
and tab-stop indexes. Quote opening is recorded by the same
original container renderer (including streamed openings, never
closing announcements); new vector is included in retained buffer
accounting. Ordinary closed form groups and controls inside bounded
blocks use the existing renderer; standalone cross-window leading
control labels are refused because legacy label suppression can
depend on earlier text. Existing attribute and sensitivity guards
remain; no arbitrary form fields or independent action authority.
New admitted form fixture checks full-reference text, speech,
words, paragraphs, sentences and spans, exact structural offsets
and original focus object identity for six control types. Exact
anchor recovery survives eviction, actual held live writer during
installation, and original epoch retirement with old result pinned;
final ledger drain zero. Existing shared-source fixture verifies
table anchor and quote/list/landmark navigation, wrong object and
coordinates, Demand, recovery and forgotten Unknown. No claimed
real-browser or native provider result.

All 49 previously accepted DOC-P01 regressions passed with the
new navigation mapping; new ordinary-form regression passed;
strict scoped core/runtime Clippy passed. A test-only borrow
drop-order error was fixed, no production gate weakened.
Final complete local verification in progress. Native owners'
actual provider acquisition, revision retirement, host installation,
contended reducer/terminal integration and resource optimization
remain outstanding. Metadata density and acquisition amplification
not yet improved by this change; original 40MiB replay not
requalified as a separate milestone. No activation, Complete,
production pin or main merge.

Final exact local verification: 804 core / 218 runtime passed,
3 / 2 existing ignored, zero failures. DOC-P01 50/50 including
new form fixture; catalog 7/7, strict scoped core/runtime Clippy,
fmt/diff, OpenSpec 29/29. Remaining ~6.3 GiB root free.
The new "group" ARIA protocol literal is explicitly classified
nonspoken. Hosted successor CI requested. Native end-to-end
acceptance, dynamic browser behavior, common cursor integration
and compact fragment metadata/query optimization remain open.

## Recovery efficiency and corrected practical navigation reference

D0's source-policy finding in d955bad7 was a test-only expect in
the original word-line oracle. ed9b0b0b replaces it with fallible
error propagation without skipping missing words. Exact hosted
47678597807 succeeded. D0 common f5276bf2 remains separate and
unchanged; W3 does not repin platform or W2 lanes.

CompactPieceDescriptor removes the redundant transfer keys in
every retained source page header and its requested/next
continuations. The original common transaction key is checked
when admitting the descriptor into history. Preserve original
sequence, continuation identity and optional native range, source
record, object/occurrence, all normalized/raw coordinates and
closure flags; reconstruct the exact public descriptor only at
lookup/comparison boundaries. This is metadata, not a forward
admission token. Original public API and checkpoint slot limits
remain unchanged. Same charged allocation for fixed history;
measured x64 entry size 464 B rather than 944 B. Actual original
1,920-slot lease 890,912 B rather than 1,812,512 B (50.84% less).
Not allocator telemetry. Further deduplicating per-fragment
scanner/extent metadata is possible but not required for this
preview improvement.

Opt-in PlainRefetchCredit.finish_retaining_fragment keeps the
actual already-reserved frozen acquisition alive after preparing
a pending piece. It still cannot reopen its native destination.
DocumentPlainFieldBuilder.reuse_plain_fragment retargets only to
the next adjacent known evicted original piece of the exact same
page/record/fragment extent and original digest, after the previous
exact demand actually installed. Original transfer instance,
serial, retained bytes, native observation and C1 validation
remain mandatory; abandoned, forgotten, stale or unrelated work
cannot claim the reuse path. New demand serial, same underlying
acquisition. Different source fragments or nonadjacent pieces
require normal fresh acquisition after dropping the retained
credit. No independent cache, worker, provider call or budget.
The original full raw digest is verified once on the frozen
acquisition; each piece retains its own original normalization
checkpoint, output extent, flags and digest validation. No
normalization is repeated after late Busy. Retargeting performs
no native/render work under the commit lock. Rendering still
reserves its own charged piece output. Old finish API drops raw
as before. The opt-in caller must retain native backing leases
where applicable and release the original credit at fragment
boundary or retirement; reuse does not independently establish
fresh native revision/permission. W2 FencedPlainRefetch can adopt
this only after D0 reconciliation, with exact original session
binding and actual provider retirement, not a second cache.

Affected two-pass 40 MiB regression now exercises the optimization:
3,836 distinct demand recoveries still produce exactly the original
bytes/words and unchanged progress. 1,280 controlled source-fragment
queries versus 3,836 previously, 83,886,080 acquisition bytes versus
251,396,096 (=3836*65536), 66.63% reduction. Original distinct
alternating source contents, exact independent numeric range checks,
four resident slots and two resident directory entries between
demands. Same original worker held while reusing; fresh worker only
after actual drop. Full-slot/late-install Busy and original recovery
negative cases retained. Retargeting under actual live writer Busy
keeps original request and charge. Explicit cancellation of a
reused raw acquisition plus prepared adjacent piece under live
writer leaves charge intact until actual discard; late finish stale,
no reopened destination or publication, abandon and ingress/cache
drain exact. Retarget before prior installation returns Busy.
Controlled measured first recovered content 786.616 us, total
two traversals 1.766520314 s, all-runtime test elapsed 3.80 s.
This includes local fixture copy/hash/normalization; not actual
native query, provider RSS, GUI first-content or acoustic evidence.
Peak charged 32MiB includes deliberate pressure reservation.

Final local runtime 218 passed / 2 ignored, DOC-P01 50 cases,
strict scoped runtime Clippy, formatting/diff and OpenSpec 29/29
passed. Core unchanged from navigation qualification (804 passing,
7 catalog). Exact hosted successor requested. Remaining preview
integration is actual native host composition and dynamic browser
updates, original provider revision/focus retirement, W2 terminal
cursor commitment and W1-HOST real native contention. Do not
substitute fixture measurements for those gates. No new budget,
production activation, automatic pin, Complete or main merge.

## Retained resident cursor mapping and common integration preparation

Exact f59452f1 hosted47679541590 all seven standard jobs passed.
D0's isolated common f5276bf2 hosted47678222935 all eight enabled
jobs passed (soak skipped); native product qualification remains
red at previous integrated reference. D0 issue 6 assigns executable
composition to W1-HOST and terminal/cursor mutation to W2.

A real retained W2 resident cursor must not need a second native
acquisition merely because the directory evicted its original entry.
PublishedDocumentSegment.pinned_cursor_anchor and the registered
DocumentReadingBinding wrapper now resolve the exact original
object/occurrence, line and global UTF-8 coordinate from that already
installed immutable pin, using the same original span lookup and
shared coordinate validation as directory navigation. No new cursor,
publication, action authority or native read. The original exact
transfer instance is compared using a Weak identity reference, so
an identically keyed new runtime/transfer is not sufficient. A weak
reference keeps the original Arc allocation from being recycled but
does not retain its value or transfer lease. The retained estimate
conservatively includes the size of that allocation plus Arc margin
within the existing charged window reservation (no additional byte
budget; provisional compaction accounting still applies). The initial
strong-identity experiment failed six existing exact post-transaction
drain assertions by retaining 2312 bytes of transaction reservations;
the correction does not weaken those assertions.

The moved practical_navigation regression preserves the original
form navigation/identity/refetch assertions and adds original registered
binding lookup from a retained pin through actual writer Busy, eviction
and explicit directory forgetting. Directory-only lookup still
reports Unknown; the old caller's actual content pin remains readable
while original authority is current. No forgotten directory metadata
is republished. Independently published same-root changed revision
through existing C1 publish_live_contexts advances original generation
and epoch; both old directory and old pinned anchor reject as stale.
New transaction at the changed revision rejects the old pin; actual
pin drain remains charged until release. This is shared lifecycle
qualification, not evidence of an actual browser callback or native
focus action.

Practical-navigation test moved to a distinct submodule to eliminate
the mechanical append conflict with W1-HOST's committed_reading test
module on f5276bf2. No D0 or platform branch edited. W2 may use the
bound pinned-coordinate query before its original terminal fence,
not transport input or cache admission, and still needs its own final
current-session/reducer check. Native supported bounded acquisition
and exact executable attachment remain W1-HOST/platform-owner
dependencies. For the supported route the existing host must own
the original transaction/directory, drive actual admitted records
and semantic window install, and select resident/demand/unknown via
the original bound reader; never fall back to an oversized legacy
DocumentLoaded when bounded publication is selected. No main merge,
production activation, alternate owner or budget increase.

Final exact local verification: runtime 218 passed, 2 existing
ignored, all 50 DOC-P01 cases, original exact release checks green,
strict scoped runtime Clippy, fmt/diff and OpenSpec 29/29 passed.
Core unchanged from accepted 804 core / 7 catalog baseline.
Server ~7.1 GiB free; no other worktree edits or cleanup.

## D0 third integration: exact issued recovery request and claim lifetime

D0 accepted f5136253 (exact hosted47682568017 all seven enabled
jobs passed) and reconciled it with W1-HOST fa491321 and W3-TEXT
d0eee05f in isolated third reference 5979e6d7. Binding issue6
assigns the narrow original issued-request advisory to W3; no
duplicate host validation, native scheduler, output ownership or
cursor. Previous f59452f1 replay/compaction acceptance unchanged.

Reviewed ee9380d4 Mac common-issued-refetch-review.patch and
associated proposed tests, and Windows 39c4c040 serial owner
turn correction (D0 accepted targeted native ba43e114/89f4a507).
Adopt the exact private request/serial/descriptor/transaction
directory advisory as validate_unclaimed_closed_refetch. Check
original directory/transaction instance and current live authority,
closed mode, exact issued demand, evicted original descriptor and
digest presence, and unclaimed state. Busy is not absence. No
reservation, mutation, fresh serial or authorization of a native
query. reserve_closed_refetch shares this check before its existing
acquisition/build reservation and sole claim. Native caller still
independently validates original host/session and before/after
provider identity/revision/permission. The advisory belongs only
BEFORE claim, not at later acquired/prepared/installed owner turns.
W1-HOST fa491321 validate_native_demand remains the existing host
check; W3 does not duplicate or replace it. After actual reserve,
Busy at native verification preserves the original claimed credit
in the same serial owner. Windows Reserved(credit) and suspended
handoff path reviewed as consistent with that contract. Do not
drop credit then retry reservation, automatically clear claim on
Busy, or submit a second request for the same descriptor. Explicit
withdrawal only abandons its exact original serial.

Also reject a foreign pending install before any directory
withdrawal or entry mutation. Previously a misrouted pending
result could enter the generic rejection/abandon path with an
equal request value even though its transaction instance was
foreign. Preserve the original claim for its owner to withdraw;
the rejected pending value drains normally. Request values alone
remain advisory metadata, not independent runtime authentication.

Expanded existing admitted shared-source regression instead of
another native matrix: exact advisory no charge/serial change,
actual live writer Busy, identically keyed foreign transaction
rejection, full-ledger reservation pressure leaves request unclaimed
and original charge intact, actual claimed owner retained across
writer Busy, stale abandoned serial cannot withdraw successor,
misrouted pending install preserves original claim, original exact
install consumes claim, forgotten descriptor remains Stale.
Existing wrong digest/permission/revision, raw/rendered retry,
cancel and final drain checks remain intact. No repeat acquisition
due to Busy. W1-MAC may use advisory at original request adoption
after D0 reconciliation; W1-WINDOWS should retain already claimed
credit in Reserved/suspended owner, not call unclaimed advisory
on subsequent turns.

W2's genuine terminal/global cursor integration uses the already
accepted pinned_cursor_anchor/plain_global_unit only at original
session and native receipt fences; W1-HOST owns executable
composition and native withdrawal reconciliation. No second
cursor, legacy oversized fallback, activation, main merge or
budget increase. Native end-to-end and actual browser qualification
remain under native and host owners, not inferred from this test.

Exact local verification: 218 runtime passed / 2 existing ignored,
all 50 DOC-P01 regressions, strict scoped runtime Clippy, fmt/diff,
OpenSpec29/29 green. Core unchanged. Root free ~6.7 GiB.

## Fourth integration: same-page link native effect routing

D0 accepted 469a2510 after exact hosted47686977052 PASS and
reconciled it in fourth isolated reference
4a326aa67ef4c3ee65fbed9b04ca7060a760d330. Exact common CI
47692731057 all eight enabled jobs PASS (soak skipped). No
changes to approved request/claim lifetime or resource budgets.

Reviewed W3-APP 4f41ee45 and targeted native47686916202.
Both Windows architectures built successfully; ChromeModes and
EdgeModes failed independent action effects, and chess failures
remain separate. Prior independent trace on U then Enter
announced Silver link and recorded Enter PassThrough, not a
native effect. The exact fixture uses a same-page href="#end"
with onclick changing the DOM title to "AllAloud Web CI linked
meadow". The existing Command::Enter explicitly excluded a
same_page link from ApplicationActions.activate, then attempted
VirtualCursor.activate_current_link. That virtual helper can
only move a buffer cursor to a local fragment target; it cannot
invoke a DOM handler, and the provider may supply an absolute
same-page href which the local fragment helper cannot resolve.
This is a concrete routing omission; it does not prove that
the subsequent native operation or browser will succeed.

Narrow core correction: all links now use the existing original
ApplicationActions.activate branch on Enter, including same-page
links. A successful request is handled by the existing async
adapter and does not also jump the cursor or focus an invented
target. WindowsActions::act already extracts the captured IA2
uniqueID or UIA runtime ID, queues its existing default action,
and the existing worker resolves original identity and rechecks
page origin before performing it. No changes to native action
authority, adapters, provider identity, interception, or queue.
Queue acceptance is NOT a DOM effect receipt. If no request is
accepted, the legacy local fragment fallback remains virtual-only;
standalone/replay behavior preserved. No changes to checkbox,
submit, forms-mode, or speech claims.

New portable regressions navigate with U then actual Enter,
test both fragment-only and absolute same-document hrefs,
require exactly one original selected link activation and no
invented local cursor movement on accepted request, and confirm
the standalone no-adapter fragment jump still reaches its true
local target. They use existing recording actions, not native
effect simulation. Exact prior failing fixture is unchanged.
Initial offline core compile was blocked by cleared registry
sources (missing locked aho-corasick 1.1.5); restored selected
locked core dependencies via ordinary Cargo path, no new checkout.
Local targeted 2/2, complete core 806 passed / 3 existing ignored,
catalog 7/7, scoped strict core Clippy, fmt/diff, OpenSpec29/29
PASS. Runtime source unchanged; previous accepted218/DOC50
not re-reported as a new run. Approx 9.9GiB root free.

W3-APP should reconcile this narrow source delta with fourth
reference and unchanged actual ChromeModes/EdgeModes independent
title/foreground/handle oracle on both architectures. Keep
checkbox Space and submit Enter distinct, preserve dependent
submission's failure meaning and original failed receipts.
Native owner should inspect existing exact default-action
failure diagnostics if DOM effect remains red, not bypass with
injected click or reinterpret queue acceptance. W3 core routing
fix is local-qualified, actual DOM effect remains unqualified.

W2 owned continuation review: existing PlainUnitReader,
DocumentPlainFieldBuilder, PlainRefetchCredit and PendingPlainRefetch
are already owned nonclone values, with short per-call transaction
and/or binding validation. Move the SAME original builder to the
outstanding refetch state and return it after exact install or
explicit withdrawal; do not replace it or reopen its initialized
native destination. Busy preserves acquired/normalized owners and
exact serial. Retire original session on nonretryable abandonment;
builder Drop cancels an incomplete publication. No W3 API change
needed for the W2 ownership refactor currently specified.
PlainGlobalUnit is restricted to the qualified original plain
shape; pinned_cursor_anchor is read-only coordinate evidence
from original retained installed pin. Both must be checked by
W2 at genuine native terminal/current-session and host reducer
fence, not committed on input exhaustion. No duplicate reader,
native owner, activation, Complete, budget increase or main merge.
