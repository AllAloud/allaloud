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
