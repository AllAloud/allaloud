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
