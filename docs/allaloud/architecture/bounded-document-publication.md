# D0 binding correction — bounded incremental native documents (DOC-P01)

Status: OPEN production defect; implementation authorized, not qualified.
Source: W1-WINDOWS handoff at a97c4e4cd72696552cb849b7584121129ddc1796,
production checkpoint 44e8260e4a43d2c129c842b0caff3e2daf9aaf87.
Performance artifacts 15960150120 (x64), 15959408712 (ARM64),
run 47583680907. Capture completed in 1427/2103 ms after focus text
acquisition 4830/4478 ms; publication followed by event byte-budget
exhaustion, RuntimeFault, exit 1. Exact rejected allocation, depth and
aggregate occupancy not measured separately. This is distinct from
LAB-P01–P05, all of which remain open. No native gate bypass.

## Source diagnosis and architecture decision

At accepted 5575fab4: event_budget.rs MAX_EVENT_BYTES is 4 MiB both
for a retained event and aggregate QueueBudget; Counter also caps depth
at 128. DocumentLoaded owns title and recursive AomNode; PagePartsLoaded
and PageElements own vectors of nodes. events.rs bounded non-mouse
overflow faults the session, including ordinary document payloads.
send_live still uses this path. host.rs off-engine builds have four
count permits but no corresponding end-to-end byte bound; BuiltParts
retains base, parts and derived buffer. VirtualBuffer::from_aom_owned
can retain multiple representations. Therefore merely splitting a
completed giant tree into events or changing the overflow branch would
not implement bounded acquisition or retention. Existing replay events
and their semantics remain intact, including true critical overflow
faults. New live path extends existing AOM/VirtualBuffer, C0 authority,
C1 registry and reducer; no second semantic document engine.

Use credit-controlled resumable document transactions, not full-tree
events, unbounded staging or a larger queue. Document transport capacity
is not a maximum document length. Separate content plane and control
plane, sharing the existing ingress budget or an explicitly partitioned
sub-budget, never an additional unaccounted queue. Prefer demand-driven
bounded provider pages and incremental immutable/indexed segments
installed off-engine. Compare pull-only and bounded push with explicit
credits on the same fixtures; default to consumer-issued credits.
Use the existing 1,000 nodes OR 1 MiB retained allocation per page
(whichever first), 32 MiB active document cache, 256 ingress items and
4 MiB ingress bytes; existing provider query, token, depth and command
limits remain. These are initial existing ceilings, not targets to fill.
Do not increase budgets, truncate documents, silently omit large nodes,
disable accounting or increase test timeouts to get a pass.

## Normative transfer contract

Names below specify semantics; Rust spelling is subject to D0 review.
A transfer key comprises original C0 session, provider incarnation,
process/window/root identity, DocumentGeneration, document revision,
transfer ID and source sequence; revision/base revision is explicit.
Legacy DocumentEpoch may bridge compatibility but cannot attest native
identity. Begin establishes declared snapshot/delta, base revision,
stable root/anchor, unknown or known extent and completeness. Only the
registered native owner establishes authority; never restamp on arrival.
Every page carries original key, sequence, stable semantic anchors,
parent/child/order relations and bounded continuation. Source-native
range token stays opaque and revision scoped, single use where required.
Separate text fragments from structural records so a single oversized
text/name or wide subtree is losslessly representable; fragment on valid
encoding boundaries, preserve native offset mapping, reassemble logical
units across chunks without fabricating whitespace, roles or children.
No depth-limit workaround by allocating a huge recursive tree. Use
iterative bounded traversal/segmented representation; unsupported
provider shapes explicitly classified, never treated as complete.

Lifecycle: Begin -> Building/Partial -> Complete OR Cancelled/Failed/
Superseded; a bounded, content-free terminal records exactly one outcome.
Chunk acceptance is not document readiness. Check source/generation,
permission, sensitivity, revision and credit before acquisition, admission,
build and atomic install. Validate sequence, gaps, duplicates, overlaps,
parent links and continuation ownership; duplicate cannot double charge,
missing data cannot mark Complete. End requires verified provider end
and all admitted sequence/coverage obligations; no guessed total. Deltas
apply only to matching base revision; otherwise bounded resnapshot.
Stage a coherent revision and atomically publish immutable segment/index
state and completeness at each validated usable commit. No partially
mutated tree exposed; stable anchors survive only with independent
identity/revision evidence. A new revision invalidates old action/output
authority even if old read-only view remains visible as stale. Partial
navigation uses known committed coverage only, requests missing ranges
on demand, never reports false end or missing element. Whole-document
element lists/search/count/selection require complete coverage or explicit
partial status and resumable operation. Complete means verified logical
coverage, not that every segment is simultaneously resident. Eviction
may require revision-pinned refetch; if provider cannot guarantee that,
cancel/resnapshot and expose explicit partial/unavailable, not silently
mixed revisions. No persistent spill of ordinary/private document content
by default; any optional spill policy needs independent privacy approval.

## Admission, prioritization and resource ownership

Reserve bounded credits BEFORE native acquisition/allocations; credit
covers inline and nested capacities, metadata, retained native handles,
scratch, derived indexes, construction copies, old+new revisions,
in-flight and completed-uninstalled builds. Charge each allocation
once per actual owner, transfer reservation atomically on ownership
change without a gap or double-free; charge real copies separately.
Document cache limit includes resident, staging, pinned and pending
build allocations, not just installed lines. No unbounded native
snapshot or clone before admission; opaque provider allocations outside
reader control measured separately, time/handle bounded and quarantined
on stall. Checked arithmetic, depth/handle bounds, RAII reservations,
high-water and actual allocation/RSS measurements distinct. If a single
native API cannot return bounded results, classify that capability and
provide a safe range/window alternative where available; do not silently
truncate or claim success.

Reserve essential event slots AND bytes from within current ingress
limits; bulk never consumes emergency, lifecycle, focus or command
headroom. Derive measurable reserve sizing and fairness with portable
stress tests; no blanket priority downgrade for focus or protection.
Credits nonblocking; no waits/COM/AX/DBus on keyboard or event callbacks,
no engine lock while acquiring/building, no busy-loop retries. If no
credit, return explicit WouldBlock/RetryLater; if generation retired,
Stale/Cancelled; invalid oversized chunk returns typed InvalidChunk
and bounded reslice/cancel, never fatal solely due to logical length.
Do not alter existing general critical overflow or command pairing rules.
Wake producer on released credit with bounded coalesced signals,
prioritize current visible/cursor/explicit navigation demand over
prefetch, cancel background/superseded transfers; no starvation of
essential observations or current user-requested document work.
Use C1 lifecycle control independent of bulk queue; stop, protected
transition, permission loss, provider retirement and document replacement
revoke outstanding transfers before further content acquisition/publication.
Provider stalls retain in-flight charge until actual return/helper exit;
never spawn unlimited replacements. Cancellation releases queued/staged
credits exactly once, active worker charge only when ownership ends;
late results discarded before publication. Independent emergency stop
remains available. Sensitive/unknown content rejected before queue,
cache or export; content-free diagnostics only. Final W2 origin/epoch
fence still required; document commit does not authorize speech or input.

## Ownership and implementation sequence

D0 owns shared ABI/admission/host changes and integration. W3-WEB is
authorized EARLY for this narrow correction under existing
evolve-shared-document-navigation, not for full W3 release or live browse.
Worktree allaloud-document-publication, branch
openspec/implement-bounded-document-publication. W3-WEB owns segmented
AOM/VirtualBuffer/index and document transaction implementation plus
portable fixtures; may propose narrowly scoped event_budget/events/host
patches in this branch, but D0 reviews interfaces and serializes changes
with W2 (which already edits events.rs/command_admission.rs); no unilateral
frozen interface modification. W3-TEXT is a future canonical work package, not an active agent. W3-WEB
implements the minimum document-specific range/offset/fragment and bounded
continuation semantics required for DOC-P01, with D0 review and native
owner input. Do not wait for W3-TEXT or expand into general editing,
review or text navigation. Preserve a documented handoff for eventual
W3-TEXT adoption; no full W3-TEXT launch. W1-WINDOWS owns UIA/IA2 bounded capture and original
tickets, stage instrumentation and native regression. W1-MAC owns AX
provider pagination and W1-LINUX owns AT-SPI range/children retrieval;
each uses same interface and explicitly reports provider capability
limitations. W2-OUTPUT owns output invalidation/commit; coordinate shared
origin boundary, do not conflate document transport with speech queues.
Existing passive work continues. No W1 agent creates a private bulk route.
Shared checkpoint first: compile-checked producer/consumer examples,
credit/terminal contract and deterministic test harness. D0 accepts pinned
shared interface before native adapter convergence; then portable
implementation, native adapters, exact combined qualification. Keep
legacy standalone/replay path, no mixed active interception, no main merge.

## Required regression gates (all OPEN)

1. Reproduce accepted failure with retained accounting instrumentation:
   distinguish per-event size/depth, aggregate queue full, and in-flight
   bytes; record exact fixture, source, sequence and phase without content.
   Windows lab LargeDocument original assertions unchanged.
2. Independent synthetic fixture: 10k, 25k and 100k+ nodes; retained logical
   size >4 MiB and >32 MiB; one >1 MiB logical text field, wide/deep tree,
   Unicode combining/surrogate boundaries, tables/headings/links at
   beginning/middle/end, revision-pinned refetch across evictions. Compare
   bounded versus reference logical traversal/count/order/hash on synthetic
   content; no truncation, false completion or runtime fault.
3. Saturate slots/bytes and hold consumer; credit exhaustion nonfatal,
   critical focus/stop/command ordering preserved; progress after release,
   no spinning/unbounded retry; measure p50/p95/p99 first usable,
   demand navigation, queue delay, interruption and cancellation latency
   against existing safety-performance targets. Verify simultaneous
   documents, demand over prefetch, no starvation under sustained activity.
4. A->B->A, same root new revision, permission/protection transition,
   provider restart/stall, duplicate/reordered/missing chunk, wrong base,
   cancel-before/after reserve/build/install and late completion: no stale
   cursor/action/output or mixed revision; exactly one terminal, all credits
   recovered after true drain; stalled calls remain charged.
5. Track per-stage retained high-water, aggregate ingress and cache,
   build/copy/native handle budgets, RSS and actual allocations separately.
   No hidden full-tree creation, unbounded build result or cache; preserve
   original 4 MiB, 256, 1 MiB/1k and 32 MiB ceilings. Existing command/
   ingress stress, reference parity, OpenSpec, full portable CI unchanged.
6. Exact x64 and ARM64 LargeDocument native runs: existing readiness and
   graceful stop must pass, independent fixture start/middle/end traversal
   and revision transition evidence; measure focus text separately (4.5–4.8s
   observed). Add AX and AT-SPI native fixture equivalents, report blocked
   environments separately. Firefox/Edge/Chrome or supported webview
   provider identity explicit; no acoustic or physical pass from synthetic
   tests. Preserve lab failure seals and separate native product gate.

Rollback to separately qualified passive/legacy configuration only after
independent disarm/cancellation and drain; old oversized live document
path is not a qualified large-document fallback. DOC-P01 closes only
after D0/chief review of exact portable and native evidence, not a single
successful publication or green compilation.

## D0 Linux checkpoint review

Accepted incremental evidence: a2d80badea77988c2728d97d0a3fa9bf4b45491f
(passive focus normalization) and f3b336816e01bb46d0a4a30ca4c73a2ac8398da4
(independent synthetic AT-SPI-shaped D-Bus range fixture). D0 independently
ran the latter exact fixture from git archive: PASS for sampled indexed
children (100001 logical) and bounded text (600000 scalars, 1350000 UTF-8
bytes, 1024 scalars/request, 4096-byte bound). 179.9 ms includes process
startup; no real-provider or latency qualification. Inotify resource
warning persists; investigate separately, do not alter host limits blindly.
CI 47586200865 targets a2d80bad, not f3b33681; latest fixture requires
exact-revision regression evidence. No runtime merge or DOC-P01 closure.

Native seam requirements accepted for interface design, not ABI freeze:
registered bus/provider and object lifetime, content-free sensitivity
classification, bounded indexed child and text range operations, original
authority/revision evidence, retirement/cancellation and reply accounting.
A bounded request alone does not prove bounded received/decoded allocation;
measure transport, deserialization and native handle costs, reject providers
that cannot honor bounds, and do not infer revision from counts or path.
Use existing provider owner/request and document credit ledgers, not a
second native queue. Test provider disappearance, mid-range changes,
late/oversized replies, missing child and Unicode boundaries; exact full
logical traversal/refetch remains required. D0 reviews the W3-WEB proposed
common port before platform adapters converge. Continue independent passive
native implementation; no new active W3-TEXT agent or blocking dependency.

## D0 Windows checkpoint 6 review

Reviewed 86aa5aeb9599dc895588a8b42f8f376814502d32. Accept the fixture-only
MSAA AccessibleChildren capability probe as incremental implementation,
not a qualified native producer. Fixed 64 VARIANT slots, validated
returned count/types, before/after extent checks and cancellation checks
bound caller scratch and references per call. Locked windows 0.62.2
extensions implement VARIANT Drop using VariantClear; no extra manual
clear on the same owning value. This does not establish bounded opaque
provider allocation, actual COM release on all error paths, or deadline
interruption. Native test checks returned counts at indexed positions,
not exact distinct child identities; add independent order/identity
oracles and dispatch-object ownership/release tests (including partial,
malformed, cancelled and failed calls), and retain original provider
lifetime. Arithmetic extent >100k is not a native >100k traversal.
Equal child counts do not prove revision; no continuation authority,
Chromium IA2/UIA full-document or active interception qualification.
Native 47586962799 and CI 47586965612 target exact 86aa5aeb; pending at
review, no pass inferred. Earlier instrumented run cancelled; obtain
actual rejection measurements, not an inferred cause. W3-WEB preliminary
167c0b33 proposes original transfer/fragment vocabulary and shared
diagnostics; not yet a pinned credit/terminal port. D0/W2 review remains
required; W1 continues native provider capability and regression work.
