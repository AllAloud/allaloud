# W1-MAC initial integration checkpoint

Baseline: 5575fab4de65464d0c393ae6d1d2ac6b837b1c58.
Reviewed pilot: 252eb385489e84b4362fda20e24b338dd0dd16f5.
Reconciliation merge: 9df785ca566afd79ee9342db9f1cfe7bd7be1fcc.
The design and specification retain D0's canonical additions. The tasks
retain W0's historical checked items and D0's unchecked acceptance gates.
Prior evidence remains historical and is not reclassified as W1 qualification.

Default keyboard route now negotiates SharedHookMode::Passive and accepts
the exclusive InputOwner through KeyboardHook::start_shared on the
native tap thread. It does not inspect event fields, suppress keys, offer
NativeInput, dispatch legacy callbacks, or maintain a second command
queue. Startup refuses the legacy callback contract. Tap termination
retires the owner; unexpected termination signals runtime failure.
LegacyMacKeyboard remains separate historical implementation, never a
fallback in the migrated path. Actual native disposition, paired physical
input and typed focus are not qualified.

D0 review: the reconciliation includes the pilot's existing shared
workspace membership, lockfile, crate-layer declarations and host CLI
changes, with no new unilateral shared interface edits. Review those
merged changes before integration. In particular the historical shared
startup banner in crates/okur/src/macos.rs still lists legacy shortcuts;
replace it with accurate passive status and independent stop guidance.
The native launcher and package README now identify passive-only behavior.
The legacy freshness/epoch constructor arguments are intentionally unused
by the new keyboard path; D0 can simplify the shared wiring later.

Open: typed AX ingress, independently witnessed native authority,
NativeOwner requests, foreground resynchronization, secure-input and
provider recovery migration, W2 publication fencing, physical keyboard,
VoiceOver coexistence, acoustic and full-reader performance qualification.
Do not enable TypedFocus or distribute as a daily-use product.
No new shared semantic registry, contract, scheduler or dependency.
Native and workspace CI must qualify the exact migration commit; prior
pilot run 47190383585 cannot substitute for this.

## Checkpoint 2 — native startup and protected acquisition

Initial native CI 47583623263 failed at host compilation: the pilot
macOS System::serve returned unit while the accepted common host
expects Result<(), String>. The Mac-specific compatibility fix is
e2b5a8087c12424f9047d745c5e5ea4081ffe890, for explicit D0 review;
the shared host contract remains unchanged. Signal listeners are
registered before startup succeeds and the misleading legacy chord
banner is replaced by passive status.

Native acquisition guard commit:
0de326af117afea8d302fc40140b7b893fdaa681.
Check permission/secure input before focus payload acquisition,
guard bounded text and window reads, and recheck before publication.
Protected focus and permission loss use C1 content-free invalidation;
the worker terminates, rather than silently continuing with old authority.
This is a conservative interim policy, not full protected-context
recovery or W2 output fencing. The fixture recovery scenario now
requires synthetic policy denial, old lease rejection and independent
reacquisition before the original two-process recovery test. The
classifier rejects missing denial evidence. No actual TCC revocation,
physical input or acoustic qualification is implied.

Portable classifier tests 6/6; strict OpenSpec 29/29; formatting and
whitespace checks pass. Hosted OpenSpec 47583636287 passed at 0e2b98cc;
workspace CI 47583633832 included a Windows failure and native Mac
failure, with other jobs still running at this checkpoint. Requalify
the new exact revision. Native typed AX ingress and independently
verified process/window/object identities remain open. The existing
event source still uses the compatibility event route, not a qualified
typed capture route. No active interception enabled.

## Checkpoint 3 — exact native evidence and structural scope translation

Hosted native ARM64 run 47584219029 succeeded at
4ead300458d3b846a32bfdc275965ca949f62164. Diagnostic artifact
15960165156 was downloaded and inspected on aiserver: all 11 synthetic
capability rows PASS; physical keyboard, acoustics, application
compatibility and VoiceOver NOT RUN. Guarded capture denial, first lease,
old lease retirement, independent process exit and replacement lease
all passed. Reported old lease retirement 119 ms, new acquisition 217 ms
within the synthetic scenario. macOS 15.8.2 (24H232), Xcode 16.4,
Rust 1.99.0, ARM64. Development package artifact 15959758349.
These are not full reader or physical recovery latency measurements.
Hosted OpenSpec 47584221196 passed. Workspace CI 47584218989 passed
all executed jobs except Windows source gate: inherited Mac pilot tests
contained seven unwrap/expect and thirteen panic macro calls. No Windows
native behavior failure was reached in this gate.

8771c7776e19775ed7b463ac368d7796f9937c2b removes those forbidden
test calls while retaining failure assertions, including independent
unexpected dispatch checks. Local Mac source scan found zero violations.

62313a3810c2677f6fc4fc355c5195b6dacb6de2 adds native process lifetime
evidence (NSRunningApplication launchDate through a narrow exception-safe
shim), rejects changed observed lifetimes and exposes a revalidated
structural anchor only with positive lifetime and window-owner evidence.
The owner-local FocusScope translates these observations into opaque
C0 process, window and focus identities, rejects missing/regressing
anchors and permanently retires its provider on invalid evidence.
Three portable unit tests cover these invariants; native recovery fixture
now requires shared scope evidence across denial and distinct-PID
restart. No raw native launch timestamps exported. Same-PID reuse is
not physically qualified. No synthetic object or revision identity is
invented. New tests must pass hosted CI before qualification.

This is structural scope translation, not C1 EventSink authority,
NativeOwner registration, or typed live event delivery. The fixture
does not publish to C1, and the runtime still uses compatibility events.
Actual output revocation, live foreground resynchronization, independent
sensitivity/editability facts and owner request servicing remain open.
No active keyboard interception or new shared interface changes.

## Checkpoint 4 — passive C1 native focus integration

Native ARM64 run 47585187825 at
e6f6cbce0849fe8e4070f48af3035f1c79871d38 passed. Diagnostic artifact
15960970357 was downloaded and inspected: all 11 native synthetic rows
PASS, including positive shared_focus_scope evidence after independent
fixture restart; physical acceptance NOT RUN. The scenario reported old
lease retirement 163 ms and new acquisition 516 ms. Package artifact
15960611239. OpenSpec 47585189752 passed. Workspace CI 47585187589
passed its non-Windows jobs; Windows now reached its gate/clippy/tests
job, still running at inspection. No claim of final workspace pass.

f535e5f85eb2a29082ed410cbab95095faed480d implements a narrow actual
native C1 ingress route using the existing host and EventSink. Explicit
ALLALOUD_MAC_TYPED_FIXTURE_PID selects only a running validation fixture.
The Mac-specific host wiring is isolated for D0 review: shared passive
hook, no legacy actions, silent-only synthesizer factory, no sounds,
no compatibility fallback if the selector is present. The normal
compatibility path is not yet migrated. Do not select this as a
production configuration.

On the actual AX owner, acquire an original C1 generation before each
capture, independently revalidate native scope and fixture permission,
publish initial context or use disarmed cooperative resynchronization
on a changed context, register the source and actual NativeOwner.
Context establishment does not publish an observation: reacquire under
the new ticket on a subsequent owner iteration. Same-context heartbeat
renewal preserves generation. Publish bounded focus role/name with
original source sequence and capture time through LiveEnvelope/send_live.
Fixture-only duplicate replay must be rejected. Editability remains
unknown, and no object/text revision or activation capability is invented.
Unexpected pending commands fault rather than entering a legacy queue.
There is no active command dispatch, output fencing, general application
sensitivity authority or physical recovery qualification yet.

Native fixture switches its own first responder from button to checkbox
and independently journals the change. New hosted scenario requires both
C1 admissions, duplicate rejection, owner registration, silent host
completion and the independent journal. Classifier distinguishes blocks
from passes and rejects missing evidence. Acceptance is ingress, not proof
of reducer output, acoustic delivery or active native action. Portable
classifier 7/7, OpenSpec 29/29, formatting and shell syntax passed; new
native build/test and fixture execution pending. No new Cargo dependency
or shared contract changes. No local development builds.

## DOC-P01 — native AX acquisition checkpoint

Binding contract: 4366c9f0c33423074961c8d6c831540131ab0634,
docs/allaloud/architecture/bounded-document-publication.md; issue #3.
W3-WEB owns document transaction and transport. W3-TEXT reviews offset
mapping; D0 approves the common producer/consumer interface.

Native capability implementation 1d35207e64add79b8b8a0a0727fa99e652a38c4d:
AXUIElementGetAttributeValueCount and explicitly sliced
AXUIElementCopyAttributeValues (at most 64 immediate child handles).
Validate returned array length and element/PID identity, then recheck
the count and original fixture focus. No recursive tree construction.
AXNumberOfCharacters and AXStringForRange (at most 4096 UTF-16 units),
with exact-length validation and strict UTF-16 decoding; no AXValue
fallback, no lossy surrogate substitution. Check permission, fixture
identity and caller cancellation before acquisition and before return.
These are fixture-only capability primitives, not production credit
reservations or a separate transfer protocol.

Independent AppKit fixture constructs a 1,100,000 UTF-16-unit text
field in the provider; reader only requests beginning/middle/end
markers, including combining, surrogate and Hebrew sequences. It tests
split-surrogate rejection, oversized request rejection, pre-acquisition
cancellation, and a bounded window child request plus end-of-count.
Diagnostics report extent acquisition time, maximum sampled fragment
time, string capacity and child-page acquisition time. Opaque native
allocation sizes, true retained aggregate high water, full logical
coverage, deep/wide tree oracles, revision-pinned eviction/refetch and
in-flight cancellation are not yet qualified. Count and unchanged
focus alone cannot establish content revision; arbitrary AX providers
may lack a verifiable native revision. Fixture immutability is not
native revision attestation. No full-tree event, truncation, larger
budget, private document queue or production fallback added.

Next common checkpoint: accept W3-WEB/D0's pinned credit and terminal
interface before live provider continuation, reservation accounting,
original C0 transfer key and bounded publication integration. Extend
native fixtures to cover wide/deep structure, revision transitions,
cancellation after acquisition and full independent coverage. Existing
W1 migration and native tests remain separate; DOC-P01 remains OPEN.
Portable classifier 8/8 and strict OpenSpec 29/29 passed; new native
capability scenario not yet executed.

## Checkpoint 5 — native C1 and DOC-P01 range evidence

Native ARM64 run 47586578244 at e4ec8940241a87cf4a90a0784e024f786b1ed299
completed successfully. Downloaded and inspected diagnostic artifact
15960703387; all 13 synthetic capabilities PASS, including the native
C1 focus transition, duplicate rejection, owner registration and independent
fixture switch journal. DOC-P01 initial range capability PASS: extent
1,100,000 UTF-16 units, extent acquisition 1032 us, bounded child request
1408 us, max sampled short text fragment 1961 us, max returned string
capacity 14 bytes; invalid split, oversize and pre-acquisition cancellation
rejected. These are short-range samples, not full coverage, allocator
high-water, revision authority, or complete document qualification.
Physical acceptance remains NOT RUN. Package artifact 15960104308.
Workspace CI 47586105773 at fe8d02c7 passed all seven executed jobs;
two extended workloads skipped. Previous e6f6cbce workspace CI
47585187589 also successful. OpenSpec 47586579599 passed.

After preserving this exact evidence, pushed ba0e34be, which extends
the fixture with full-size samples, post-return cancellation and an
independent same-length mutation to distinguish identity from revision.
Hosted run 47587391961 pending at this writing.

9b10347c85cb6d85b51b6993f5925c7ae077d934 extends the synthetic oracle
to verify every UTF-16 unit and original byte count with one bounded
fragment at a time, intentionally encountering a split surrogate,
rejecting it and reslicing without skipping units. No accumulated
document or structural index. Expected 1,100,000 UTF-16 units and
1,100,005 UTF-8 bytes. Reports actual returned string capacity, page
count, maximum sample latency and elapsed traversal. This is full
coverage of a single immutable synthetic text field only. The test
does not attest a native revision or verify arbitrary document coverage.
New hosted native execution pending. Classifier 9/9, OpenSpec 29/29,
formatting and whitespace passed. Commit held locally until the current
useful native verification completes to avoid workflow auto-cancellation.

Reviewed W3-WEB's preliminary 167c0b33 contract proposal, explicitly
not yet D0-approved. Its numeric UTF-16 half-open coordinates and
logical UTF-8 offsets are compatible with strict AX scalar-safe fragments.
The proposed allowance is not a reservation; do not use it to authorize
production acquisition. Need shared actual reservations, terminal
lifecycle, original independently established document/root/revision,
and cancellation binding before converging live AX. Unsupported arbitrary
AX revision-pinned refetch must stay explicit. No shared interface
edits or separate transport. Wide/deep structural fixtures, full native
memory/accounting and request servicing still open.

## Checkpoint 6 — verified revision limitation and structural acquisition

ARM64 native CI 47587391961 at ba0e34be99bdf358c0490965285b3cde7acf0ecc
passed. Inspected diagnostic artifact 15961720545; all 13 synthetic rows
PASS. Three full-size 4096-unit fragments passed, policy denial after
native return rejected the result, and independent fixture mutation
journal confirmed changed content under unchanged extent and focus.
This demonstrates the native revision ambiguity, not a qualified
revision mechanism. Extent 1039 us, first child request 1580 us, slowest
sampled text fragment 3422 us, max returned Rust string capacity 8192
bytes. Capacity is not total memory/opaque provider allocation.
Package artifact 15961785311. Physical acceptance remains NOT RUN.

a36c4b5329ffd1852e779918dbc65caa2655801e adds an independent AppKit
structure fixture with wide child groups of 10000, 25000 and 100001
elements and a 160-edge deep path. Owner-local probe uses child count
and bounded slices (max 64 handles), verifies indexed identity and
parent relation for three 64-element samples per group, and follows one
child at a time through the deep path. Structural fixture identifiers
are capped before copying; only content-free counts/timing are reported.
No recursive tree or full logical copy in the reader. The provider
constructs synthetic elements; AX opaque allocation/serialization is
not proven bounded. Wide coverage is sampled, not full traversal;
the new structural capability and full text-field traversal require
native execution. Explicit unsupported is not a pass. Root exposure,
provider scalability and deep accessibility support remain unverified.
Strict OpenSpec 29/29, classifier 10/10, formatting, shell syntax and
whitespace passed. No build on aiserver or physical Mac.

Await D0-pinned actual credit/terminal interface. No competing queue,
budget change or active interception. Typed request dispatch and
production original revision proof remain open.

## Checkpoint 7 — native full-field and structural evidence; scalar broker probe

Hosted ARM64 47588203362 at 67af09f4618515def28b0e13e7a49d73a4521814
passed all 15 synthetic capabilities; inspected artifact 15961577638.
Full independent single-field traversal: 1,100,000 UTF-16 units,
1,100,005 UTF-8 bytes, 270 pages, 548 ms elapsed, maximum 54,933 us
fragment, returned string capacity <=8192 B. Surrogate reslice and
same-length mutation oracle passed. No general native revision proof.
Wide groups each independently verified 192 sampled children:
10k 116558 us, 25k 127418 us, 100001 401757 us. Identity, order, parent
relations and 160-edge depth path passed. Wide coverage is sampled,
not a complete logical traversal. Package artifact 15960589660.
Physical acceptance NOT RUN.

39cd789c0cc4a7fb151d111bf83a74aa390e53b1 adds fixture-only independently
reacquired native role/title scalar queries, bounded strict decoding,
original native foreground anchor checks, existing C1 request
reservations, dispatch fence, terminal and cancellation. NativeOwner
generic query probe runs on both actual fixture scopes; requires four
correct role/name queries, terminal once, two predispatch cancellations
with zero native closure invocations, and drained reservations. Uses
the existing shared broker, not an additional request queue. No active
command-origin query servicing or activation, no W2 output, no generic
app sensitivity authority. New native qualification pending; classifier
11/11, formatting, shell syntax and OpenSpec 29/29 passed. Shared
document credit implementation 41e6c6f1 is a review candidate; no
D0-pinned integrated port yet. Await pin before native document transport.

## Checkpoint 8 — exhaustive native structural qualification

Scalar broker CI 47589033820 at 72686349 failed compilation because
the native xa11y Role was passed to the shared okur_core Role fact.
6b1ee72a fixes both conversion sites through the existing canonical
okur_model mapper. Corrected native run 47589305331 passed strict
lint; native runtime results still pending at inspection.

Local e37b6df6 adds strict bounded CFString scalar decoder regression
tests and reuse for structural identifiers. Local bc58f640 adds full
native traversal of all 135,001 wide fixture children (10k, 25k,
100001) plus 160-edge deep path. Retains original sampled scenario.
Every indexed child must match the independent fixture identity and
parent oracle, each bounded slice <=64, original focus validated
before and after each page, terminal empty slice verified at original
extent. Only bounded current page retained, not a visited set or
complete structural index. Measures per-group elapsed time, page
count, slowest page and reader peak RSS via BSD time -l. Native opaque
allocator usage and actual shared cache/ingress occupancy are not
established by RSS. Full scenario explicitly allows 600 s acquisition
deadline, 660 s synthetic provider lifetime, 12 min hosted step;
these are qualification-only test limits, not live reader latency
budgets. Timeout is failure, not truncation or completion.

Local a4b78f09 additionally requires cancellation after native child
slice returns but before retaining individual Rust child handles;
the synthetic policy predicate is denied on the post-return gate.
This is not preemption of synchronous AX IPC. Classifier 12/12,
formatting, shell syntax, strict OpenSpec 29/29 and whitespace
passed. New native execution pending. Keep commits local while
47589305331 is active, avoiding cancellation. No shared document
port change, D0 approval still outstanding. No new local builds.

## Checkpoint 9 — D0-approved fixture seam

D0 binding be6d9c9cd3b0045571d4953d77cc59b002bfe28f approves
0321f2cc5f6b34b177c1a224b1579d0b077c66b8 solely for isolated fixture
adapter work, not merging W3 into native lanes. Corrected scalar
ARM64 run 47589305331 at 6b1ee72a passed all 16 synthetic capabilities;
inspected artifact 15962510629: 4 role/name queries, two scopes, two
pre-dispatch cancellations, reservations drained. Package 15962147605.
Physical acceptance NOT RUN. Published b06fce08 after preserving CI.
Exhaustive native run 47590244869 targets exact b06fce08; pending.

19cb1662716fc2ff536f231775a6ea0d6d79232f introduces native direct
AX range decoding into caller-supplied UTF-16 scratch and UTF-8
destination. Strict two-pass scalar decode, no intermediate Rust
String allocation in direct path; no lossy normalization or clipping.
Native lab exercises 8192 bytes scratch and 12288 bytes destination,
exact original synthetic range and denial before copying after native
return. Native unit tests cover invalid surrogate and inadequate
destination without modifying the destination. This test alone uses
caller stack, NOT actual shared credits. Native verification pending.

tests/macos/doc-p01-credit-adapter.rs is a narrow candidate for D0/W3
review and isolated compile-check against the approved port. It
reserves real page and scratch credit before acquisition, validates
original key/sequence/continuation, decodes into reserved storage,
validates pre/post native call, records exact reply length, and
preserves the acquired page and original header on acceptance retry.
The caller must independently establish and retain fixture original
revision/cancellation authority; no invented AX revision. This file
is not yet in the W1 crate graph and has not been compile-checked
against W3. W3/D0 must choose the isolated example or review the
narrow integration patch; no shared runtime or Cargo changes here.
No native opaque allocation proof, live install, or Complete.

## Checkpoint 10 — exhaustive native qualification and isolated lab integration

Native run 47590244869 at b06fce08: all existing 16 capabilities PASS,
sampled post-return child cancellation PASS; exhaustive failed with
Protected after 1.07 s (incomplete reader RSS 6684672 B), no group
completed. Artifact 15962596910. No bypass or successful retry inferred.
4105260a adds content-free guard denial classification, retains original
denial, verifies previous fixture self-exit and runs exhaustive before
sampled. These changes do not prove the specific original denial cause.

Exact ARM64 run 47591757826 at 4105260a PASS; independently inspected
artifact 15963441860 and all 18 synthetic capability rows. Full 135001
wide child identities/order/parents and 160-edge deep traversal:
10000/157 pages/6.631871 s/max page 119106 us;
25000/391 pages/18.059937 s/max page 117789 us;
100001/1563 pages/166.697178 s/max page 283994 us.
Reader process elapsed 191.86 s; peak RSS 6881280 B, peak memory
footprint 3310464 B. Reader max child batch 64 handles, no retained
whole tree. Actual opaque CF/provider allocation and all retained
allocation are NOT established by RSS. Post-native-return child
cancellation PASS, not OS call interruption. Full single text field
270 pages / 1,100,000 UTF-16 units / 1,100,005 UTF-8 bytes / 735 ms,
max fragment 31431 us, max returned string capacity 8192 B.
Direct caller-buffer native sample PASS 1766 us, 8192 B UTF-16
scratch, 12288 B UTF-8 destination, post-return denial PASS; not
shared-credit evidence. Package artifact 15962784478. Physical NOT RUN.

D0 be6d9c9c pinned 0321f2cc fixture interface. Isolated review ref
review/doc-p01-macos-fixture-0321f2cc was created via a temporary Git
index, no new checkout, no edits to other worktrees or main. Initial
8b2523f5 macOS workspace compile job passed (47592017131), but overall
CI failed neutral runtime dev-dependency R1 and neutral platform cfg
ratchets. No weakening of those gates. Superseded test-only-runtime
successor 9befe053 is not accepted.

Corrected isolated ref 0d519549350061f79c8a713348cdba18db54b586
restores byte-identical pinned okur-core and okur-runtime trees;
adds narrow existing okur-lab-only provider dependency, lab binary,
native provider fixture extension and hosted test scenario.
The actual existing runtime host constructs the bounded sink, and
the real AX owner receives it via EventSource; mock input, silent
synthesizer, no actions/UI/active interception. No alternative queue.
Native W1 source commits d872b6a2 (preserve native authority and
acquired bytes on retry), 82213751 (independent immutable AppKit root
identifier/revision journal), 8ce7d8ed (real shared credit harness),
df2e6f5b (lab/host boundary). The isolated test requires original
native root and independently authored immutable fixture witness,
actual 270 native ranges with real page/scratch reservation and shared
acceptance, exact UTF-16 and UTF-8 coverage, revocation after acquisition
without advancing order, drained cache and disabled Complete.
Fixture-only original authority; no general AX revision or opaque
allocation claim. Actual isolated native execution remains pending:
47592779397. W1 successor df2e6f5b native run 47592825654 queued.
No physical acceptance, shared merge, budget change, new scheduler
or production activation. D0/W3 review remains required for integration.

## Checkpoint 11 — isolate shared-credit native guard failure

Exact isolated 0d519549 run 47592779397: macOS workspace compilation,
Windows source and crate-layer gates, portable macOS/Linux tests,
Linux workspace, format/reference and advisory checks passed.
Actual macOS lab binary built and ran but returned Protected, host
RuntimeFault. Inspected doc-p01-macos-credit-fixture artifact; no
native shared-credit pass. Windows strict/test job still in progress
at observation. Root cause not established by the first diagnostic.

1f998115 (isolated review 665257088ad00daa9a46be77882f240ea3e3ab05)
adds content-free first-denial classification with page count and
elapsed time, latches any post-anchor guard failure, preserves native
privacy checks at internal call boundaries and full native root
attestation before/after acquisition and acceptance. Avoid redundant
full root acquisition at every internal policy check. Original
document epoch captured once, not refreshed at subsequent begin.
Additional actual shared terminal regression: retire a transfer while
the acquired native page retains its page/scratch credit, require the
real ingress/cache charge remain until the late page is rejected,
then require full drain, no end advancement. Shared terminal and
independent local guard revocation are separate cases. No OS-level
preemption, general native revision proof or opacity accounting claim.
Exact review run 47593461624 pending. Pinned shared core/runtime
trees remain byte-identical. No new local build, no gate relaxation.
Native 47592825654 at df2e6f5b passed strict lint and adapter/CLI
tests, executable build in progress; prior 4105260a native result
remains qualified. Keep evidence/source commits local until useful
native verification completes.

## Checkpoint 12 — demand/revision fixture and exact shared-fence diagnosis

D0 bc581adfc2b1c1fbaf40c502cf5f14971c913c24 independently accepts
the exhaustive native milestone. Do not repeat it for isolated adapter
changes. Existing fixture and evidence preserved. Previously dispatched
native 47592825654 exact df2e6f5b now completed successfully, not a new
run requested after D0 acceptance.

Isolated 66525708 / 47593461624 completed: all standard jobs green
except macOS experimental native workspace. Its workspace and binary
build succeeded; actual shared-credit native fixture FAIL Stale.
Inspected artifact 15963968216: no first-denial diagnostic or native
range error emitted; exact shared validation/authority stage unknown.
Do not claim the original Protected or this Stale root cause solved.

8d2ea39c and 043f21de add a separate requested-range/revision fixture
using actual pinned credits and the same registered C1 owner. Three
direct 4096-unit ranges (beginning, Unicode middle, end) each accepted
as an explicitly partial transfer; no prior scan or claimed installed
navigation. Provider independently writes revoking witness before
same-length mutation and revision 2 receipt. Retire C1 immediately
when original witness disappears, reject retained original page and
verify ledger drain, then confirm new receipt without new content
acquisition. Expected fail-closed host RuntimeFault accepted only
after all specific fixture assertions pass. No renewed authority.
Isolated dc6333f6 run 47594129303 queued/in progress; no pass claimed.
This is native requested-range evidence candidate, not W3 directory
or scheduler integration, first usable VirtualBuffer latency, or
general AX revision authority.

a6008fa6 bounds native text-area role/subrole/root scalar comparison
with fixed 128-unit scratch, no heap-backed Rust scalar copy; secure,
wrong-type, malformed, oversized and unavailable metadata rejected.
Explicit Missing/Unsupported subrole permitted solely within this
verified ordinary synthetic TextArea fixture. Releases owned range
AXValue and returned CFString after exact copy before later identity
checks; RAII still applies on error. Known explicit CF ownership and
caller-side bounds only, no claim of opaque native memory cap. New
native scalar tests written, not yet executed on macOS.

b5f03024 moves independent root verification into the adapter, avoids
nested duplicate native anchor checks, validates witness/policy before
shared admission and attests actual root at original boundaries;
content-free stage/sequence/time and current lease/epoch diagnostics
distinguish native root vs reserve/allocate/post-call/accept failures.
No increase to 250ms lease, deadline, or memory limits. Original
range/bytes retained through WouldBlock; bounded owner wait instead
of yield loop. Isolated 501486a5c00accaf7815b784e45141cd2e5eaa5b
published and CI dispatched. Core/runtime trees verified byte-identical
to 0321f2cc. W1 source commits retained locally rather than triggering
another unnecessary exhaustive run; review branch contains all actual
new source. Need exact shared-credit runtime qualification, D0-reviewed
directory pin, production revision/opaque accounting and typed command
servicing. No activation, main merge or extra worktree.

## Checkpoint 13 — provider lifecycle, original root and typed owner

D0 binding review 1703555248d12d6eb28be03def91b7fce2319c7e accepts
individual requested-range/revision/drain assertions from dc6333f6
artifact15964172460, NOT whole scenario; self-exit unconfirmed. Full
shared-credit Stale remains open. No exhaustive standalone rerun.

Inspected latest 501486a5 exact CI47594576945 artifact15963669440:
full mode failed native-post-root at seq1, 324846us, zero accepted
pages, sink open, lease not current, original epoch current; no
native-policy denial logged. The observation establishes root check
failure and simultaneous lack of current lease, not causal ordering.
Demand mode three exact ranges 29959/13783/12973us; then Stale before
revision-retirement PASS; no new accepted revision assertion. Do not
conflate with previous successful internal demand assertions. Preserve
both negative artifacts.

ae0e7955 services cooperative fixture exit timer in main runloop common
modes, adds provider PID-bound receipts for revision entry/return,
exit observation, termination callback, run return and autonomous exit.
b781ccc3 requires original process disappearance AND cooperative exit
receipts in existing 100x100ms polling window. Failure retains scratch
and exit signal, logs process state, blocks overlapping fixture launch.
No forced termination or timeout extension. Exit-only scenario separate
from full and demand/revision. 119c7d87 requires actual successful
bounded native worker join in addition to the expected host outcome.
Root cause of prior self-exit failure remains unconfirmed.

2fb158e5 classifies native root check substage, reuses actual fixture
focus/window/launch verification rather than nested full anchor
checks, preserves original owner, role, root ID, final focus/window
and launch identity and privacy gates. No C1 lease extension,
deadline or budget change. Shared review 9720ae58c5d4975d8cb4d14603f09d8efc25cadf
has byte-identical 0321f2cc core/runtime, run47596038077 dispatched.

c61c7c7d makes native FocusScope non-Send, adds exact original
scope comparison and owner-specific transition that permanently
retires on process replacement (new provider registration required).
Typed scalar fixture now checks exact original translated scope,
registered source provider's current lease/generation/context
before and after native revalidation, disarms and invalidates on
provider retirement. Original structural tracker remains available
for existing tests; no new native command activation. New regression
checks stale original focus and replaced provider. Production provider
revision semantics, generic ordinary-target policy, cooperative
retirement/recovery and actual typed command dispatch remain open.
Native lane original source published via a99d2a05a44084a86793829a07f5a22e54d8cb8f
review/w1-mac-original-owner, targeted strict lint and adapter unit
tests only (CI47596150985), no change to existing exhaustive native
workflow or common interface. No additional checkout.

W3 54ee4b07 rich closed-block pipeline and subordinate scratch
proposal reviewed for coordination only; original pin unchanged.
Request original revision/native UTF16 coordinate mapping, subordinate
lease conservation and release at last native backing owner; no
claim that scratch lease bounds opaque AX/CF allocation. Await D0
approval for any repin. Local formatting, shell syntax, classifier
13/13, strict OpenSpec29/29, diff check passed. Hosted tests pending.
Root free 6.3 GiB; no local heavy build, physical Mac or production
activation/main merge.

## Checkpoint 14 — provider lifecycle passes, native range failure isolated

Exact isolated 9720ae58 CI47596038077 completed with macOS native
workspace failure only at full shared-credit scenario. Inspected
diagnostic artifact15965355512. Independent provider exit-only PASS;
demand/revision step PASS including actual bounded owner join and
cooperative original provider process exit. Three requested ranges
9992/12716/9199us; first exact range including setup628534us;
retirement check101us; old page rejected, original C1 retired, cache
drained, published=false. Revision-started/returned and exit-observed/
terminating PID-bound receipts true, original process gone true.
The earlier self-exit failure remains preserved; exact prior cause
not proven. No forced termination or cleanup deadline change.

Full mode failed native range Stale after 26 accepted pages, elapsed
1366ms, shared sink open, lease_current=true, epoch_current=true.
Native owner join and cooperative exit PASS in this failure case.
This rejects lease expiry as the explanation for THIS observed
failure, not all earlier failures. Exact native substage unresolved.
e349b817 preserves native lookup/identity/extent error stage and
parameterized AX native status, without any native content logging
or retarget/retry. d3e6940b services the existing owner run loop
between successful full-mode pages; no new scheduler or lease renewal
from wait. Next page must independently validate original identity.
Isolated d6436c143af3db3895b42e3acc1a1fc60aa12eee / 47597080771
published, original core/runtime trees exact 0321f2cc. No repeat
exhaustive standalone milestone.

Exact targeted owner a99d2a05 CI47596150985 SUCCESS, all seven
standard jobs including native strict lint and adapter unit tests.
Extended stress/soak not run. This qualifies c61c7c7d owner-local
retirement and original structural scope regressions, not native
command-origin servicing.

ed402646 introduces FixtureScalarService with actual existing
NativeOwner::query_command dispatch for an already admitted
SayCurrentFocus object-scoped role/name request. It requires
independently established original object/revision witness, exact
original request target/scope/revision/generation/source, ordinary
context and current native owner; generic passive scalar probes
reuse the same permit-bound acquisition implementation. Passive
loop still rejects unexpected commands; no new binding or input
activation. 598dd5be explicitly discards cancelled/late results and
adds deterministic original object/revision/request matching tests.
General AX object revision and ordinary authority remain unproven.
Native command-origin service not yet exercised; D0-reviewed
test-only admission and independent scalar fixture revision witness
needed, not invented from request fields. Targeted native review
ad6d8746fe97797ab0b70e1c8fae158fd3e0e11a / 47597085713 published.
No new exhaustive native workflow dispatch, main merge or W2 change.

D0 9d460f99 approves 62065fc8 subordinate scratch pin specifically
for Linux isolated fixture; not a mandatory MAC repin. Retain MAC
0321f2cc until specifically approved; coordinate rich directory and
scratch backing conservation with W3. No opaque allocation claim.
Local classifier13/13, strict OpenSpec29/29, format/diff/shell pass.
Hosted latest candidates pending. Root free ~6.3GiB, no heavy local
build or physical Mac use. W1 source commits published through
review refs; authoritative W1 branch remains local ahead to avoid
unnecessary accepted exhaustive rerun.

## Checkpoint 15 — real command origin and explicit native failure cleanup

Exact d6436c14 / CI47597080771 artifact15966180307: full shared-credit
run accepted16 pages, then native root pre-focus AXFocusedUIElement
Unavailable at page17 (212251us native lookup, 216718us accept-root).
C1 lease and epoch still current. Exit-only and demand/revision whole
steps PASS: exact requested ranges 16715/16137/12539us, first including
setup691578us, retirement36us, original provider journal, original
page rejection, cache drain, owner join and cooperative provider exit.
Exact ad6d8746 / CI47597085713 all seven standard jobs SUCCESS,
native strict lint and unit tests; extended stress/soak not run.

b4275456/a4675589 implement owner-borrowed negative-only notice fence.
Owner-thread callback changes checked scalar serial only, no native
data access, raw callback context, queue, allocation or waiting.
Overflow or observer/identity loss revokes, registration and silence
are not positive evidence. Native command service needs independent
fixture revision witness and original notice fence; no generic grant.
ad2517e6 separates reusable scalar_service, fixture-authored scalar
revision journal and real original structural root. 7e3ee932/aa2513a6
provide hosted-only disposable test overlay of pinned C1 contract-test
route, with actual AX owner/source/queries, same service implementation
and simulated contract-test input only. Persistent core/runtime trees
unchanged; temporary overlay-only dev dependencies and pinned external
resolution check. No active interception, native action or speech.

53f59568 consolidates root checks inside reserved native acquisition;
original root/role/focus/window/process/privacy retained before/after
and independent final shared acceptance remains. 13260964 explicit
failure terminal, no completion/duplicate terminal, exact credit drain
and original retirement on incomplete full traversal. No retry or
retargeting. Exact isolated 0166df17 / CI47598795428 artifact15966082442
full run FAIL after two accepted pages: AXFocusedWindow status -25204
(kAXErrorCannotComplete), root pre-focus Unavailable. Observed native
boundary failure, not proven underlying provider cause. Failure cleanup
assertions PASS (terminal_once=true, declared_end=false, cache_drained,
ingress_drained, original_retired), native owner join and cooperative
provider exit. Demand/revision whole PASS again: 64014/16342/14191us
range, first including setup1385429us, retirement81us. Exit-only PASS.

Artifact15965698057 on same exact revision: real command-origin
role/name PASS, role3123us, total5773us, one reducer delivery, terminal
once, outstanding reservations drained, original cooperative provider
exit. Simulated input; no native effect/speech or production authority.
Separate revision-notification test FAIL despite provider scalar-revised
receipt and cooperative exit; callback not observed in original test.
Do not conflate notification delivery with provider revision authority.
Exact owner db535991 / CI47598799817 all seven standard jobs SUCCESS.

2ca39c3c adds content-free native structural acquisition and atomic
generation commit. Typed passive fixture and isolated command fixture
now obtain original structural authority before bounded scalar content.
No titles/descriptions/values/selection/text in structural path;
secure/uncertain identities fail closed; generic ordinary sensitivity
still UNKNOWN. C1 does not accept Unknown, no production positive grant.
4f9f1f9e immediately retires old revision from independent witness loss,
checks old pending query rejection/noncompletion and drain, records
actual notification separately (OBSERVED/NOT_OBSERVED/NOT_REGISTERED).
65c28c5e requests exactly original focused element/window in one native
pair call; strict type/count/status and retained-handle cleanup, no
fallback/retry. No proof of opaque AX allocation bound. e8b0b6bf
distinguishes actual callback counter change from other fence retirement;
reserves 8513 known scratch bytes (8192 range +256 metadata +65 journal)
within existing shared budget, not total stack/opaque native memory.
Document fixture initial structure also content-free before root check.
3fbcb240 passive typed fixture requires actual owner join and cooperative
provider exit receipts; uses accepted credit fixture cleanup polling
100x100ms (previous typed-only polling 30x100ms); no credit timeout
or C1 lease change, no forced kill.

Published latest isolated review 03ddc2689dcc4c59a5d478a08a0bbac40e8de0ae
CI47600014524, exact original core/runtime 0321f2cc; owner review
c392deb781f250faf2fdfe0fc4dd9a9e11e624d1 CI47600019439 includes targeted
packaged passive structural C1 fixture in addition to strict native lint
and adapter tests. Hosted verdicts pending. Do not rerun accepted
exhaustive standalone scenario. D0 66ad1450 accepts Linux-specific
scratch correction and combined baseline; no Mac repin authorized.
Local formatting (including standalone overlays), shell syntax,
classifier13/13, strict OpenSpec29/29, diff check PASS. No heavy local
build, new worktree, physical Mac work, production activation or main
merge. W1 source published via review refs, W1 local branch ahead.

## Checkpoint 16 — command retirement qualified; equal-size layout control passes

Inspected exact 03ddc268 / CI47600014524 artifacts15966916554
(command) and15967385138 (credit). Both command-origin native tests
PASS: normal role3201us, role/name19269us, exactly one reducer delivery
and terminal, all reservations drained; independently revised command
zero reducer deliveries, retirement3294us, terminal once, drained.
Title notification registered=true but NOT_OBSERVED. Both actual
provider self-exit receipts pass. No claim of general revision witness,
physical interception, native effect or speech. Packaged structural
c392deb7 CI47600019439 artifact15967146402 PASS: two scopes, four
native queries, two predispatch cancellations, content-free capture,
duplicate rejection, owner join, independent switch and exit. All seven
standard jobs green. 03ddc268 full transfer still FAIL after 7 pages,
native focused pair -25204; demand fixture also failed root availability
before accepting a page; both cleanup/worker join passed.

61b8ec6c adds an independent synthetic provider measurement (in-memory
50ms main-runloop timer and one bounded exit JSON, getrusage CPU/RSS),
and separate equal-size line-broken control with 80-unit logical lines,
original exact markers/extent, independent distinct revision witness.
Same native AX API, guards, deadlines and shared credits. Original
long-line fixture untouched. No production instrumentation, provider
modification or change to native timing budgets. Exact isolated
2d6a3401099148fc4157806ff6f39da25801d7b3 / CI47600679358
artifact15966672133 independently inspected. Original long-line FAIL
46 accepted pages, focus/window pair -25204; unique failure terminal,
cache/ingress drain, original retirement, worker join and cooperative
exit PASS. Provider: elapsed3224.629ms, CPU2769.319ms, peak RSS464207872
bytes, max main-loop gap2071.697ms, 3 observed intertick gaps >150ms.
Equal-size short-line control PASS all 270 pages, 1,100,000 UTF16,
1,100,005 UTF8, 4089ms traversal, max accepted page14851us,
cache high water26537 bytes; retained terminal credit26537 cache /
16384 ingress, fixed scratch8513, original revocation/terminal and
drain PASS, Complete intentionally disabled at pin. Provider:
elapsed4490.927ms, CPU376.870ms, peak RSS101269504 bytes, max loop
gap51.839ms, no observed intertick gaps >150ms. Actual worker join,
cooperative exit PASS. This is the first full shared-credit native
coverage PASS for the equal-size line-broken control, NOT the original
long-line workload or production rich installation. Strong layout
association, not proven underlying AppKit operation/causal order.
Provider peak RSS is independent provider process, not reader/cache or
opaque memory bound. Demand/revision whole PASS again: ranges
10612/9430/10363us, first including setup462012us, retirement50us;
original rejection/drain/worker join/provider exit pass. Exit-only PASS.
Coverage oracle unit test PASS. Standard job remains failed because
original long-line failure is preserved; no false promotion.

eda65eda additive owner-local original observation receipt, weak
owner stamp (one owner allocation), non-Send, required application
focus/window observer registration, negative notification serial,
fresh observation supersession, permanent revocation on failed
revalidation, policy/observer/owner retirement and checked overflow.
No content or positive revision/sensitivity/input authority; silence
cannot prove unobserved transitions. 8d1d2aee targeted independent
provider focus trigger and real receipt lifecycle fixture, no OS input:
original superseded, successor unaffected by old rejection, actual
focus switch rejects old receipt, fresh scope, denied policy and owner
replacement reject. New owner review39b8bcd6b52627feab4632d03d6969c36c03f16b
CI47601241166 pending; targeted lint/unit/receipt only, not repeating
accepted standalone exhaustive or packaged passive scenario. D0
0353942d approves transfer-lifetime ownership proposal for W3/Windows,
not new Mac pin. Mac shared review still exact0321f2cc. Continue
coordination for directory/scratch/transfer lease, do not invent new
transport, retry failed native page, or extend C1 lease. No activation,
main merge, local heavy build, additional checkout or physical Mac.

## Checkpoint 17 — original structural demand and command receipt integration

39b8bcd6 exact CI47601241166 now all seven standard jobs SUCCESS,
extended stress/soak not run. Independently inspected
receipt-structural-fixture artifact15966793430: real original
observation superseded, independent successor not revoked by old
receipt, provider focus switch observed, delivered negative notice
before revalidation, original focus rejected, policy retirement
permanent, owner replacement rejected, positive_authority=false,
elapsed239ms. Cooperative provider exit confirmed. Preserve this
qualified receipt milestone.

5a148a52 introduces a separate original-receipt structural demand
seam on the consented synthetic provider, not a replacement shared
document directory or transport. Bounded window/root resolution,
native ordinal group/child acquisition, original focus/window/
process and receipt revalidation, independent caller revision and
privacy predicate, exact provider-observed ID/order/role/parent.
At most 64 child handles per native batch, destination caller-owned,
bounded stack staging; no whole tree/preceding sibling scan or
partial destination write. Bounded temporary handle Vec and scalar
strings remain; no complete native allocation/credit claim.
bc441563 new targeted actual native fixture requests middle FIRST
(50000), end(99993), beginning(0), exact middle refetch, terminal
extent(100001), max8 per requested page, 32 verified children.
Provider independently invalidates original journal before same-count
reorder of middle siblings, publishes new revision and receipt.
Old acquisition rejects and permanently retires original receipt,
including subsequent permissive policy; rejected destination remains
unchanged. No original revision refresh or new content after witness
loss. Qualification not yet passed.

First isolated native owner6abc8fe5 CI47601996363 workspace check
PASS, strict Clippy failed two needless closure borrows (native demand
not executed). Independently inspected actual failed job log. Fixed
895c1efe with no lint suppression, corrected review6d98ab49d70f42041f81bf8c00d14899547a79ba
CI47602190570 dispatched. No new exhaustive standalone run.

90f05780 and31fa580a require original structural receipt in actual
object-scoped scalar service, in addition to previously qualified
independent provider revision witness and negative observer fence.
Require original owner stamp/process/focus and lease/context before
and after native work. Any original policy/currentness failure
irreversibly retires that receipt, without revoking an independent
successor. Test-only original C1 command fixture acquires receipt
before admission and verifies service-side retirement on independent
provider witness loss; broker-already-retired path explicitly retires
owner receipt as part of host invalidation. No positive generic
ordinary/revision/input grant, no native input or speech. Separate
targeted review58a03da8b6da8f7e073220c1c3a1e43b1278f8be
CI47602404679, existing standard CI plus actual command-only overlay,
not another document traversal. Exact shared core/runtime trees
remain0321f2cc. Previous command and document evidence untouched.

Reviewed W3 new 3cb47061eb1c5e82e03daaaf04abda64430457e8
transfer-lifetime permit: original transaction reserves bytes/handle
capacity, bind requires same original page credit, owner-local native
storage drops before cache/registration, native_mut borrows original
credit, end evidence only after owner drain, no restart or replacement
reuse. This is promising for future macOS root/ancestor frames and
native identity scratch, but D0's 0353942d authorization specifically
names W3/Windows and the actual new pin still requires review. Request
Mac exact pin and align native structural projection, directory refetch,
transfer lifetime/scratch ownership with W3. No independent repin.
No claim of shared-credit structure windows or generic AX revision,
no budget increase, lease extension, activation/main merge, extra
worktree or physical Mac work. Formatting, standalone overlay
format, shell syntax, diagnostic classifier13/13, OpenSpec29/29,
diff check PASS. New hosted tests pending. Free disk6.2GiB.

## Checkpoint 18 — qualified direct native demand and real command wake

Exact6d98ab49 CI47602190570 all seven standard jobs SUCCESS
(optional stress/soak not run). Inspected native artifact15967577541:
middle50000 126622us, end99993 112300us, beginning0 158826us,
exact middle refetch157536us, terminal100001 79139us; 32 exact
children over five requests max8, same-count independently witnessed
reorder, original receipt retired852us, unchanged rejected
destination, cooperative original provider exit. This qualifies
direct native demand under independently witnessed synthetic original
authority, NOT shared credits/directory or production rich navigation.

Exact58a03da8 CI47602404679 artifact15967668085: receipt-bound
normal command FAIL at second pending discovery (missing Name after
Role Progress). Underlying retirement/deadline cause unproven.
Independent revision-revoked case PASS: role4951us, retirement6778us,
zero reducer deliveries, one terminal/drained, title registration
true but delivery NOT_OBSERVED; both original providers exited
cooperatively. Preserve failure, no retroactive promotion.

8b36c000/d2690d97 use fixed native handle slots (16 root, 1 group,
64 child), bounded 64-byte expected identifier formatting, original
128-unit metadata scratch, existing checked native child acquisition
and no heap-backed child Vec/identifier String in NEW demand path.
Historical standalone traversal retains its prior bounded Vec-facing
interface via same native validation, no exhaustive rerun. Additional
native metadata pre-call guards, actual parent type validation,
capacity regression rejects before IPC. No total stack/opaque native
allocation claim. ceb4e784 removes duplicated outer native scalar
pre-dispatch lookups: original local scope/lease/privacy/revision
checks, actual original native target pre/post validation, independent
final acceptance revalidation. Typed verified_anchor requires both
native handles and uses strict paired focus/window query, checks
owner PIDs/process birth/focus/permission; legacy focus_is_current
unchanged. Failure diagnostic distinguishes deadline/current lease,
receipt, notice, independent witness, sink and original terminal if
Name no longer pending. No deadlines, leases, retries or replacement
targets changed. Exact6b9de5b8 CI47603106319 all seven standard jobs
SUCCESS. Inspected artifact15967898780 original structural receipt
all assertions PASS 171ms; fixed-slot structural demand PASS middle
249616us, end129542us, beginning154732us, refetch175851us, terminal
68698us, retirement1233us, unchanged destination and both provider
self-exits. Different hosted samples, not a measured speedup.
Separate exact87b0696f CI47603111488 command correction still running
at checkpoint; retain previous and current evidence.

8e2a85dd implements owner-confined CFRunLoop version-0 wake source
(no context/payload/provider call/queue), thread-safe retained CF
signal/wake handles with retired flag, owner-local invalidation
before release, level-trigger signal even before wait, diagnostic
signal count only. Shared NativeOwner::register_command_waker now
wired into passive typed host and isolated actual C1 test. Unit test
cross-thread pre-wait wake and old-waker retirement/replacement
passes on native Apple Silicon. Exact targeted7c3d1139699c8da154539d0651e03fa39b1ff8c1
CI47603784702 SUCCESS, independently inspected artifact15967569693:
actual original C1 role/name PASS role2958us, total5835us, two
actual shared broker wake signals, one reducer delivery/terminal,
reservation drain; original revision rejection PASS role3252us,
retirement276us, two signals, zero reducer deliveries, exact terminal/
drain. Title registration true NOT_OBSERVED, both cooperative exits
PASS. Simulated contract-test input, no OS input interception, native
effect or speech. Targeted wake review is not all-standard CI or
production activation. Native-lane432db619 CI47603698959 running
standard plus actual packaged passive wake fixture.

7208ced0 terminal ReaderSession drop now retires local observer and
wake source/receipt/handles without issuing new per-notification
remote provider IPC. This is not proof of opaque destruction bound or
remote cleanup. 2ccdfbfb adds original owner-stop predicate to native
scalar service and passive capture, independent shared/permission/
revision gates unchanged, stop wakes existing runloop, 400ms bounded
join unchanged, no native IPC preemption claim. 45b75eae adds actual
isolated original command owner-stop case between Role and Name:
unchanged independent provider revision, stop gate checked, original
receipt retired, zero reducer deliveries, noncompleted exact terminal,
reservation drain, existing provider cleanup oracle. Test not yet
passed. Exact11bc1c03471ebe0ee4e1611414345a5fdd9717e8
CI47604273363 targeted command stop queued; native-lane
17bef83cbf021b3f1f9e2a4a02db6d683465fe88 CI47604301418 queued
standard/native packaged passive. Existing running and pending
qualification evidence not cancelled. New review-only command wake
ref/workflow isolated to avoid cancellation of older queued review;
no production workflow modification or main merge.

D0 e97c6eb5 second combined native-ready review candidate cc052a64
NOT common qualified pin, approved3cb47061 specifically Windows
isolated; MAC stays0321f2cc exact core/runtime. W3 259aaee0 latest
acknowledgement/demand-recovery followup requires D0 common review.
Native rich integration cannot unilaterally repin. Remaining: actual
approved rich linked/scratch/traversal owner/directory integration,
general AX positive revision/sensitivity (notification silence
unqualified), opaque memory/deadline/drain, W2 production modality
owner and physical acceptance; original pathological single-line
fixture still fails safely, no false completed qualification.
Local fmt/standalone overlay fmt, all Mac shell syntax, classifier13/13,
OpenSpec29/29, diff PASS. Disk ~6.0GiB, no local heavy build, other
worktree edits, physical Mac, active interception, lease/budget
increase or accepted exhaustive rerun. Native lane source published
through exact review refs, W1 branch locally ahead.

### Checkpoint 18 qualification follow-up

Exact87b0696f CI47603111488 completed SUCCESS, all eight enabled
jobs green (optional stress/soak not run). Independently inspected
artifact15968651849: normal receipt-bound original role/name
role11027us, total16638us, one reducer delivery/terminal/drain;
revision rejection role5594us, retirement7514us, zero deliveries/
unique terminal/drain, title notification NOT_OBSERVED; both provider
cooperative exits. This qualifies the scalar dispatch correction
independently of the separate real wake test. Prior missing-name
failure retained; exact cause of previous failure not proven.

432db619 CI47603698959 native workspace check PASS, strict native
Clippy FAIL because Rust1.99 deprecates AtomicU64::fetch_update;
packaged passive wake fixture not reached. Actual failed job log
inspected. 71e72dc3 replaces only diagnostic saturating counter
method with pinned Rust try_update, no warning suppression or
semantic authority change. Queued 17bef83c/47604301418 contained
identical independently confirmed lint defect and had status pending
with zero jobs; explicitly cancelled this unstarted run and recorded
supersession, no executed diagnostic evidence removed. Corrected
owner review e507fdcdb278e7f8f953dcb9d61910e961dd1add
CI47604520760 pending. Actual command owner-stop11bc1c03
CI47604273363 remains queued and separate; it uses earlier equivalent
counter API (targeted test, not strict qualification). Native wake
and direct demand passes already recorded remain valid.

## Checkpoint 19 — command stop accepted; original document receipt and passive lifecycle guards

Exact11bc1c03 CI47604273363 targeted native wake/command job SUCCESS.
Independently inspected artifact15968054612: normal original role/name
role2646us, total5159us, two broker wake signals, one reducer delivery;
independent revision-revoked role3686us, retirement286us, zero
deliveries; owner-stop-between-role/name role2557us, total2595us,
retirement15us, original provider revision unchanged, actual stop gate
checked, original observation irreversibly retired, zero deliveries.
All three one terminal, exact reservations drained, two original
signals and actual cooperative provider self-exit. Native pre-wait
wake unit PASS. Simulated contract-test input only, no native input
suppression, effect, or speech. This qualifies the new owner-stop
scenario at exact tested revision, not packaged production activation.

8003f9b2 integrates independently original owner receipt into the
actual pinned shared-credit demand/revision fixture before admission,
with permanent original retirement on independent witness loss;
combined original-authority/privacy predicate at final acceptance and
additional checks between root metadata/count calls. Full historical
fixture keeps its prior original scope; no accepted exhaustive
standalone rerun. First94cd14e6 CI47604925200 strict native lint FAIL:
Rust1.99 try_update is newer than vendored xa11y declared MSRV1.88.
Owner e507fdcd CI47604520760 same independently inspected lint failure.
2f8fbcba replaces the purely diagnostic wake counter with one wrapping
fetch_add atomic, no retry loop, authority or MSRV change. Counter
comparisons only bounded fixture runs; wrap not authoritative.
Exact ec164c0b CI47605138696 strict native lint and layout oracle PASS;
actual receipt-bound long-line demand FAIL after two accepted exact
ranges (38513us and40081us). Artifact15969370917 inspected:
native paired focus/window -25204 post-range, post-focus229328us;
original C1 lease and epoch still current at rejection. Owner joined,
provider exited cooperatively. Provider elapsed4376.604ms,
CPU4337.190ms, peakRSS463650816 bytes, max loop gap3021.734ms,
3 observed >150ms intervals. Further evidence of pathological layout
association, not exact internal AppKit cause or a completed demand pass.

06e5f620 ordinary passive compatibility worker checks actual stop and
shared host retirement in its existing acquisition and publication
predicates; preserves Secure Input/TCC guards, no new active input/
command transport or positive shared authority. Unexpected remaining
worker/privacy failure retires shared state, reports runtime fault.
4a868469 additionally guards bounded existing TextEdit/synthetic pilot
AXStringForRange, AXValue fallback, visual-line parameter queries,
role/subrole and final original checks. Refuse protected or denied
visual-line results rather than silently falling through. No new
native content acquisition after a denied check; actual synchronous
IPC and legacy send are not atomic with policy transitions. Adds
native unit pre-acquisition denial assertion. No physical text
acceptance claim. d0cbe318 validates actual CFRunLoop source validity
and original owner attachment at registration and in negative
receipt/fence checks; detached source retires local observer, bounded
existing retry only for a new observation. No positive notification
or revision proof. Wake unit also checks source detached on retirement.

b5e6a960 adds separate equal-size line-broken independently revisioned
demand control, preserves original pathological long-line case and
independent markers/witnesses. Demand early failure now exits all
partial transfer/acquired scopes first (pinned transaction Drop
cancels), explicitly retires original receipt and shared authority,
checks exact cache/ingress drain, remains failed even if cleanup passes.
No fake completion, retry, deadline extension or relaxed cleanup.
Exact95b11d0b89bc7ac63beb69665688b85f3710f2b3
CI47605650173 targeted original and line-broken demand receipt cases
queued, exact core/runtime0321f2cc. Owner exact4634c20e225490da4be4c5c6ebe8243b136c19f8
CI47605654391 pending standard/native packaged passive and unit gates.
Older pending 2ca6b7bf/47605143564 was superseded by GitHub concurrency
when dispatching latest same-ref review (was pending/no jobs at
previous check); retain all actual executed evidence.

D0 still e97c6eb5 (Windows-only3cb47061 isolated approval; combined
cc052a64 not common qualified pin). W3 now94a31455 adds original
reading binding and streamed word boundaries. Need D0 exact approved
Mac common revision before actual rich directory/linked page,
subordinate scratch and traversal lease integration. Request narrow
Mac isolated pin with concrete native demand root/ordinal projection
and original owner/credit receipt; do not create substitute transport,
generic revision authority from AX notification silence, or new budget.
No main merge, activation, physical Mac, heavy local build or accepted
exhaustive standalone rerun. Local format/overlay format, shell syntax,
classifier13/13, strict OpenSpec29/29 and diff PASS; disk6.0GiB.

## Checkpoint 20 continuation — isolated native linked publication build

Owner explicitly authorized disk recovery. At 4.5GiB free, verified no
active Rust builds, process references, recent writes (120min), or
mounts on the independent BlindBase desktop build cache. Removed only
2361 rebuildable .rlib/.rmeta files (2.93GiB measured logical size)
from its native-target/debug/deps and downloaded APT archives;
preserved source, test executables, independent acceptance evidence,
databases, models and all agent worktrees. Root recovered to7.5GiB.
Future BlindBase native build regenerates intermediates. No other
agent source or test executable modified. Free space subsequently
declined to6.1GiB as other host activity continued; no heavy local
build, download or new worktree in W1-MAC.

D0 exact259aaee0 approved isolated MAC linked/traversal integration;
b225cbdb accepted second portable baseline and separately approved
f31285d8 isolated W2/W3 reading binding, not a mandatory MAC repin.
Keep MAC core/runtime exactly259aaee0 in the new isolated review.

e0c0e97f CI47613095898 failed locked dependency resolution before
compilation. Correction e2f43b54 restores EXACT previously qualified
native dependency closure (objc2 0.6.4; objc2-app-kit, objc2-foundation,
objc2-core-foundation 0.3.2; objc2-encode 4.1.0;
objc2-exception-helper 0.1.1; dispatch2 0.3.1) absent from the
approved common lock. Original common package entries preserved
except native workspace dependency edge; no package upgrades.
CI47613712335 native strict lint PASS, locked lab build failed only
E0505 consumer borrowing coverage storage in tuple destruction.
a41cd1fb fixes explicit order: release old/restored/end pins,
consumer, storage, assembly, directory. Exact163bb805
CI47614043726 native strict lint AND locked lab build PASS.
Actual fixture step FAIL before provider launch, missing isolated
overlay tests/macos/build-fixture.sh. Artifact15972676792 inspected;
no native traversal, directory/refetch or qualification claim.

d517ff48 strengthen actual native root drop proof: explicitly release
retained root while original traversal reservation is still charged,
sample after actual native release and compare post-owner-drop
ledger. First root binding now also checks exact original page
credit during native acquisition. After eviction assert exact
descriptor Demand and matching original directory Refetch; restore
text, range, position, lines, words, paragraphs and spans, verify
AllResident. Failed acquisition explicitly retires original receipt
and shared authority, ensures one noncomplete terminal and exact
cache/ingress drain. No extra ledger or deadline adjustment. Direct
page scratch remains direct because structured header API requires
it; no simultaneous spending of a converted subordinate pool and
direct scratch. No opaque AX/CF allocation cap claimed.

c401d98a/38efa92b add independent linked same-length revision
control: retain actual prepared original refetch and evicted pin,
provider journal retires BEFORE same-length native paragraph change,
permanently retire original receipt and C1, reject old prepared
refetch and directory lookup, preserve charge for retained pin until
actual drain, observe independent r2 receipt, verify unique
noncomplete terminal and cache/ingress zero. Host result uses existing
expected revision retirement path. No new content after witness loss,
no recovery as a replacement revision. Separate control does not
substitute for normal complete linked traversal. Restore previously
qualified build-fixture.sh in isolated overlay; locked script build;
original linked and revision controls both execute on hosted ARM64
with existing PID-bound cooperative exit/no-overlap oracle.

Exact0665ee11ad38d6334d6fab1a8f14a9fd13abcf3d CI47614462021
published and running. All source changes committed and reachable
through review ref; core/runtime trees exactly approved259aaee0.
Local fmt, overlay fmt, classifier13/13, OpenSpec29/29, diff PASS.
Native linked runtime remains unqualified pending actual execution;
original long-line failure remains preserved; no production authority,
live install, active interception, output, main merge or physical Mac.
