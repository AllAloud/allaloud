# D0 — coordinated DOC-P01 and W2 interface checkpoint

Status: incremental implementation accepted; no production activation,
native completion or main merge. Reviewed on aiserver. This record is
coordination-only; existing lane starting revisions do not change.

## W3-WEB: fixture interface pinned, production gate remains open

Reference candidate 0321f2cc5f6b34b177c1a224b1579d0b077c66b8 (including
167c0b33 and 41e6c6f1). Approve for compile-checked isolated native
adapter development: original DocumentTransferKey, page order/continuation,
DocumentAcquisitionRequest, non-cloneable DocumentCredit, reserve_page
and reserve_page_with_scratch, pre/post-call validate, allocate_bytes,
set_reply_len, accept_bytes with retry preserving the acquired page,
and terminal observation. Do not create parallel native transports or
credit ledgers. This is a provisional fixture interface pin, not a
production ABI or an instruction to merge the full W3 branch into each
native lane. Use W3-owned isolated adapter examples or D0-reviewed narrow
integration patches; do not edit other agents worktrees. D0 will serialize
events.rs with W2, then publish one common integrated revision.

Eight transfers, four builds, 1 MiB/32-slot essential headroom accepted
as provisional stress-test parameters within existing ceilings, not
final performance qualification. Real queue slot and byte reservations,
cache/scratch ownership and old pin accounting are substantive progress.
A reserved transport slot is not yet reducer publication. accept_bytes
advances order but not the final structural/semantic coverage proof.
DocumentPublicationSlot is one window, not a document directory; finish
checks retained allocation after construction, not preallocation proof.
Require a genuinely bounded resumable linearizer and a continuous
accounting chain from native acquisition through decode/build/install.
Bind verified page order, structural coverage, provider end and
publication; prevent an older pending segment replacing newer requested
coverage. Independent cancellation must wake every affected owner even
when no credit is returned; shared Notify is a wake hint, not fairness
or cancellation proof. Demonstrate contention-safe headroom, bounded
critical service, no starvation, release exactly once and eventual
progress across multiple transfers; no assumption that caller-supplied
node counts or initialized lengths prove provider coverage. Keep Complete
disabled until obligations hold. No budget or depth-limit increase.

Reported 792 core + 176 runtime tests pass, 5 ignored; source-reviewed,
not independently rerun. Hosted 47589602185 targets exact candidate;
5 standard jobs green, 2 running, 2 optional soaks skipped at review.
Original Windows 10,172,221 retained bytes before private envelope
exceed 4 MiB; legacy fault reproduced on both architectures. No claim
that isolated 42 MB transfer or 40 MB structural coverage establishes
native navigation equivalence. Preserve native lab and reference gates.

## Windows

Accept 50120f5a3e5ae8681eedaf815068b3644a4f40f7 narrow xa11y-windows
fixture range extension in provider layer for continued development.
Opaque UIA character movement is not UTF-16 offset evidence. Checked
adjacency/containment/progress and strict decode into reserved bytes
are appropriate. Native BSTR, clones, intermediate COM objects and
provider allocations still need independent ownership/bounds evidence.
Keep original range until acceptance, verify native revision and
cancellation before/after calls; no full-tree cache fallback. Expanded
coverage 12294 UTF-16 units / 20490 UTF-8 bytes still pending native
execution. Previous d824881b reported individual native successes,
but full native and portable CI failed. Exact 50120f5a OpenSpec
47589090619 passed; full CI 47589088328 failed Windows strict Clippy,
native 47589120421 queued. Later e5ee92a7 adjusts label comparison;
qualify actual descendant, do not infer green. Earlier Edge failures
remain open. Bounded IA2, C1 registration and LargeDocument pending.

## Linux

Accept cb2439fa26870f23b0c0cd3f44390dcf13b9f1a9 synthetic cancellation
evidence and audited transport limitation. GIO fixture local return
0.085 ms vs independently observed drain 498.921 ms: one sample,
not a production latency percentile. Client return is not provider drain.
Exact pinned zbus 5.19.0 source checks a 128 MiB message limit and resizes
the incoming Vec before application validation; message-count queue
limit or post-decode check does not establish the DOC-P01 bound.
Production content receive remains blocked. Authorize Linux owner to
evaluate supported library-level preallocation limits first; if absent,
propose a narrow upstreamable bounded-receive extension to the existing
provider dependency or explicitly reviewed supervised isolation. No custom
protocol stack, global dependency replacement, raised limits or silent
truncation. Require aggregate receive/queue/scratch accounting including
headers, signals and concurrent replies, bounded retirement/reconnect,
original sender authority, correct handling of rejected frames and
independent credit/terminal evidence. A client connection or helper
exit does not prove remote application work stopped; distinguish local
ownership release from opaque remote work, quarantine retired provider
and limit outstanding/replacement work. D0 reviews dependency patch
and qualification before adoption. Keep existing provider-layer owner.
CI 47588929024 exact 5f52ebb3 now passed; cb2439fa fixture not yet
independently rerun by D0. GTK large-field timeout and inotify open.

## macOS

Accept local bc58f640, a4b78f09 and b06fce08 as implementation
checkpoint, not published/native qualified evidence. Existing fast
samples remain; full target 135001 children and 160 edges, pages <=64.
Post-call denial before retaining individual handles is an important
fixture case, not proof of actual OS interruption or all CF releases.
600s separate exhaustive lab deadline accepted solely for this new
workload; timeout is failure, no change to production deadlines or
old gates. Report actual coverage, peak RSS, retained allocation and
page timing separately. Native run 47589305331 targets 6b1ee72a,
not latest local commits; running at review. Publish and run exact
descendant after existing useful CI, preserve permission-blocked
classification. AX revision/authority and bounded opaque allocations
remain unqualified. Continue existing W1-MAC lane.

## W2 and Say All

Reviewed 94e38c1e, 1c2e5669 and later local 6be186ac / 5cd65068.
Agent reports 196 then 200 runtime tests passing; D0 did not rerun.
Remote W2 branch at 5575fab4 at review; publish actual candidate,
verify exact hosted source before integration. Selective reading cut
is distinct from global epoch retirement; only successful explicitly
authorized interactive/critical commitment may cut reading. Preserve
independent alerts; failed admission never cuts; no false health loss.
Pending reading releases; prepared/attempted resources stay charged
until actual abandonment/release. Exact-tag cancel and stale mark
rejection are not acoustic proof.

Authorize narrow additive shared seam proposal: capture immutable
reading-cut generation at original W1 command commitment, not at
command_origin derivation. Current local implementation fences already
derived origins but delayed first derivation or re-derivation can
refresh reading authority. One authoritative generation; specify both
race orders of command commit vs cut, failed cut, overflow, delayed
derivation and repeated derivation. No scheduler/engine locks, waits
or native calls on keyboard path. D0 reviews atomic commitment and
serializes with W3. No live Say All until this is mechanically fenced.

Do not extend original short command publication deadline. Propose a
single-use current authorization to start a bounded, independently
revocable ongoing reading session with original provenance, document
root/revision, anchor, reading generation and output route/epoch.
Independent health refresh is necessary but cannot renew retired
session or reauthorize old command. Existing producer and scheduler
only. W3 provides validated logical units and original revision-pinned
continuation, not raw transport fragments. Partial same-revision
coverage is not speech authority. Current document retirement revokes
C1 and wakes W2 before replacement usable; cancellation of unpublished
staging does not revoke unrelated committed coverage. Late retirement
cannot affect new revision. Cursor mutation needs final original
authority fence. W3-TEXT is future, not a blocking agent.

## Coordination

All lanes continue independent passive work; fixture adapters against
pinned vocabulary only. No active typed interception, mixed legacy
operation or physical acceptance. D0 next common checkpoint requires
reviewable W2/W3 integration patch, native seam examples, actual stress
and terminal evidence. No broad new agents. Root free approximately
7.4 GiB: hosted builds preferred; no simultaneous heavy local builds
or new full checkouts. Existing 5 GiB floor and budgets remain binding.

## Linux shared-credit and receive ownership follow-up

Reviewed published 5afe796af52d69492274f2f4c1e5ca3766d134d6 and isolated
472adcbbfa84efba4f78f6c0b77e465a59f827bd (direct parent 0321f2cc).
Accept fixture integration approach: actual original credit, reserved
UTF-8 destination, scalar and byte coverage, exact acquired page retained
on contention, continuation advances only on acceptance. Two controlled
source tests, not live native authority or native transport integration.
Exact 47592648197: Linux native workspace, format/reference, RustSec
passed; Windows failed; Linux portable and macOS jobs running at review;
extended workloads skipped. Individual new test execution not verified
by D0; do not claim full qualification. No integration merge.

Reviewed dbbda712 aggregate zbus 5.19.0/zvariant 5.15.0 proposal.
Approve direction for isolated integrated fixture development ONLY:
preallocation receive reservation tied to actual shared serialized Data
backing lifetime, including clones/slices; independent terminal signal
on bounded receiver retirement. The synthetic 8192-byte atomic allowance
is not a production ledger. D0 authorizes W1-LINUX/W3-WEB to propose a
narrow nonblocking subordinate scratch lease derived from the original
DocumentCredit, if needed for transport lifetime overlap. Alternatively
demonstrate a strict scoped borrow with all transport/decoded owners
drained before parent release. No independent budget, detached accounting,
native retry or authority renewal. Parent and child accounting must
conserve the reservation and keep it charged until actual last owner
drops; connection-level unsolicited/control frames require separately
reserved space within existing limits. Preserve provider-wide outstanding
limits and local vs remote drain distinction. W3 owns shared API changes;
D0 approves pin and serializes integration.

Require native end-to-end isolated D-Bus fixture using actual credit and
patched receive owner: accepted range/Unicode oracle, retry without
reacquisition, retained Data clones after parent cancellation, exact
final drain, pressure, source retirement and revision change. Qualify
headers/handshake/ancillary/decoded/queue/metadata and allocation peaks,
including partial broadcast and reply-routing-before-retirement race;
no lost essential events or implicit recovery. On connection retirement
revoke affected C1 authority, independently disarm and notify, reject
late results and recover only from fresh verified owner. Do not attach
unqualified pressure-retiring transport to active control path. No
production Cargo patch/lock change approved: demonstrate narrow reviewable
upstream proposal, compatibility/default behavior, dependency provenance
and reproducible build/test evidence before adoption. GTK large-field
timeout, inotify, actual provider matrix, C1 ownership and typed dispatch
remain open. W3 current head cbe8b4e3 requires separate interface review;
do not switch fixture pins without D0 coordination. W2 now published
6afea046. Root free 7.1 GiB; no new checkout or heavy local build.

## macOS exhaustive native capability acceptance and shared-credit review

D0 independently queried runs, downloaded and archived original diagnostics
with SHA-256 verification and ZIP integrity checks:
- 47590244869 / b06fce087f7cced27278c14758fc06ce2d6bb7d9, failed,
  artifact 15962596910, b917d8fb461f2b4fe4f76a8926aa253103c69d28b378c7eb4118c8289469a727.
  Exhaustive probe returned Protected at 1.07 s, RSS 6684672 bytes;
  not completed coverage. Preserve negative evidence; exact reason for
  previous guard denial remains undetermined.
- 47591757826 / 4105260a75f4ac3cec93e149f8c71b40a7674b0d, success,
  artifact 15963441860, 6d87cb78d42c83592229777b82ed277079044831284745d17816da62e4712bc8.
  Build metadata exact SHA, macOS 15.8.2 arm64; classifier 18 PASS,
  physical keyboard/acoustics/application compatibility/VoiceOver NOT RUN.
  Full structural oracle: 10000/157 pages/6631871 us/max119106 us;
  25000/391/18059937/max117789 us; 100001/1563/166697178/max283994 us.
  Identity/order/parent verified for all 135001 children, depth160,
  max batch64, post-return cancellation passed. Process wall191.86s,
  maximum RSS6881280 bytes (6.5625 MiB), not aggregate provider memory.
  Text: 1100000 UTF16 units/1100005 UTF8 bytes/270 pages/735ms;
  direct bytes 1766us, 8192 scratch/12288 destination, post-return denial.
  Same-length changed-content fixture confirms extent/focus not revision
  authority. Direct bytes explicitly shared_credit=false; full coverage
  revision_pinned=false. No physical or live production acceptance.

Accept exhaustive synthetic native structural, text and post-return
cancellation capability assignment as completed. Keep sampled fast test
and full independent oracle. Fixture lifecycle isolation/diagnostics
reviewed; do not weaken native protection or foreground guards.
Native performance: mean page ~42.2/46.2/106.7ms respectively, largest
page 284ms; not a latency percentile or causal diagnosis. Do not eagerly
walk all children before first usable content. W3 demand scheduling must
measure time to first usable, requested anchor/range, cancellation and
interactive service under native acquisition; retain complete logical
coverage obligations without requiring eager residence/traversal.

Shared review 0d519549350061f79c8a713348cdba18db54b586: git diff
against 0321f2cc confirms byte-identical core/runtime trees. Approve
fixture-only lab-boundary approach (narrow target-specific lab dependency
subject to D0 final integration review). Real EventSource host obtains
bounded sink, fixture-specific immutable revision journal/anchor checks,
native direct UTF8 destination with real credit, original page retry.
Not generic AX revision proof. CI 47592779397 exact review SHA:
macOS native workspace failed at Isolated native AX shared-credit fixture;
portable macOS/Linux, native Linux, RustSec, format/reference passed,
Windows running at review. Do not call this integrated qualification
until the failed fixture is resolved with exact-revision evidence.
Latest native 47592825654 targets df2e6f5b83a7e90f4fb64c40fffe46d7d819a6c5,
running at review; f6295a63 evidence-only local. Preserve useful runs.
No production crate-layer/manifest changes or main merge approved.
Continue actual shared native adapter and independent authority work;
opaque AX/CF allocations, original provider registration, revision
transitions, typed input/output, physical/acoustic gates still open.

## W2 watchdog/rendering review and first combined engineering candidate

Accept portable checkpoint 80d020ad4e448001f282d087dfcdb44c59c97f2e /
a66ea3490ea3f9afc1e2c1056e68238db374e611. Exact failure claim competes
with terminal release on native owner atomic; replacement blocked until
claim resolves. Stale terminal does not invalidate unrelated alerts.
Existing typed announcement measures before bounded render; provisional
1024 items is a presentation work bound, not document limit. No physical
output proof. Reported 788 core/211 runtime pass, five ignored; D0 did
not rerun. Earlier 47591188927 at 43698654 all seven standard jobs passed.
47592319523 at 6afea046 standard and command stress passed, ingress soak
running at review. Latest 47593428387 at a66ea349 pending. W3 cbe8b4e3
standard CI 47591510540 passed.

D0 has CREATED AND PUBLISHED an isolated combined engineering candidate,
not a production integration acceptance:
integration/review-w2-w3-doc-p01 at 3a2cfd1139cb33ab3d867f15b34675748796ec3a.
Parents preserved through two non-fast-forward merges from D0 bc581adf,
W2 a66ea349 and W3 cbe8b4e3. The only conflict was events.rs.
Merge c595d275 unifies DocumentEpoch in one atomic value and adds W3
broadcast Notify alongside W2 AtomicWaker. Successful compare-and-retire
and try_advance notify both after advancing; stale expected epoch does
not mutate/wake. W3 waiter uses the shared state, preserving register-
before-check. Added deterministic combined wake regression 3a2cfd11
covers both transitions and stale rejection. W2 speech/command/renderer
sources unchanged; W3 semantic/linearizer/coverage/segments sources
unchanged (only wait path adapted in document_publication.rs). No
native activation, manifests, corpus, CI assertion or budget changes.
Format, diff and OpenSpec/reconciliation passed at merge; new test
formatted, not yet compiled or run. Hosted CI with both optional
extended stress/soak dispatched; strict OpenSpec dispatched separately.
Do not adopt this branch as a new production baseline or merge into
main pending exact combined verification. Original implementation
lanes continue. Actual reducer cursor integration, committed retirement
ownership, native adapters, full memory/coverage/physical gates open.
No additional checkout or heavy local build; D0 original worktree
restored to authoritative integration branch. Free space ~6.9 GiB.

## Windows real IA2 shared-credit and structural checkpoint

Reviewed b351439d7375290151a54da2c413351f05eadf45 and isolated
7cc7c5d0e49c8c8136c4027d17c1ce1c2f8ee141. Core/runtime trees exact
0321f2cc. Native 9408992e run 47593263701 jobs 145904461093 x64 and
145904460911 ARM64 independently confirm 12294 UTF16 units, 20490 UTF8
bytes, four accepted pages, elapsed 22033/37326 us. Both tests failed
with expected transitional startup ingress fault, not full pass.
Accept corrected narrow fixture expectation at 7cc7c5d0 for testing:
completion flag after all preceding assertions, exact error match,
NeverStartHook sentinel; no generic error-as-success or native hook.
Intentional fixture retirement is not a permanent production rule that
ordinary document retirement should fault the whole reader.
Structural walker retains caller-reserved ancestor stack and pending
record; rejects insufficient scratch and stale authority, advances only
on accept. Accept fixture approach, pending actual native execution.
257 fields independently checked, not a full shared structural-page
publication oracle; stack slots cleared is not external COM allocation
proof. Connect to W3 linked coverage and preserve authoritative revision,
resource ownership, retry/cancellation and provider-end validation.
Fixture-only serialization acceptable; no native owner or hook lock.

Exact 50cd79bf standard CI 47590915349 all seven standard jobs passed.
D0 independently downloaded and verified SHA256/ZIP integrity for
consolidated native coverage 47590917751 artifact15963386193 and
47593263701 artifact15963389658; privately archived on aiserver.
Both acceptance flags false in both runs. First both EdgeAddress and
ChromeAddress pass; successor EdgeAddress passes both but ChromeAddress
x64 fails. Keep intermittent address transitions open for both browsers.
LargeDocument and Notification both fail on both architectures;
Firefox readiness blocked, actual navigation not reached. Do not
weaken original assertions. Isolated acquisition success does not
establish bounded installed document or native recovery. Latest
47594248544 b351439d and 47594254662 7cc7c5d0 six standard jobs passed,
Windows pending at review; native 47594257739 exact 7cc7c5d0 running.
D0 combined 3a2cfd11 OpenSpec 47593969674 passed; CI 47593919299
six standard jobs and command stress passed, Windows/ingress soak
running. No new mandatory interface pin, no merge or activation.
Continue production native owner and W3 structured fixture integration
on existing lane; do not repeat standalone milestones unnecessarily.

## macOS demand acquisition and revision retirement follow-up

Reviewed isolated 501486a5c00accaf7815b784e45141cd2e5eaa5b;
core/runtime source trees exact 0321f2cc. Exact 66525708 run
47593461624 failed native shared-credit fixture Stale; six other
standard jobs passed. Exact dc6333f6 run 47594129303 likewise failed
native, other six passed. D0 independently downloaded and archived
artifact 15964172460, SHA256
115b600aabb75e71f82da8a36ca2c4ab4bc6f51c5a884fe1a3f74e52d2acf0c2,
verified ZIP integrity. Full mode Stale remains unexplained.
Demand mode records three exact 4096-unit ranges (0,549990,1095904)
at 22546/28279/33776 us, first exact range including setup 672010 us.
Internal PASS reports same-length revision change, old page rejection,
C1 retirement, cache drain, retirement checks 33us; published=false.
Then harness reports Fixture self-exit not confirmed, exit1. Accept
these as successful individual native assertions, not a passed whole
scenario. Separate provider lifecycle/shutdown investigation from
full traversal Stale. Host-retired guard after deliberate retirement
is consistent with expected rejection, not evidence of privacy failure.
Do not weaken cleanup oracle, protection, original revision, lease or
authority. Use exact stage diagnostics and distinguish native identity,
lease age, epoch/generation/source, host close, admission contention
and native error; do not assume 250ms lease expiry caused failure.
Ordinary retirement should eventually be cooperative, not permanent
runtime fault. Test isolated provider exit and confirm process lifetime,
bounded worker join, and preserve failure evidence. Latest
47594576945 exact 501486a5 still running at review.

Approve bounded scalar comparisons and immediate CF object drop as
fixture improvements; explicit known synthetic TextArea missing/unsupported
subrole rule is not general provider sensitivity policy. No native
opaque allocation bound inferred. Demand partial ranges have native
UTF16 coordinates, not established global normalized offsets; no
fabricated predecessor coverage, no Complete or directory publication.
W3 latest 54ee4b07 introduces restricted rich closed-block pipeline
and subordinate scratch proposal; separate D0 review required before
repinning adapters. W2/W3 combined 3a2cfd11 all seven standard jobs and
command stress now passed, extended ingress soak still running.
Do not switch native lanes to new baseline until D0 approval. Continue
actual shared native integration and independent revision authority;
no further exhaustive standalone run required. Free space 6.3 GiB;
no heavy local build or new checkout.

## Linux C1 action fixture and subordinate scratch interface pin

D0 reviewed c30e3c22ece003836129389cbb26e3659230e5c3 and isolated
edee862135a75ece7e494c149f85b673658893ff. Accept fixture design:
existing command admission, explicit test-only binding, original object
and revision, one registered owner and broker action, independent private
D-Bus peer effect journal and supervisor call count. Both positive
receipts must be real; with verified effect Completed, without
OutcomeUnknown; no redispatch, no duplicate terminal, final zero broker
inventory. No default activation binding or production authority.
Fixture journal is controlled data, not a general native effect oracle;
production evidence must bind actual observation to original request,
target, scope, revision and effect, with cancellation/permission changes
and unknown outcome handling. Agent reports independent protocol tests
passed; D0 did not rerun. Combined action CI 47596085515 exact edee8621
pending. Earlier 68c57563 run 47594372970 standard CI passed.
Core/runtime trees at edee8621 exact 0321f2cc. Continue deterministic
in-flight cancellation and native typed role/name/action qualification.

D0 approves the additive DocumentScratchPool/DocumentScratchLease
interface from 54ee4b07, pin source 62065fc8cff060c7174cc7310ab471265203ae24
for ISOLATED fixture integration. Scratch source unchanged between
these commits. This is permission to move Linux isolated fixture to
the newer shared reference, not a mandatory all-lane repin, production
ABI or acceptance of the entire new rich pipeline. Coordinate exact
patch with W3; preserve neutral core/runtime trees, keep existing
0321f2cc results. Pool converts the original scratch lease once;
child Arc charges include estimated metadata, clones preserve same
backing, parent release closes admission independently, last backing/
pool releases original scratch and worker registration. Conservative
whole-pool retention accepted for fixture testing; no second budget.
Do not spend direct scratch twice. Require actual transport backing
guard integration, wrapper/header/decoded/queue allocations reserved
within the original allowance, unsolicited/control frame policy,
remote drain distinction, exact final release and pressure tests.
Pre/post validation is not a native effect fence: test reserve vs
parent-close/cancel race, charge retention for a reservation won before
close, reject new allocations after observed close, validate at actual
allocation/use and final admission, no stale publication. Do not claim
atomic allocation prevention merely from sampled validate. W3 owns
shared correction if needed. Bound pool-handle retention and test
parent/child/wake/worker races, including retained Data clone after
retirement; no opaque provider-memory or allocator-rounding proof.
Production zbus/zvariant adoption still not approved; upstreamability,
full accounting, default compatibility, dependency source/lock audit,
native provider matrix and retirement/recovery remain required.
No raw native retries or alternate scheduler. GTK long-line mutation,
inotify, foreground registration and actual native service remain open.

W3 54ee4b07 hosted 47594401415 failed three localization-catalog test
jobs (Windows and both neutral). Successor 62065fc8 adds precise literal
declarations and page-independent staged rich units; hosted
47596006517 running. Rich publication/full semantic integration
requires separate review. Combined 3a2cfd11 standard jobs and command
stress green, ingress soak running. No main merge or interception.
Root free 6.3 GiB; no additional worktrees or heavy local builds.

## Linux shared scratch and C1 fixture qualification accepted

D0 independently retrieved exact run 47596894358, native job
145915877604, SHA 75666f820d7ed73a259003a616fcd57d2f17c447.
All eight applicable jobs passed (Windows now green); optional stress
and soak skipped. Three controlled-source and nine explicitly executed
native tests passed: six document and three C1 command tests. Unicode
600000-scalar/retry 0.69s; provider retirement 0.03s; sampled pool
15791/16104 B with original 16384 B scratch retained through parent,
owner and pool drop and actual backing clone; final zero. Independent
supervisor confirms provider absent, one actual action call and correct
effect journal for both Completed/OutcomeUnknown. Accept this isolated
native milestone and typed C1 fixtures; not production accounting,
registration, permission or active input. Tracked core/runtime exact
62065fc8; temporary lab-only compilation injects test sources and
source-verified dependency patches, not production Cargo adoption.

Reviewed 5e00aada and c52de13e: real private X11 focus + AT-SPI numeric
role/state, original sender PID/UID and bus, ordinary/protected/ordinary
observations, no protected text/name acquisition, independent provider
exit with bus surviving. Accept fixture design and three agent-reported
passes, not independently rerun. Application XID journal and sampled
epoch cannot establish generic identity or detect unobserved A-B-A.
Approve narrow additive PASSIVE provider-layer seam proposal in existing
xa11y: content-free original lifetime/role/parent/defunct/unknown state
boundaries before payload normalization; daemon-verified exact sender
retirement and independent loss notification. No new transport, active
hook, positive C1 grant, unbounded payload or permissive fallback.
Qualify event loss/pressure, authentic original identity, independent
revocation and fresh registration; X11 client/window/process binding
requires independent proof (not application PID property), unknown
composition/security remains ineligible. D0 reviews code/dependency
changes before production adoption. GTK 600000-line mutation remains
unresolved; observed CPU-heavy provider call is not causal proof.
Inotify open. Do not repeat accepted isolated milestones unnecessarily.

W3 dc09f2af5f0670b5d8563754414ea9f21badbe7a reviewed: one atomic
closed/used word orders reservation vs parent close. Approve additive
scratch correction for next isolated Linux fixture pin, coordinated
with W3; exact hosted 47597595035 running, not qualified yet. Existing
62065fc8 evidence remains accepted, no mandatory other-platform repin.
Reserve-before-close retains charge until actual release; does not
linearize native calls against C1 retirement. Retest actual native
backing on new pin, preserve prior results. Production dependency
adoption remains gated.

## First combined W2/W3 portable baseline accepted

Exact 3a2cfd1139cb33ab3d867f15b34675748796ec3a CI 47593919299 now
all nine jobs passed, OpenSpec 47593969674 passed. D0 verified logs:
command stress 20 rounds x100000 offers, 83000 accepted/17000 passed
and exact terminals per round, peak64 slots/54296 B; 3.82s.
Controlled ingress 1800.016s, 84686 rounds, 1354976 critical ordered,
18969664 mouse delivered, 8129856 shed, 84686 stale pages discarded
and current pages delivered, peak242 slots/542710 B, queue wait
upper p50/p95/p99 127/127/127us. Synthetic only.
D0 promoted qualified code via merge 3209a8265d966af5c5dd34608e01e393d1912228 on
integration/reconcile-reader-runtime; diff confirms production crates,
manifests, CI, agents and tests identical to exact qualified candidate.
This is accepted portable engineering baseline, not final native or
production qualification. Existing native fixture pins remain valid;
latest W2/W3 descendants still require separate reconciliation and
review. No active interception, main merge or release. Root free
approximately 6.1 GiB; no heavy local build or additional checkout.

## Windows linked structural acceptance and transfer-lifetime native ownership

D0 independently inspected 6b87bfb7 native 47596728980 workspace logs
145915353303 ARM64 / 145915353393 x64: both
chromium_ia2_linked_structural_projection and chromium_ia2_linked_cancel_after_stage
passed, as did shared linked coverage tests. Standard CI 47596726663
all seven jobs passed. Accept this isolated linked native projection and
staged cancellation milestone, not complete rich publication. Fixture
explicitly projects structural occurrences and controlled textarea text,
not all name/value/role/state semantics; fixed stack/alias oracle is not
continuous native resource accounting. Do not repeat accepted standalone
tests unnecessarily.

Reviewed 3133160e observation receipt invalidation and 4804cf7c provider
metadata move. Exact standard CI 47598857628 passed seven jobs. Accept
narrow passive receipt fence and provider-layer ownership; no positive
C1 grant. Validate callback registration completeness, original lifetime
on replacement/stop/fault, event loss and reentrancy, permission/desktop/
process/revision, actual native ID allocation bounds and opaque COM
deadline/drain. Sampling cannot prove all transitions. f4b38781 native
typed-command host fixture uses modeled input and synthetic output,
not physical interception or W2 native acceptance. Review runs
47600030237/47600028157 actually target isolated e92c93ccecc3d861c3c93547e51e830c894ddbaf,
not ordinary HEAD f4b38781; pending at review.

D0 archived 47599152665 / 6dc66dbd coverage artifact15966935751 and
performance ARM64 15966860277/x64 15966580635 with SHA256 and ZIP checks.
Both address/modes/landmarks jobs green, native compilation/workspace
both pass; LargeDocument/Notification fail both, Firefox not reached.
Both acceptance flags false. Exact document-focus read ARM64 41162us,
x64 21520us, native text acquisition_us=0/deferred=true/acquired=false.
Not comparative benchmark or end-to-end latency. Legacy full-tree
focus-quick still 10005 nodes, conservative heap 10162216 B ARM64 /
10182226 B x64 before inline envelope, FullFault both; no budget increase
or truncation. Must replace legacy bulk publication with qualified W3
path; maintain original laboratory assertions and editable field behavior.

Approve a narrow ADDITIVE transfer-lifetime native ownership proposal
for W3-WEB/W1-WINDOWS isolated development. Existing per-page scratch
pool deliberately retains WorkerLease across backing clones and blocks
next page until drain; cannot hold it for the entire native ancestor
stack while acquiring subsequent pages. Need a separate scoped lease
FROM SAME cache ledger and original TransferState, not separate budget
or authority. W3 owns generic implementation; Windows owns COM frames.
Reserve bounded stack/frame/identity metadata capacity before native
acquisition; one exclusive traversal owner per original transfer,
separate from per-page worker registration, no parallel native calls
or new provider outstanding capacity. Preserve original key/generation/
epoch, nonblocking validation, independent terminal wake, capacity and
actual owner drain; page-specific scratch separately charged, no
double spending. Retained ancestors survive admission/retry between
pages; cancellation/retirement closes new work immediately while
retaining charge until actual COM releases on owning apartment.
Ensure drop order native objects before charge, no unbounded clones,
replacement flood or cross-apartment moves. Require tests for pressure,
duplicate owner, retry, multiple pages with ancestors, cancellation
while pending child/old owner held, owner replacement, exact final drain
and no false completion. Opaque native allocations remain separately
unqualified. Existing cbe8b4e3 fixture evidence remains valid; no actual
new transfer-lifetime API exists at reviewed W3 0d3fe10a. D0 will pin
the exact additive revision after implementation review; do not invent
or substitute page scratch, or modify shared sources in native lane.
Continue independent Windows work meanwhile. No main merge/activation.
Root free ~5.9 GiB; no heavy local build/new checkout.

## Second combined native-ready W2/W3 review candidate

Reviewed df62bc11/e13cb344/b6657e3b: existing TtsManager and renderer,
single-use invocation under exact manager/route and original output
origin, native call outside ledger, unknown effect retires exact
operation without replay; callback identity/actual release remain
native-owner obligations. Accept controlled TtsEngine fixture and
independent optional modality discovery approach. NoSpeak/preview,
unsupported marks/ByJaws/multipart capabilities stay explicit;
discovery is not delivery/alternative arming. Previous 848b6724
47598863482 eight enabled jobs green; exact b6657e3b OpenSpec
47602543083 green, 47602540500 standard/stress pending at review.
Agent 789 core/228 runtime passes not rerun by D0.

Important next correction/qualification: bounded pronunciation runs
under the output ledger try-lock in submit_payload_at_boundary, with
logical peak-charge check before render but no independently retained
preparation lease. It excludes other ledger users during conversion,
even though independent atomic cancellation may still revoke authority.
64*stage_limit+8192 is a provisional accounting estimate, not actual
allocation or CPU latency proof. Essential retained-entry reserves
do not guarantee essential render availability. Measure worst
supported dictionary/Unicode/numeric expansion, contention, Busy
receipt retention, urgent feedback and native terminal processing.
W2 should move expensive render outside short ledger guard using
a charged single-use RAII preparation reservation in the SAME ledger
and original route/manager/authority, then revalidate and commit,
preserving exact reserves, cancellation and resource release; no
unbounded prepared queue, new scheduler, budget increase, truncation
or implicit replay. Coordinate logical unit demand/splitting with W3
rather than rejecting ordinary long reading without recovery.
Preserve native ownership through actual cancel/release, no acoustic
claims, no legacy/fenced mixed owner activation.

D0 created separate review branch integration/review-w2-w3-native-ready
at cc052a649ef5cd0ec42edce1f42002210e7692f2 from accepted D0 0353942d,
W2 b6657e3b131403f675951f1a9563959199e67523 and
W3 3cb47061eb1c5e82e03daaaf04abda64430457e8. Both merges clean;
W2 cursor/editing/dictionary/pronounce/command/speech/synthesizer
sources exact; W3 document/linearizer/contracts exact except previously
qualified unified epoch wake path in document_publication.rs.
Format/diff, strict OpenSpec 29/29, reconciliation passed. Full
hosted CI 47603125973 with both optional workloads and separate
OpenSpec dispatched. Not a qualified common pin; original D0 baseline
and native fixture pins stay valid. No new worktree or local heavy build.

Reviewed W3 native_traversal.rs at 3cb47061: existing cache reservation,
exclusive one-shot transfer registration, noncloneable unbound permit,
thread-local bound native state dropped before permit, original
page-credit identity check, separate per-page worker, cancellation
wake, end receipt waits actual drain. Approve exact 3cb47061 for
ISOLATED Windows transfer-lifetime fixture integration only, subject
to hosted qualification 47602058584 (queued at review). No native
allocation or COM release proof from generic wrapper; caller must
bound actual capacities, prevent uncharged native clones/escape,
drain partial construction, use original credit pre/post each call,
test stale outstanding page, cancellation and replacement. No
production grant or whole-rich-pipeline acceptance. Continue actual
shared native adapters and W3 demand/cursor integration. No main
merge, activation, release or budget increase. Root free ~6.0 GiB.

## Windows cancellation/teardown and corrected native traversal pin

Reviewed 6e7658c931fa46c46b842050fdf983ae1a65f6e8: accept
between-call original-ticket checks, explicit unregistration results,
sticky cleanup failure and no process-slot reuse on unproven teardown.
An already executing COM call may block; successful removal alone is
not remote drain proof. Require callback/worker drain, partial
registration failure, repeated stop/start negative controls and no
stale publication. Role-completed/Name-cancelled regression must prove
one native call, zero output, unique terminal and balanced broker.
Previous eb24b9f1 standard 47604927295 and OpenSpec 47604929662 green.
Latest 47605643740/47605646066 target immediate successor
c743200cb14499ca33ae1f3a723b1745440eec35. Windows job145943496935
failed no-unwrap/expect/panicking-macros gate; new worker test includes
explicit panic macro; exact gate log unavailable at review. Correct
test construction without weakening gate. Native jobs running.
ARM64 startup latency unresolved; no relaxed deadline.

D0 approves exact W3 259aaee0c09eaaa18e75807a6f481404a4ee2966
for isolated WINDOWS AND MAC native linked rich/demand/scratch/
transfer-lifetime integration. Exact 47603508242 seven standard jobs
green. This supersedes 3cb47061 for new Windows work and permits Mac
repin from 0321f2cc. Private accepted receipt binds original transfer
Arc, page header, unique acquisition serial; native_destination borrows
original credit and bounded bytes. Local native commit only after
exact admitted receipt, including final page; failure poisons rather
than replaying. No new queries/actions from commit, no uncharged
native clones, owner-local release before reservation drain, original
credit pre/post on subsequent work. End requires final acknowledgment
and actual owner drain; not native provider-end proof or Complete.
Preserve earlier evidence and neutral source trees. No production ABI
or automatic other-lane repin. W3 94a31455 reading binding still needs
separate reconciliation; latest 47605345433 Windows source gate failed.

## macOS owner-stop and receipt-bound demand evidence

D0 independently archived run47604273363 artifact15968054612
(SHA256 bb3cb4588ef466ef4d3bbc26d4cbc7092d4e30ed62bfff908a8a771719ec0c00)
and run47605138696 artifact15969370917, both SHA256/ZIP verified.
Exact 11bc1c03471ebe0ee4e1611414345a5fdd9717e8 targeted native
job145939213647 passed. Normal role/name 5159us, revision retirement
286us, owner-stop 15us. All three report terminal_once and
reservations_drained; normal one reducer delivery, both retirement
cases zero; owner-stop original revision unchanged and original
observation retired. Accept isolated native command/owner-stop
milestone. Revision journal used, AX notification NOT_OBSERVED;
simulated input, native_effect=false, speech=false. Not positive
production event authority or acoustic qualification.

Long-line artifact confirms two exact 4096-unit ranges at 38513/
40081us, native focused pair -25204, current original lease/epoch,
owner join true. Provider main-loop gap3021.734ms, CPU4337.19ms,
peakRSS463650816 B (~442.2MiB), not reader heap. Evidence supports
provider unresponsiveness, not exact internal cause or lease expiry.
Keep long-line scenario failed; equal-extent line-broken control
b5e6a960 is a differential control, not replacement acceptance.
Reviewed 8003f9b2 original receipt checks, d0cbe318 actual CF source
validity/runloop membership checks, b5e6a960 early failure retirement/
cache+ingress drain. Approve fixture direction, negative-only observer
evidence; ensure teardown/source replacement cannot revive receipt,
bounded wake and no further content acquisition after retirement.
Missing/unsupported subrole exception only for controlled fixture.
Latest targeted95b11d0b 47605650173 and owner4634c20e 47605654391
running; 95b11d0b core/runtime exact0321f2cc. No extra exhaustive
standalone acquisition or physical Mac work. Actual native linked
publication, general authority, opaque resources and recovery open.

## Corrected second combined review candidate

cc052a64 run47603125973 three standard jobs failed catalog
no_words_outside_the_catalog (802 core library tests passed on
inspected Linux/Windows jobs); other standard jobs/stress green,
soak running at review. W3 259aaee0 adds exact grid/true per-file
nonspoken identifiers, no catalog gate weakening. D0 merged that
qualified correction into review branch integration/review-w2-w3-native-ready
at cc742fd23c11e135471dcffdcc918416f8cbcd6e, preserving W2 sources,
W3 updated document/linearizer sources and unified epoch wake.
Format/diff/OpenSpec29/reconciliation passed. Fresh exact hosted
CI with stress/soak and OpenSpec dispatched; not yet qualified.
First accepted combined baseline remains authoritative; no main
merge, active interception, budget change or heavy local build.

## Linux consolidated native acceptance and measured connection accounting gap

D0 independently retrieved d7292328 / 47604886272 exact hosted logs:
all nine applicable jobs green, optional stress/soak skipped.
145941141830 three targeted native tests passed: retained pressure
13794/16112 B original scratch16384/final zero, oversized refusal
with exact old-owner retirement/retained slice drain/distinct fresh
registration, pending cancellation and independently observed remote
drain. 145941141893 20 ordinary unit tests plus eight explicit native
opt-ins green, including real GTK/XRes linked scalar 0.95s, independent
event-only A-B-A revocation, original registry/alias/sender retirement,
128 raw content-free boundaries during pending native work, malformed/
inconsistent state rejection, no protected content acquisition.
Accept consolidated isolated transport/lifetime/foreground milestones.
Not generic production window/object identity, composition/security
or active authority. No need to repeat equivalent milestones.

Heap diagnostic exact ca4cb2435940cb8c3dc1370bdca3774b2e300a08
47605358526 job145942611384 passed; D0 independently inspected actual
log. Tracked shared sources/manifests/lock exact dc09f2af. Requested
Rust layout bytes process-wide baseline79530, connected152686,
connected peak170388, retained156656, closed with slice147874,
drained144789, peak170388, delta90858, 272 allocation calls delta,
frame2373, pool11029/16112, original scratch16384, shared final0.
Measurement passes, NOT memory qualification. Process-wide concurrent
activity, allocator rounding/realloc transients and non-Rust native
storage not measured independently; remaining live bytes not proof of
leak nor transport-specific attribution. Connection setup alone exceeds
page scratch estimate; do not increase scratch or infer exact bound
from a single observed peak.

D0 approves next focused engineering step: propose and implement
isolated same-ledger connection/control lifetime reservation using
original provider registration and existing cache/provider ceilings,
in coordination with W3 and C1 owners. Separate lifetime connection/
handshake/control/queue/decoded metadata from per-page payload and
traversal leases; reserve before actual creation, account real capacities,
retain through true drain, bounded outstanding ownership and replacement.
No independent budget, second transport or scheduler. Validate measured
attribution with controlled repeated baseline/setup/retention/drain,
multiple connections, pressure and failure injection, distinguish native
opaque resources and remote work. Independent lifecycle control cannot
be starved by document payload or silently dropped. Use exact existing
source-verified zbus/zvariant patch series; prepare reproducible
dependency/provenance/default-compatibility/upstream review. Approve
isolated implementation and packaging review, NOT production dependency
adoption while measured accounting gap remains unresolved. D0 will
review concrete bounded integration and then decide adoption; no need
for further standalone acquisition reports.

GTK 600k single-line provider stall remains failed; local retirement
qualified by agent, not upstream correction or remote stop. Continue
bounded failure recovery and upstream reproducer/report; no provider
patch or relaxed deadline needed to hide failure. General foreground
registration remains negative-only pending independent object/window/
process identity, event continuity, composition/security. Unknown
ineligible. Inotify errno24/128 and orphan session counts agent-reported;
authorize read-only host inventory and narrow remediation proposal,
NOT broad process kills, unrelated session shutdown or global sysctl.
Explicit host-owner authorization required for actual remediation.
Root free ~5.9GiB; no new checkout/heavy local build. No main merge,
production activation or modified budgets.

## Second portable baseline accepted and shared reading binding published

D0 independently verified d13741fb31c1140469044c12a62ac66abbd94a4c
run47607699285 all eight enabled jobs green (ingress soak skipped).
Accept W2 portable checkpoint. Detached charged rendering, exact
progress receipt and pending playback-control/auxiliary drain are
controlled portable evidence; actual native callback retention,
scoped stop and acoustic/device behavior remain open. Agent timing
512 samples not independently rerun. Preserve one owner, original
ledger and reserves; Busy keeps exact event; no fabricated callback,
terminal overtaking, implicit replay or modality arming.

Exact corrected second combined cc742fd23c11e135471dcffdcc918416f8cbcd6e
CI47605999835 all nine jobs passed including both extended workloads;
OpenSpec47606003110 passed. D0 merged into authoritative integration
at 518fe0fb9827cc2d4550693b195d70214e9c1d50. Production crates,
manifests, lock, CI, agents and tests identical to qualified candidate.
Accepted portable baseline only.

D0 created integration/review-w2-w3-reading-binding from that baseline,
merged exact W2 d13741fb and W3 94a314552d625a2e72b81013d63e8350ca690fae
without unresolved conflict, applied W2 proposed common patch into
actual output_port/document_window.rs at 713712ef5c2b16660cfd12b5d7b4e53744d5501b.
Review: actual noncloneable W3 cache-charged binding shared by one
original W2 session, exact registered lane/transfer/root/scope/
generation/epoch, Busy preserved, independent exact revocation,
resident/demand/unknown distinct. Binding is not native or speech
authority; existing final fences still required. Corrected W3 source
gate violation (explicit panic callback in Busy word test) with
boolean observation and assertion, preserving exact negative oracle
and unchanged reliability gate. Result f31285d8b0e5e9ad374ac37bcd5b00cb4b1b849d.
Fmt/diff and pre-correction strict OpenSpec/reconciliation pass.
Exact hosted CI47613171204 dispatched with command stress and separate
OpenSpec. APPROVE f31285d8 for isolated W2/W3 reading integration
development, pending exact compile/strict CI. No production pin or
mandatory native repin. W2/W3 coordinate one original resident pin/
existing VirtualCursor ownership, no whole-buffer copy or new cursor,
actual same-transfer cancel/Busy/demand/refetch/terminal/cursor tests.
Sentence/oversized logical unit semantics remain open. Actual native
output and LAB-P02/C6 remain unqualified. Do not mark live continuation
complete just because binding compiles. No main merge, activation or
budget increase. Root dropped to 4.4GiB below 5GiB safety floor;
stop heavy local builds/new checkouts, prioritize coordinated
generated-artifact inventory/cleanup, no unrelated deletions.

## macOS native linked/refetch and subordinate scratch acceptance

D0 independently verified exact 0665ee11ad38d6334d6fab1a8f14a9fd13abcf3d
47614462021 job145971331440 and e55033c60c08377b0439f4ed6a69935acf901bf5
47615016306 job145973066935, both successful. Privately archived artifacts
15973230558 SHA256 d26e8b6435521f32128a22132c4a539c88eb4d1ff180f297404c1c1500fadea1
and 15972752648 SHA256 0aaaa8d3a56d3beb387eca9004ebbe521a61411298843f1bb40bed16f1fd445c;
both ZIP integrity checks passed. Shared core/runtime trees exactly
259aaee0 on both candidates. Native/lab manifests and lock differ
(73 added lock lines, objc2 family and target-specific lab dependency);
no production dependency approval inferred.

Linked fixture actual four native nodes, three pages UTF16 16/8/15,
UTF8 16/13/15 =44 bytes, exact admission/acknowledgment/resident checks.
Native root released while cache still12666928 B, owner drop then
12665304 B (1624 B reservation release). Evicted demand and exact
fresh native descriptor refetch restore checked text/coordinates,
AllResident. Independent same-length revision case holds16859880 B
cache and rejects original refetch in29us, original receipt retired.
Both owner joins/cooperative provider exits pass. Complete=false and
live_install=false explicitly. Accept restricted native rich linked,
demand/refetch, traversal lifetime and revision rejection milestone;
not arbitrary document coverage, actual host cursor/reading or
generic production AX authority. No repeated equivalent tests.

Scratch normal and cancel cases acquire actual8 UTF16 units in
312 B backing allowance, retain real Arc backing, original page
worker excluded while retained, closed pool rejects, final backing
drain releases16384 B original scratch. Unique terminals, cache/
ingress drain, owner join and cooperative process exit both pass.
Accept native subordinate scratch ownership milestone. Logical
caller-owned capacity and fixture drop ordering only, no opaque
CF/AX allocation, remote cancellation or allocator RSS proof.
Preserve pathological long-line failure, no deadline/limit changes.

Next Mac work: propose narrow serial native adapter integration
against common runtime (not wholesale merge of lab branch); map
actual original provider registration/revocation, live installation,
existing host demand/cursor path, negative permission/focus/provider
loss and scoped native output lifecycle. D0 reviews exact production
source and dependency/layer/provenance deltas before adoption.
No positive grant from fixture journal or observer registration.
Physical accessibility, acoustic/device and arbitrary provider
coverage remain gated; no Complete, interception, main merge.

Common f31285d8 exact CI47613171204 all eight enabled jobs green,
OpenSpec47613173119 green, ingress soak skipped. Accept isolated
portable reading-binding reference for actual integration, not live
reading completion. Keep previously nine-job-qualified authoritative
baseline pending combined descendant review. W3 newer sentence/
connection proposals require separate review; no mandatory repin.
Server free14GiB verified after coordinated cleanup; no D0 deletion
or local heavy build. Existing 5GiB safety floor remains.

## Linux common connection ownership pin approved

Reviewed Linux 294ec3b597b990c456d0f88bd91022bbfa1674b5
W3-CONNECTION-INTEGRATION.md and w3-connection-binding-review.rs,
W3 0c4a876f1c89ae70627c7281a311a0748080d03b native_connection.rs,
provider-wide known-provider claim and original page credit checks.
Exact W3 CI47614597656 all seven standard jobs green (optional
stress/soak skipped). APPROVE exact 0c4a876f for isolated Linux
native connection integration. Replace temporary local control
registration with common owner/pool/lease; preserve original
provider, runtime, source/generation/epoch, exact transfer key
and page credit, one connection, sequential native requests.
Preserve earlier dc09f2af evidence and tracked shared trees.
Source-only adapter not compiled or native-qualified at review.
Use existing runner and targeted native two-page qualification,
not another registry or budget. 112KiB storage/16KiB control is
a provisional partition within same ledger, not a proven bound.
Actual connection, driver, frame, signal, wrapper and teardown
storage must remain charged to last real owner. Test setup failure,
Busy exact page retention, old backing drain, pressure before builder,
provider-wide alias/foreign credit rejection, independent terminal
notification and local/remote drain distinction.

Accept Linux review finding: try_reserve_control validates via live
try_read and may reject under writer contention even with unused
control capacity. No silent signal loss, unchecked content or retry
on unknown delivery; terminal retirement is fail-closed. W3/C1
authorized to design narrow pre-reserved content-free retirement/
teardown notification ownership, independent of live-state lock,
bounded and tied to original registration; negative authority only,
no action/content grant or post-retirement new allocation. Both
partitions close on retire; charge necessary teardown storage before
builder, keep actual owner close/join outside lifecycle locks, no
new capacity, no release from revoked future alone. Qualify event
loss/pressure and Busy while independent retirement remains live.

Newer W3 a8c3f47f58cfda200c2503b45c8c9e9d0a1b74d0 all seven
standard jobs green 47615987636, native connection source unchanged,
but sealed-window retained charge reduction is separate experimental
accounting change (2x estimate,64KiB floor). Do not automatically
repin. Production zbus/zvariant dependency adoption remains gated
on actual complete allocation accounting, compatibility/provenance,
native correlation and recovery. General foreground authority and
GTK upstream failure remain open. Root ~13GiB; no new checkout,
heavy build, main merge, production activation or budget increase.

## Windows large native forward publication/refetch and LAB-P02 pin

D0 independently inspected exact 8d2824c8628986fd34f26936d651d4e6acc23931
run47616490572 native workspace logs145979051373 ARM64 and
145979051649 x64: chromium_ia2_large_forward_semantic_coverage
passed both. Native compilation both green; both workspaces
100 pass/1 fail/9 ignored, Firefox exact range field not found.
Do not describe whole native workflow as green. Tracked core/runtime
exact259aaee0, as is latest isolated 5bb859f4. Reviewed 5d15f348:
actual 5000 native paragraphs forward, original first root/paragraph/
optional leaf identity, exact role/title/shape/extent/native text
against independent oracle, original ClosedRefetchCredit and
descriptor, fresh bounded acquisition rather than replay old
continuation. Native references dropped before seal, exact digest
and logical position validated by refetch finish/install; forgotten
ranges remain Unknown. Accept restricted first-window native refetch
and large forward semantic coverage on both architectures.
Fixture health renewal and synthetic revision witness are NOT general
provider authority. Not arbitrary rich tree refetch, live host
installation, aggregate COM memory or Complete. No equivalent
standalone reruns merely for more status evidence.

Reviewed 7fc331568b166cb5150f499f680c9e660fc8b1b3: establish original
Firefox root only after independent exact fixture title, reject
replacement after pin, unchanged deadline. Latest native run
47618088730 actually 5bb859f4, ARM64 job145982740316 already failed:
owned_window=true, root_seen=false, expected_utf16=29, zero nodes
probed, Unsupported after 30s; 98 pass/1 fail/9 ignored. Not evidence
title correction solved readiness. Diagnose actual native document/
title/provider readiness without relaxing original authority or
deadline. x64 and other laboratory jobs pending at review.

APPROVE exact common W2 84f381976f8bc412bb698ddd001b5ac0aa9609b5
for isolated Windows LAB-P02 native integration; CI47615914907 eight
enabled jobs green, OpenSpec47615917552 green. Descends f31285d8,
actual notification_output::IsolatedNotificationReduction uses
one fresh C1 bounded sink/sole receiver, original observation tickets
and positive correlation, existing W2 fenced preparation/manager.
Independent equal-text reports separate; attested pair only. Raw
notification fixture, not production presentation/history or native
audio qualification. Preserve exact native registration-local identity,
capture before acquisition, no post-dequeue reconstruction; actual
native two emissions and duplicate/pair controls, final tagged
invoke/terminal and drain. Review Busy at bind (consumes receipt);
must not silently lose essential event or fabricate/reacquire ticket;
explicit fail-closed outcome or coordinated retention correction.
No unconditional global dedup deletion. Newer43e7d488 history/routing
revision CI47616742696 macOS neutral tests failed; not approved pin.
Do not repin existing document fixtures unnecessarily.

Authorize narrow staged Windows production adapter proposal against
common runtime (not wholesale native lab branch merge): original
provider/context binding, shared bounded document host installation/
demand/refetch, existing cursor/reducer/output, legacy bulk replacement
only where qualified. Keep fail-open recovery, native input off,
original budgets and all laboratory assertions. D0 reviews exact
production source/manifest/CI deltas before adoption. Firefox,
LAB-P02, actual startup/restart reliability, positive C1 authority,
native accounting and physical acceptance remain open. Root8.8GiB
at review; no heavy build/new checkout, main merge or activation.

## Retained native rich refetch result pin

D0 reviewed exact db35c0beab8b35f8f1c9d342703c477eac69f5b7,
including changed refetch/segment sealing code and regression assertions.
Previous d319f780f859bc3d251b6bb9471900ea8019fb86 run47619773996
all seven standard jobs green. Exact db35c0be run47621112603 at
review: Linux/macOS native workspace, format/reference and RustSec
green; Windows and both neutral suites pending, stress/soak skipped.
Agent local runtime211/2 ignored, DOC-P01 43/43 and scoped Clippy
reported, not independently rerun.

APPROVE db35c0be as an isolated development pin for W1-MAC retained
native rich recovery (Windows may opt in if needed, no mandatory
repin). Keep original transfer, descriptor, acquisition/build/scratch
reservations and actual owner witness. stage/stage_table move original
root/context/explicit Permission into ClosedRefetchWork; prepare keeps
raw owner on preflight WouldBlock, performs bounded shape/capacity
and original digest/extent checks before retaining unique rendered
result. try_finish revalidates before sealing, preserves rendered
result on WouldBlock, no additional query/render. Nonretryable failure
drops payload before credit; caller explicitly abandons demand.
Installation independently fences original directory descriptor/serial
and retains pending segment on Retry. Existing consuming compatibility
finish still loses result on Busy; not suitable for retrying native
adapter. Permission at staging is observation, not ongoing authority;
owner must independently verify original native revision/permission/
registration on retry and before final publication. Keep actual backing
leases through last release. No additional authority, new worker or
budget. Qualify native early/late/install Busy and cancellation,
denial, original source change during retained wait, exact table
header context, no repeat acquisition, drain and no resurrection.
Exact full hosted result pending; approval is development only.

This pin includes intervening W3 changes since259aaee0: bounded
oversized plain piece history/replay, native connection ownership and
retirement, experimental sealed-charge compaction. Prior hosted
success and source review of refetch do not certify all these changes
for production. compact_closed_charge uses twice estimated retained
capacity with64KiB floor; remains provisional, not measured complete
allocation accounting. Preserve original budgets, no claim of
arbitrary rich nesting or whole-unit oversized rendering. W2/W3
must qualify original logical unit semantics without fragment speech
or fabricated boundaries, explicit unsupported if necessary.
No wholesale integration merge or activation. Root6.2GiB; avoid
heavy local builds/new checkout and coordinate generated storage.

## Linux common native connection qualification and negative retirement pin

D0 independently inspected native job145986644880 at bcc5aecb:
four explicit native tests pass, persistent two-page exact Busy
retry, alias/foreign credit refusal, pressure before builder,
actual Data/Connection independent retention/drain, failed builder
nonreuse and control refusal while live writer held independently
cancels original transfer. Charge131416 B, final shared release.
Tracked common core/runtime/manifests/lock exact approved0c4a876f.
Accept restricted native common connection integration milestone.
No equivalent standalone reruns or complete allocator claim.

APPROVE exact d9f4da66e438377cec9c2ea7a9b4e3bfc5a77e97 for
isolated Linux negative-retirement integration; exact hosted
47618361506 all seven standard jobs green. Reviewed
NativeConnectionRetirement: pre-reserved control child, original
TransferState Arc, signal_loss closes original partitions and
terminates ProviderLost independently of live lock and later
capacity pressure. Real regression fills both partitions, holds
writer, retains Busy page, unique terminal, stale retry, final
clone drain. Existing short commit mutex is still used; not
lock-free or keyboard callback safe. No post-retirement resource
grant; negative scope is exact transfer, not entire provider or
all C1 command/output authority. Native adapter must separately
retire original provider observation, close/join and prove drain;
tracing/Notify allocation costs and teardown remain accounting
gates. Prepared Linux patch not compiled on new pin at review.
No mandatory other native repin, production dependency adoption,
new budget or positive authority. Intervening oversized piece and
sealed-charge changes remain experimental.

Reviewed c11b28b4 passive same-connection recv_position fence:
worker advances only after processing actual message; scalar and
fixed 12-byte state reply wait through position and recheck epoch/
stop. Original launcher alias rechecked after GetAddress. Accept
direction; native delivery loss/ordering not fully proven with
unmodified transport. Condvar timeout not an immediate independent
wake guarantee (epoch/stop changes and wake races need testing);
no keyboard callback wait. Fixed decode checks signature/extent/
endianness, does not account opaque receive-frame allocations.
Agent local20 tests and targeted launcher/scalar pass not rerun.
Exact passive candidate ae135f62 descends d7292328 and preserves
its tracked core/runtime/manifests/lock, NOT the 0c4a876f common
connection tree; separate fixture tracks. Hosted47622088854 queued
at review. No production general foreground authority inferred.
Keep inotify warning and GTK provider defect outstanding.
Root7.9GiB verified, no heavy local build/new checkout or activation.

## Restricted whole-unit reading, Mac host attachment and combined reference

D0 verified exact W2 4f4e7668f0012dc044ec96eb48c544551747fc89
CI47621636970 and b590d3272c6fde85b091da55a3516a606cce9e0b
CI47623682734 all eight enabled jobs green; OpenSpec47621639349/
47623685080 green, ingress soak skipped. Reviewed 78fe0849
WholeUnitPlan and aa589e27 final terminal reduction. Accept restricted
resident logical line/paragraph continuation, original pinned segment,
exact manager/profile and retained progress/terminal ownership.
Intermediate genuine completion advances only source checkpoint;
final original completed mark/terminal plus release commits cursor,
with final original authority recheck; deterministic cancellation
before final check rejects. This is portable controlled reducer
evidence, not physical playback/atomic external effect proof.
Normal nonfragmented units retain start-mark cursor semantics.
Agent local807 core/278 runtime and 32 profiles >16KiB comparison
not independently rerun. Actual resident fixture >512 B render
allowance, not >16KiB native resident field. ASCII letters/digits/
spaces/role markers only, active custom dictionary/ByJaws, arbitrary
punctuation/Unicode, oversized sentence/nonresident units remain
unsupported. Do not relax field or output budgets or infer acoustic
equivalence from normalized concatenated text. Continue exact grammar
and closure-aware streamed reading jointly with W3.

Exact W3 db35c0beab8b35f8f1c9d342703c477eac69f5b7 CI47621112603
now all seven standard jobs green (stress/soak skipped). Accept
isolated portable retained-refetch seam qualification.

D0 reviewed Mac b8150fb9aca84c432898403d7432164f567b1f33
host_refetch_attachment.rs and native_speech_progress.rs.
Accept narrow candidate direction: borrows original owner/provider/
transaction/directory; exact shared demand; one native acquisition
retained through later stages; normal reading withdrawal abandons
only exact demand, unexpected drop fails closed on exact transfer.
Actual shared build exhaustion harness and modeled metadata/reading
Busy are not real shared writer-lock or actual W2 output qualification.
Keep borrow/step outside host locks, preserve essential work during
wait; after installation re-resolve original bound logical unit.
ProgressService retains exact occurrence through shared lifecycle/
mark reduction then local acknowledgment; no terminal overtake,
lost order faults original op, never infer actual backing release.
Agent five portable callback tests and 13 classifier tests reported,
not rerun. Main-thread exact tagged invocation, actual delegate
and resource release, cancellation during native acquisition, actual
table/refetch/host/reading integration remain unqualified. No bypass
or retry of previously blocked Mac publication/dispatch operation.

D0 created separate common review branch
integration/review-w2-w3-retained-reading from authoritative e03a2e08,
merged exact W2 b590d327 and W3 db35c0be, resolved three conflicts:
retain W2 borrowed sentence iterator and make W3 visitor/count/lookup
delegate to it (one grammar); retain W2 local-start lazy range scanner;
retain W3 zero-Busy-word assertion and later tests. Preserved unified
epoch wake, both text-unit binding and same-transfer check, W2
crate-private end validation. Exact W2 speech/pronounce/notification
and W3 retained refetch/coverage/native connection/segment sources
unchanged. Fmt/diff/OpenSpec29/reconciliation pass. Published combined
c0a33a0f0360dba55e32b1148a2b7fc0d3b4ae8a, fresh CI47650349230
including command stress/ingress soak, OpenSpec47650351842 queued.
APPROVE exact common reference for isolated W1-MAC/W2/W3 development
and permitted native qualification, pending exact hosted compilation
and tests. Optional Windows notification/native output adoption of
exact retained bind/tagged identity only after review and qualification;
no mandatory native repin. This is distinct ordinary D0 common-source
reconciliation, not Mac blocked publication. Prior qualified baseline
remains authoritative, no production adoption/activation/main merge.
Server root ~6.7GiB, no heavy local build or new worktree.

## Linux passive wake and native retirement acceptance; combined epoch correction

D0 independently verified exact 07843ae7185db75603f67d87a4d420bf854282d4
CI47650166052 all eight applicable jobs green, including Windows
strict gate. Native146084139677 logs show both processed-position
tests pass (early/concurrent negative wake, stale/uncertain sample),
20 ordinary tests pass, actual same-connection PID/UID role/state,
malformed state and pending GetState revocation/remote drain,
registry and alias loss pass. Accept controlled passive ordering
and wake milestone; no general delivery continuity or positive
provider authority claim. Exact 6a079692b7b75b706c4cfee070fb105f7f637515
CI47622548798 all8 green; native145996656591 both actual pre-reserved
ProviderLost cases pass with live writer held, including full
partitions, Busy original rejection and actual final drain.
Accept restricted native negative retirement milestone; no repeat
equivalent tests. Agent handshake allocation correction uncommitted
at last verification, pending-call correlation not accepted yet.
Preserve source/tests; no attempt to retry or circumvent blocked
publication. No native handshake proof or dependency adoption.
Continue authorized accounting, default compatibility, exact
correlation and general authority work via permitted operations.

D0 combined c0a33a0f CI47650349230 failed compilation (E0609:
DocumentEpoch has no field 1). D0 reconciliation missed newly added
native connection watcher using old tuple layout; own correction
86d57c5e885696a9cd39c06eb708e24a00fbac65 changes sole remaining
old reference to existing unified document.0.revoked notification.
Preserve all other sources and original wake semantics. Format/diff
pass; original combined OpenSpec47650351842 green. Fresh exact
CI with stress and soak, plus OpenSpec, dispatched. Use corrected
common reference for new isolated development; compile/test pending,
no production promotion. This correction is D0 common branch work,
not publication of Linux blocked changes. Prior accepted isolated
references and authoritative qualified baseline unchanged.
Root6.6GiB, no heavy build/new worktree/main merge/activation.

## Mac reconciled host and native release candidate review

D0 verified exact 86d57c5e CI47651334389 eight jobs passed
(including both native workspaces, Windows strict, neutral and
command stress); extended ingress soak running at review.
OpenSpec47651336855 green. Corrected common development reference
remains approved; prior nine-job baseline stays authoritative
until full combined qualification. No mandatory repin.

Reviewed local Mac ed55773ab52b624a40af95ecac3f2af0e20c952d
handoff and actual document_port, host_refetch_attachment,
native_speech_progress and native_speech_release sources.
Accept staged direction, not native qualification. Actual W2
request_refetch and original bound session replaces modeled
reading closure in candidate. Scope withdrawal retains unrelated
resident/provider state; test foreign demand, already resident,
root replacement, original session cancel during actual acquisition
and during each retained stage. Start original session currently
root-only per W2; no claim of arbitrary caret start.

D0 authorizes narrow isolated host/reducer attachment development
with W1-MAC and W2: actual committed SayAll CommandWork from the
existing sole reducer, original output_origin, same registered
OutputPort and original W3 transaction/directory/cursor. Existing
host FocusRouteDriver only supports focus/activation, not reading;
do not route SayAll through focus or legacy untagged speech.
Reuse actual admission and exact original work, retain on Busy
without recommit, finish exactly once after semantic acceptance/
explicit refusal; no engine/lifecycle lock across native work,
no forged origin, new input owner, queue or default interception.
A controlled fixture may use existing commit_reading admission
sequence without physical interception; distinguish fixture from
production. W2 and D0 review exact host diff before activation.

Authorize W3/W2 minimal qualification-only deterministic contention
seam using actual original EventSink live writer; bounded barrier/
release guard on a separate fixture owner, never hold writer while
calling native provider or speech, test preflight/raw, rendered
finish, pending install and actual W2 bound reading withdrawal.
No public general-purpose lock access or production feature default;
prefer crate-local test helper, if native lab requires feature
gate use opt-in test-only harness with exact scope and bounded
lifetime. No injected Busy substituted for actual lock oracle.
No budget or lock-policy change. Common successor needs D0 review.

Native original backing uses exact tagged invoke/control on selected
main-thread synth, delegate+utterance identity, ordered progress
and actual weak deallocation probes. Accept direction only. Full
operation identity at release/fault path needs W2 verification;
tag alone is not proof of matching manager or owner. Test foreign
dispatch/progress, partial delegate attach/detach failure, missed
terminal, actual stop/pause/resume, delayed weak clearing and
manager replacement. No drop/idle/timeout as release or acoustic
proof. Retain actual backing through uncertain effect and shutdown.
Selected TtsEngine override and original main-thread manager not
yet wired. W2 authorized to propose same-ledger single-use native
backing reservation before constructing NSString/utterance/delegate/
weak metadata; keep route-lifetime vs operation ownership separate,
charge actual supported capacity/copies, release after actual drain.
ENTRY_CHARGE is not this allowance; no extra budget or arbitrary
opaque AVFoundation allocation bound. Require existing priority
reserves, Busy retry and measured accounting, no implicit replay.
No approval of a numeric allowance until exact implementation reviewed.

Agent callback5/classifier13/OpenSpec29 local results not rerun.
No new Mac native qualification dispatched; prior blocked operation
untouched. Root5.8GiB at D0 check, near5GiB floor; no heavy builds
or additional worktrees. Original long-line provider failure,
general authority, real table/host native refetch, genuine native
release/acoustic and physical gates remain. No main merge/activation.

## Third portable baseline and repeatable closed-unit input

Exact corrected86d57c5e CI47651334389 all nine jobs green including
extended ingress soak and command stress; OpenSpec47651336855 green.
D0 promoted via d6c20810056d2b2555ec2e15845319a13c6dd4d0;
crates/manifests/lock/CI/agents/tests exact qualified tree.
Portable engineering baseline only, no native production activation.

W2 6e55e1b60d6cf131de20f8e94de415a35fe12f11 CI47653313683
all eight enabled jobs green. Reviewed b4cda9e1 fixed phrase-left
barrier and 3660f4cd detached preflight/audible selection.
Accept restricted phrase dictionary and silent-source milestone.
Original matcher/renderer retained, conservative interior ASCII
phrase boundaries, no edge whitespace/nonASCII phrase claims.
Full preflight checks every candidate before first output; silent
source attached to genuine completion checkpoints, wholly silent
Partial, no empty invocation/fabricated terminal. No normalized
text equivalence -> acoustic equivalence inference. Agent local
809 core/286 runtime not independently rerun. Broader grammar,
indivisible long runs and nonresident reading remain open.

W3 b13f9cf278d2ad45b32cede6caabec3c1d60532f CI47651894914
seven standard jobs green. Reviewed PlainUnitReader rewind,
consume and original closure pin; one rewind only at exhausted
first pass/no pending pin, exact transfer/lane, live+commit fence,
Busy unchanged; input consumption not output progress. Accept
isolated repeatable traversal interface, Word/Line only, Demand/
Unknown remain explicit; forgotten interior needs separately
qualified original native replay anchors, not invented ranges.
Retained plain refetch freezes observation/reply length, preserves
raw/rendered credit; nested mixed container changes require exact
combined/native review, no arbitrary nesting claim.

D0 merged both exact successors in
integration/review-w2-w3-repeatable-input, preserved both sets of
independent rich-pipeline tests (one append conflict, restored both
function endings). W2 speech/pronounce and W3 coverage/refetch/
linearize exact source checks pass; fmt/diff/OpenSpec29/reconciliation
pass. Published42c7ca92d80e4fafd4a0938a43e5e936ac3dc35d.
APPROVE for isolated W2/W3 nonresident input/grammar development
pending combined CI; stress requested, OpenSpec dispatched.
No mandatory platform repin or production adoption. Existing Mac
attachment/qualification-only contention and same-ledger backing
proposal authorization76629e43 unchanged. W2 owns native backing
reservation implementation; D0 reviews exact allowance, W1-MAC
selected main-thread integration. Root7.3GiB, no heavy build/new
worktree, blocked publication retry, main merge or activation.

## Complete nonresident two-pass recovery development approval

D0 reviewed exact b3f44ca4dd08ca0624b7e163491a5c7eac3da1e8
source, regression and handoff. APPROVE isolated W2/W3 development,
pending full exact CI47655721393. At review four standard jobs
green, Windows and two neutral suites pending; stress/soak skipped.
Combined42c7ca92 seven enabled green, Windows pending, soak skipped.
Existing common reference remains valid; no mandatory native repin.

Separate fixed metadata and resident limits under original exclusive
publisher and same cache. Cache reserve before Vec allocation,
capacity checked; append and refetch install enforce resident count.
Monotone lookup retains explicit Unknown for forgotten checkpoints.
Exact fragment extent, raw SHA256, scanner state and normalized
piece digest validated; Busy install retains same pending owner.
Original PlainUnitReader closure pin and one pending input pin,
one rewind only after full traversal; input consumption is NOT
native effect or semantic cursor commitment.

Agent fixture 40MiB each of two traversals, alternating source
pages and numeric UTF16 oracle, 1920 checkpoints, 1812512B metadata
charge, four resident directory slots, 3836 distinct replay demands.
Reference rolling hash and byte count match; raw/piece digest checks.
This is synthetic admitted source, not actual native provider calls,
speech or throughput. Same-context freshness refresh during long
fixture is not native revision/permission proof. Local217/49 tests,
Clippy and OpenSpec29 reported, not independently rerun.

Opt-in metadata cap16384 provisional, not default: at observed
944B/entry max15466528B (~14.75MiB,46% cache); actual charge
architecture-specific. Preserve existing32MiB ceiling and competing
owner admission. Review compact per-fragment checkpoints and reuse
of exact charged original raw fragment only after measurement;
no duplicate cache or extra budget. Measure distinct native queries,
bytes, preflight/rewind/first-audible latency, cancellation and drain.
Qualify actual W2 grammar refusal, retained Busy at both passes,
original revision/permission retirement, forgotten history, exact
terminal/final native completion; do not infer pronunciation from
input reconstruction. Oversized rich units, general provider authority
and native output remain open. No default limit changes, activation,
production adoption or main merge. Root7.1GiB at D0 check.
