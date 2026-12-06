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
