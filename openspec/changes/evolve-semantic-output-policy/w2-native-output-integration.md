# W2 handoff to W1-WINDOWS, W1-LINUX, W1-MAC and D0

Review source: W2 code 23cc7a67ccff91acd8a4beeb6201c06d85fc42da.
Common baseline reviewed read-only: 3a2cfd1139cb33ab3d867f15b34675748796ec3a.
Do not independently merge either lane. D0 publishes the next common source.

## All native owners

Use one existing platform speech owner, shared W2 OutputConnection and
exact OutputTag (session/incarnation/ID/epoch/document epoch/route). The
existing speech queue is not another scheduler for typed output. Retain
native handle-to-tag identity through submission, callback and retirement.
Separate logical attempt, native acceptance, start, registered mark, terminal
release, and independently measured acoustic onset/stop. Do not infer start
or mark from queue acceptance, worker liveness, untagged progress or idle.
Convert only the exact original manifest to supported native offsets;
account converted buffers and reject unsupported marks. Never speak raw
document transport fragments. Forward line-bound marks unchanged to the
existing reducer's commit_page_line_progress; preserve exact event on Busy.
Only the reducer may commit cursor position under original authority. No
native caret, scroll, highlight or voice call inside the ledger.

Keep the NativeDispatch payload until the actual owner releases its use.
Drop the shared payload before reporting terminal, then independently
establish all backend-owned resources released. Retain only the exact
tag/event on Busy, not a retry of the synthesis effect. Dropping payload,
worker stop request, channel disconnect and unknown effect are not proof
of native silence or remote release. Register the independent cancel
waker before checking exact tag; serialize native stop against handle
replacement. Never stop another application or a replacement handle.
Watchdog must claim the actual operation; distinguish operation loss from
route-level loss. Actual backend stall/cancel latency must be measured.

For device or voice change, retire via replace_route, wait for the
old exact inventory to drain using route_ready, then configure once on
the existing native owner. Issue new health_ticket before actual selected
route probe. A delayed prior ticket cannot establish replacement health.
A successful voice selection or configured engine is not selected route
health. Use recovery_voice/ configure_recovery_voice with the actual
installed permitted catalog; exact ID and explicit local fallback only,
no automatic download/network. Preserve original settings and disclose
fallback once. Failure/unknown effect does not authorize retry. NoSpeech
cannot advertise usable feedback. Explicitly test duplicate display names,
missing saved ID, restart offline, device removal, stale completion,
recovery and global stop while native owner blocked.

## W1-WINDOWS

Current existing paths: okur-windows/src/tts/{onecore,sapi5}.rs.
Map actual SAPI/OneCore stream/utterance identity to OutputTag, not just
latest mark or a successful Speak return. OneCore worker/audio ownership
and SAPI COM apartment/stream completion have different release evidence;
verify each independently. Existing worker_healthy is not acoustic/device
proof. Test installed stock and permitted local voices with exact IDs,
unplug/reconnect, unknown native effect, stale callbacks and genuine drain.
Coordinate LAB-P02 independent equal chess announcements vs positively
correlated duplicate; no blanket text-based suppression. Windows x64 and
ARM64 exact source tests; actual native/physical acceptance separately.

## W1-LINUX

Current existing path: okur-linux/src/speech.rs. Preserve existing
Speech Dispatcher transport. Map actual utterance IDs and index-mark
notifications to tags; do not infer terminal release from local heard
flag or successful CANCEL self command alone. Keep independent control
capable of cancelling only this client's audio; report opaque daemon work
separately from local ownership. No competing transport or daemon restart
of unrelated clients. Validate actual configured module/voice and selected
device with offline local policy. The DOC-P01 native receive gate remains
binding and is not relaxed by this output fixture.

## W1-MAC

Current existing paths: okur-macos/src/{speech,speech_queue,speech_rust}.rs.
Use the existing AVSpeechSynthesizer native main-run-loop owner; retain
native utterance identity across bridge and Rust path as applicable.
Do not reinterpret a coalesced queue mark, queue generation or successful
aa_speech_say as exact start/terminal. Account native text conversion and
actual delegate completion/cancellation before release. Preserve independent
cancel delivery without blocking the main run loop or stopping VoiceOver.
Validate exact AV voice identifier and actual selected output route,
including device changes and permission-blocked classification.
No duplicate output queue/engine and no activation.

## Independent modality gate

Current W2 port is speech-only. Independent tactile/cue delivery needs
real selected owner, its own exact health/release/cancel evidence, and
shared bounded inventory without a competing scheduler. D0 to review
aggregate eligibility separately from per-modality publication, so speech
mute/loss never grants speech from a tactile proof. No Braille-only
takeover until actual delivery is qualified. Optional cues cannot replace
essential feedback. Do not report tactile readiness or physical audio
from fixtures.

## Acceptance reporting

For each platform record exact source SHA, provider, OS/architecture,
selected backend/device/voice ID (no user payload), capability and actual
test coverage. Distinguish passed fixture, native tested, unsupported,
permission-blocked and physical not-run. Record each queue/handle/mark
release and stop request separately from acoustic result. Preserve prior
replay baselines and reference data. D0 combines overlapping files and
publishes the one common revision. No active interception or production
qualification authorized.

## Follow-up: exact progress and uncertain voice effect

W2 descendant 8d004da5 adds a bound-line continuity gate. Deliver the
exact committed mark before the terminal event. If a native provider
cannot establish that progress, do not fabricate a mark from completion:
the bound reading session retires, preserving the last committed cursor.
An abandoned preparation or cancelled line similarly cannot be skipped.
A Current terminal acknowledgement is not a continuation permit.
The independent session must remain current for each new unit.

Exact voice selection invalidates cached applied identity on uncertain
effect, without changing the saved requested voice. Do not retry or
automatically switch to another backend after an unknown-effect call.
A fake-backend test verifies the call count and saved preference;
platform/device and acoustic acceptance are still required.

## Follow-up: speech mode and exact release/offset adapter

W2 code 3ea4e417: set_speech_mode applies the existing explicit speech
settings. A mode change retires the previous output epoch and reading
session; obtain a new selected-route proof only after old native
inventory drains. Do not restore usability from a working speech
device when muted. On-demand publication uses the original eligible
command classification, not a native or text-derived guess. No
qualified alternate tactile owner yet; ordinary command ownership
remains unavailable when muted.

NativeDispatch::native_marks and mark_at_native_offset use the existing
UTF-8, UTF-16 and UnicodeScalar units, and exact original marks only.
For transformed SSML/voice/pronunciation text, validate the mapping
against the exact actually submitted payload independently. No
rounding, fabricated start/progress or reuse of a previous tag.

After actual native resource release is established, use
payload.release(NativeTerminal::...) and retain the returned
ReleasedNativeDispatch until acknowledge succeeds. Busy preserves
exact terminal identity; wrong port and duplicate acknowledgement
are rejected. The receipt carries no payload or new scheduler.
No repeated synthesis or untagged stop. For real native callbacks,
preserve exact handle, order, source, native conversion budget and
provider release evidence; physical onset/stop qualification separate.

Existing isolated page binding now supports Line, Paragraph and Sentence
via bind_page_reading_unit. The borrowed cursor is an isolated fixture,
not actual W3 document-window coverage. D0 must combine the next common
baseline before live integration. No independent merge or interception.

## Follow-up: existing TTS owner and independent discovery

df62bc11 + e13cb344 expose compile-checked queue_native_reading,
invoke_native and native_start patterns. Each platform keeps its one
existing TTS manager and native owner. After D0 publishes the common
pin, use queue_fenced_speech or queue_fenced_page_unit, retain the
original PreparedDispatch on Busy, then begin_native_call and invoke
the same NativeDispatch exactly once. Use actual selected route and
manager revision, retire/drain before reconfiguration, and preserve the
original operation across native callbacks and resource release.
Never call the legacy renderer again on the already-pronounced
payload. A successful invoke does not imply Accepted or Started.
logical_start_mark maps only an exact operation identity supplied by
the native owner; the native callback's handle/stream and port must
also be independently established. W3 validates real document anchors,
revision, coverage and continuation. Do not infer a start from terminal
completion. Preserve exact terminal receipt on Busy. Unknown effect
does not permit retry. Native-ready path currently rejects ByJaws,
multipart capitals, internal transformed mark mappings and missing
actual marked capability. The scratch reservation is a provisional
logical bound within the existing ledger, not native memory proof.
Test actual providers and measure preparation contention and acoustic
latency independently; preserve historical parity and protected canaries.

Cue/Tactile discovery has independent fixed selection and expiring
probe state. PresentUnqualified is not usability, delivery, release
or W1 eligibility. Existing legacy SoundOutput cannot certify exact
scoped stop/release from play_file's boolean. No live cue or tactile
transport is supplied. Coordinate actual lifecycle and C6 separate
approved owner with D0; optional cues cannot replace essential
feedback, and mute must not be bypassed. No new platform driver or
global audio changes.

LAB-P02: W2 comment https://github.com/AllAloud/allaloud/issues/2#issuecomment-7450395146
records the exact correlation rule and next common-native test.
W1-WINDOWS, W1-LINUX and W1-MAC should consume these seams only after
D0's reconciled common pin. No active interception.

## Follow-up: detached preparation and original scoped stop

1738a5c3 and preceding W2 descendants: prefer
TtsManager::prepare_fenced_speech/prepare_fenced_page_unit followed
by single-use job.run() on the existing CPU worker. No manager borrow
during conversion; no second queue. A class permit occupies existing
entry and byte accounting until actual worker release. Critical and
interactive preparation can run while ordinary rendering is stalled,
subject to the same global and class reserves. Drop on obsolete job;
Busy never authorizes a new native effect or refreshed origin. Use
actual route/manager identity, original source lifetime, no text copies
or queued detached jobs outside the ledger. Keep reducer progress
receipt on contention; page fixture borrow is not W3 pin integration.

For cancellation, after establishing the exact owned native handle,
call TtsManager::cancel_fenced_speech with the original route and
NativeDispatch. It checks exact invoked manager/tag and independent
request without ledger acquisition; one stop attempt only. Do not
reconfigure old engine until actual terminal release; no generic
global sound cancellation, no repeated unknown effect, no inferred
release/silence. All three W1 owners must independently qualify scoped
stop, callbacks and selected device health. Continue LAB-P02 original
receipt vs positive same-action pair (issue #2). Coordinate actual
W3 window transfer binding via issue #3. No production activation.

## Follow-up: actual W3 transfer fence proposal

W2 8c1962ce adds exact ReadingRevocation and runtime-private original
document fence. W3 94a31455 has the required actual charged
DocumentReadingBinding. Common source patch w3-reading-binding-common.patch
is submitted for D0 review; apply only after common W2/W3 reconciliation
and compile/test exact source. Attach before first reading commitment.
Use original root/scope/generation/document epoch, not current snapshot.
Drive bound.revoked() within the existing supervisor's exact session
lifetime. Preserve Busy; old terminal only cancels its own reading.
Resident is a borrowed original pin, Demand requests original refetch,
Unknown is not end. Native callbacks still need actual exact identity.
Current VirtualCursor owns its buffer; D0/W3 must reconcile zero-copy
pinned cursor ownership with the existing reducer before enabling
live W3 progression. No invented cursor, clone or output permission.
No active interception or production activation.

## Follow-up: retained native progress and optional owner drain

744314c5: after actual invoked handle identity and native observation,
use NativeDispatch::retain_progress. Keep the exact receipt on Busy.
For bound reading mark, acknowledge_page performs the actual final
cursor commitment; do not call raw callback(Mark) first. Terminal
acknowledge cannot overtake retained progress. Preserve subsequent
actual events in the existing bounded native owner; no unbounded
queue or overwrite. An unconsumed dropped receipt fails closed.
Pause/resume_fenced_speech target exact original invoked manager/route
and hold one pending request until actual Paused/Resumed observation.
No inference from native method return, no retry on uncertain effect.
The platform owner independently qualifies actual callback source,
handle, ordering and control capability. Legacy fixture APIs are not
native authorization. Exact stop and terminal release remain separate.

AuxiliaryOwner is a lifecycle-only token for selected Cue/Tactile.
Owner registration requires actual existing supervisor and scoped
provider ownership; never infer permission, delivery or readiness
from discovery or a token. Selection replacement/disable requests
old owner cancellation, waits actual drain; release is explicit and
independent of the speech ledger. Lost token blocks replacement.
No new transport, driver, payload budget, global audio stop or C6
delivery. Native scope/device qualification and session shutdown
supervision still required. No production interception activation.

## Common W3 window reading and isolated native notification fixture

8bb66231 + ff21bca7 on openspec/implement-window-reading-output descend
from approved f31285d8. Use BoundDocumentReading::initial_cursor_for_unit
with original starting line and fixed Line/Paragraph/Sentence mode;
existing cache pin owns VirtualCursor<ResidentDocumentBuffer>. Use
prepare_next_line (next logical unit in fixed mode), exact Demand
request_refetch, Unknown wait/resnapshot; at_verified_end only exact
ClosedEndReceipt after committed progress and terminal drain.
NativeProgressReceipt::acknowledge_window_line reduces the actual
retained start mark at the original final cursor boundary, swapping
only the exact resident Arc. Busy retains receipt; transfer watcher
revoked() independently retires original session. Do not use raw
submit_reading for a W3-bound session. Existing host navigation must
coordinate cancellation and shared cursor ownership; no active live
route adopted. No arbitrary in-line start or oversized-unit support.

4081fedb exposes events::notification_output::IsolatedNotificationReduction
for W1 native LAB-P02 fixture. Create one fresh isolated reducer and
use its sink for actual C1 registration, CommandAdmission and original
OutputPort. Obtain begin_observation BEFORE native acquisition; retain
tickets with the real registration-local identity, bounded by native
owner. Send actual LiveEnvelope through existing send_live; only
existing positive foreground attestation may pair both. Sole reducer
next() -> metadata() -> bind(canonical_ticket, paired_ticket) ->
presentation.prepare(port, manager, route, stage_limit) -> job.run().
Use exact tagged native invoke/progress/terminal API, keep receipts on
Busy; drop original presentation after publication. No raw receipt
construction, same-numbered foreign lane rejected. Two independent
equal-text reports retain two output identities; paired reports only
one with both original metadata. Actual existing TTS manager used,
no implicit interruption from text or priority. Explicit fixture
scope: raw notification text through existing pronunciation, not
complete production notification rules, state-only region effects,
or history. D0 review and actual W1 native qualification required.
No global dedup removal, main merge or interception activation.

## Native-ready notification history and exact routing

357069ca: isolated NotificationPresentation::prepare_history_eligible
requires explicit ordinary presentation eligibility plus port user
opt-in; normal prepare excludes history. Generation sampled before
render; clear/disable/enable cannot renew. History records only at
final native-ready invocation, then genuine tagged observations
update the exact entry; no history from cancelled-before-invocation.
Windows LAB-P02 controlled C1/TtsManager regression verifies three
distinct completed history entries for two independent identical
reports and one attested pair. Native owner still needs actual
registration/callback/acoustic evidence and D0-approved pin.

06dd110d: acknowledge_window_line rejects misrouted foreign reader,
session, transfer, cursor and wrong pending tag without consuming the
valid original mark. Actual original retirement still consumes stale
progress; Busy retains receipt. Do not use a routing error as terminal
evidence or mutate another cursor. Existing W3 same-transfer structural
identity exposed only crate-privately. No activation.

## Resident logical offset start

aad7589b adds initial_cursor_at_resident_offset for trusted reducer's
original global logical UTF-8 offset in an exact resident W3 line.
Validated source range and scalar boundary; same inherited containing
sentence selector, same native progress reducer, same pin. No native
anchor conversion or guessing missing previous-window context; Partial
when that context is required. Existing initial_cursor_for_unit remains
line-based. Actual combined test starts inside a sentence, compares
remaining units to inherited renderer, and rejects invalid UTF-8
offset. Host must establish original coordinate and resolve native
anchor/coverage before using this seam. No production activation.

## Native invocation and original transfer retirement

25e498a1: payload handover does not certify native invocation.
For native-ready dispatch not invoked, use actual unused payload
release with NativeTerminal::Cancelled. Do not acknowledge
Completed/Failed/Unknown before the original invocation fence;
InvalidOrder is not retirement acknowledgement. Genuine terminal
after actual invocation still requires exact native resource release
and retained progress reduction. Existing combined test additionally
qualifies transfer cancellation during preparation, before native
invocation and at final progress; no false speech or cursor advance.
No change to legacy fixture semantics or production activation.

## Retained bind and exact operation identity

2057637a: prefer receipt.pending_bind(canonical, paired).try_bind()
for isolated notification fixture. Busy returns the original
PendingNotificationBinding, with actual charged item and both
original captures intact. Retry it, never take a new observation
or dequeue another item. Ready gives original presentation;
terminal errors are explicit refusal. Legacy bind remains
compatible but is not a nonblocking retained-bind path. D0 approval
of a new Windows pin required; original approved 84f38197 unchanged.

NativeOperationIdentity (full original tag and manager revision)
is supplied at the existing TtsManager final invocation/control
boundary to TtsEngine::speak_tagged/control_tagged, even if no mark.
Native owner binds exact actual synth/utterance/stream, invokes
on its actual owner thread, reports actual ordered callbacks and
releases exact backing resources independently. macOS must move
the final manager invocation to the actual main-thread owner,
not merely an async GCD queue submission; no synthetic empty mark,
latest-tag inference or global stop. Platform-specific tagged
overrides and qualification required: compatibility defaults
delegate inherited methods but do NOT qualify actual native scope
or callback/terminal evidence. Existing NativeDispatch, retained
progress/terminal receipts, selected health and budget unchanged.
No new production route or activation.

## Conservative whole-unit continuation

78fe0849 and successor: existing BoundDocumentReading preparation
selects a certified partition only for a complete admitted resident
line/paragraph larger than the stage allowance, supported ASCII
lexical subset with no active custom dictionary or ByJaws.
Same original pin/settings/session through every fragment. Retained
native start mark acknowledges fragment start, not cursor advance.
Route actual ReleasedNativeDispatch::acknowledge_window_completion
to original bound reader/session/transaction/cursor for every bound
window terminal. Ordinary units retain existing start-mark semantics.
Fragmented unit checkpoint advances only on genuine Completed +
actual release, final cursor moves only at last completion fence.
Busy retains receipt. Do not acknowledge raw Completed for fragmented
units, infer progress from submission, reacquire on eviction, or
repeat partial speech. Exact original retirement cancels remaining
unit; no cursor advance even at final terminal race. Existing
memory/entry bounds unchanged. This is a restricted resident
qualification, not general oversized source/native acoustic proof.
W3 complete-unit coverage/refetch and D0 joint review required before
nonresident rich/oversized adoption. No transport-piece speech.

## Multilingual resident whole-unit continuation and Mac common pin

D0 common c0a33a0f had obsolete epoch watcher compile error. Use
D0-approved corrected 86d57c5e885696a9cd39c06eb708e24a00fbac65,
not an independent platform repin. W2 successor 8d03a493 adds bounded
resident Unicode/punctuation/dictionary (no whitespace-bearing active
patterns) and inherited three-slice sentence continuation. Before
first fragment commits, the original detached worker preflights all
pieces within existing charge; no source-wide copy, no partial first
publication on late expansion refusal. The native owner need not
infer whether unit is fragmented: all bound window terminal events
use acknowledge_window_completion with exact reader/session/
transaction/cursor, retained on Busy. Ordinary units retain start
mark cursor behavior; fragmented units advance only on final actual
completion plus release. Actual selected AVSpeech owner must invoke
and control on native main thread after original fences; preserve
actual stream identity, delegate ordering, backing and receipt
ownership, scoped interruption, no global stop or synthetic completion.
No physical/acoustic claim or native adoption of this successor
until D0 review. Nonresident closure/rewind seam requires W3
coordination; no per-piece transport speech. Cross-space dictionary,
long indivisible/no-separator/empty pieces, general nonresident
grammar and native acoustic continuity remain unsupported.

## Phrase dictionaries and silent source within one logical unit

b4cda9e1 admits a conservative subset of ASCII multiword dictionary
patterns using certified literal separators; no cuts that could
consume a phrase, no new matching rules. 3660f4cd includes silent
source within neighboring genuine fragment terminal checkpoints.
Actual native owner receives only audible utterances, still one
exact operation/mark/release at a time. All bound terminals continue
through acknowledge_window_completion; no synthetic terminal for
deleted/silent text. The final actual audible completion includes
the silent suffix before whole-unit cursor commitment. Entirely
silent unit refuses Partial (no fabricated progress). Original
preflight, retained Busy and cancellation fences preserved.
Cross-space Unicode or edge-whitespace patterns, nonresident
closure/rewind integration, unbounded indivisible lexical runs and
actual native backing/physical qualification remain separate gates.

## Native backing and staged nonresident reading

fb5237a7: before native backing construction, the actual selected
TtsManager owner calls reserve_fenced_native_backing(port, original
route, &dispatch, measured_supported_bytes). Retain returned exact
NativeBackingReservation with original handle/buffers; identity()
contains full original tag and manager revision. Busy allocates
nothing. Release only after actual supported backing drain using
release_after_drain(exact_identity); Busy retains token. Terminal
Busy until shared payload AND backing drain. No Drop-as-release,
global idle, timeout or synthetic terminal proof; abandoned token
fails closed. No numeric production allowance or opaque OS bound.
W1-MAC must measure actual operation capacity and separately
qualify route-lifetime owner, main-thread selected manager,
partial construction/delayed deallocation, tagged stop/release.

0078d44e: compile-checked isolated BoundDocumentReading::
open_plain_line for one exact closed oversized plain Line, with
PlainReadingOpen and BoundPlainUnitReading::advance. Existing W3
Demand/Unknown and two-pass exact reader; same charged worker,
certified literal separator context, retained native-ready
publication on Busy, one native operation at a time. Actual
native Start/Mark receipt, exact ReleasedNativeDispatch::
acknowledge_plain_completion required for source checkpoint;
last genuine terminal yields exact PlainUnitExtent. Not a
global semantic cursor or document end; no automatic host
navigation or production route. End-to-end fixture not executed,
do not pin as qualified. Actual cursor mapping, W3 complete
recovery successor reconciliation and native acceptance required.

## Native-ready distinction and qualified plain-line continuation

322e7140 distinguishes a withdrawn native-ready payload from a
committed manager invocation whose effect may be uncertain. Only the
latter increments attempted and allows Unknown terminal evidence.
A committed manager invocation does not assert that the underlying OS
call was made. Controlled partial construction, delayed explicit
backing ownership, route retirement, wrong manager, repeated release,
replacement and late original terminal tests passed. The real platform
adapter still owns the acquisition, evidence and drain obligation.

581a91ba qualifies the original W3 plain-line reader, not a synthetic
replacement document: admitted transfer and original C1 commitment,
certified complete bounded preflight, one rewind, recovery in both
passes, native-ready fragments, genuine controlled tagged progress
and terminal receipts. FencedPlainRefetch exclusively borrows the
original reader/port/transaction/builder. Exact Demand only; frozen
observation and reply length; one acquisition; retain on Busy;
install once; abandon exact unfinished request on Drop. Writer
contention and retirement are exercised. Unknown is never repaired
by fabricated text. Final extent remains field-local; W3 global
semantic mapping and common successor reconciliation remain required.

## Practical presentation and preview scope

The existing number-word grammar now writes directly into the bounded
text stage. Fixed u64 cardinal/ordinal grammar is retained; repeated
digits and dashed groups no longer create a source-sized expanded
word vector. Bounded and ordinary legacy renderer comparisons cover
all five numeric modes. SpeechForm::Running, Symbols, Character and
Phonetic explicitly select existing pronunciation behavior; character
and phonetic pitch use the existing capitals rule. The detached
preparation retains original authority and manager generation.
Non-running forms are unmarked and do not implicitly opt into history.
Voice replacement invalidates original detached preparation.
Marked multi-run capitals and automatic language selection from
original document spans still require further integration.

The dedicated plain-line qualification additionally uses number words
and controlled charged adapter-owned backing. Both completed and
cancelled terminal receipts remain Busy until the delayed backing is
actually dropped and the exact native identity is released. No physical
synthesis, acoustic silence, or opaque OS allocation guarantee follows
from this fixture. Actual Mac and Windows supported string/stream/
handle capacity and terminal/drain evidence remain owner obligations.
W1-MAC must distinguish partial construction after manager invocation
from withdrawal before it. W1-WINDOWS must retain exact existing
native stream/notification causal identity; no unapproved LAB repin.

D0 807b319a prioritizes ordinary paragraphs and browser reading for the
developer preview; arbitrary oversized indivisible runs, unsupported
rich nesting and unqualified providers stay bounded/deferred.
Representative competitor documentation (NVDA user guide, JAWS reading
and dictionary help, Apple VoiceOver pronunciation and speech settings)
establishes expected punctuation, dictionary, capital and reading-unit
controls, not an empirical native parity result. No preview activation
or common/main merge is authorized by these portable qualifications.

## Third common original-tag and terminal-anchor handoff

Use D0 isolated common 5979e6d7 and reviewed W2 successors, not older
native branches wholesale. e7f4755b OutputPort::original_tag_pending
observes only exact tag inventory; Busy retains, no global counts or
forced native retirement. W1-HOST reconciles withdrawn original tag
only after exact retired session. Native backing must still genuinely
drain and original terminal must be acknowledged.

30cdc9f6 terminal mapping uses the existing W3 pinned original
coordinate at the genuine Completed+mark boundary. Ordinary resident
start mark moves the existing cursor, terminal observes it; fragmented
resident final completion moves it and maps it at the same fence.
completed_window_anchor returns exact latest tagged observation under
still-current original authority. No arbitrary offset, fresh query or
native action authority. Plain completed_global_unit maps W3 exact
original extent only at final terminal.

faf7f24b sequential plain producer retains original profile, monotonic
mark and exact next-line checkpoint. Stage-fit lines render whole in
one utterance. completed_plain_unit after the per-unit borrow drops
returns last exact tagged mapped extent. at_verified_plain_end
requires independent original W3 end receipt plus sequential progress.
No input-derived cursor movement. Original builder/reader ownership
must be composed by W1-HOST in its existing host/reducer; do not make a
self-referential object, second cursor, scheduler or output manager.

841ec324 optional reserve_refetch_reusing_fragment uses existing W3
retained raw owner; reuses_original_fragment means no native call,
no new destination or length acknowledgement; finish/install same
frozen original reply. Exact W3 descriptor/serial/digest validation,
retained Busy and cache eviction, no parallel worker; drops raw before
native speech, rewind, incompatible source or retirement. The actual
native owner must independently maintain original provider permission/
revision and stop, not infer them from portable fixture or reuse.
Physical AVSpeech/SAPI/OneCore/other backing drainage, native latency,
and Mac main-thread scoped owner placement remain platform gates.
No activation or product acceptance.

## Owned original unit and refetch service boundary (supersedes borrowed path)

19e36d980fdb21a4cea644b49baea8d593635b57 is the narrow four-file
W2 delta from 5afea688. BoundPlainUnitReading owns the exact original
W3 reader; PlainReadingOpen and FencedPlainRefetch no longer retain
host lifetimes. For each operation construct a short-lived
PlainReadingContext::new(&mut original_bound, &original_session,
&original_port, &original_transaction). Exact weak binding, session,
port, transaction and active unit mark are independently rechecked.
The context is not authority and is never retained across a poll.
The existing host must remain the sole semantic owner.

Keep the original DocumentPlainFieldBuilder in an Option slot.
Reserve recovery with BoundDocumentReading::reserve_plain_line_refetch
for closure Demand or the active units reserve_refetch /
reserve_refetch_reusing_fragment for interior Demand. Only successful
W3 reservation moves the same builder out of that slot. Poll the
same owned FencedPlainRefetch, not a renewed request. Native
destination is single-use; reported length and observation frozen.
For exact adjacent raw reuse skip native_destination and length
report; preserve original observation. Finish retains pending piece;
evict_resident_piece can release existing resident content on full
history without forgetting original metadata. Install returns the
same builder to the empty slot, and optionally retained raw credit to
the exact active unit. Post-install Busy retains ownership and never
reinstalls. Withdraw on retirement returns the same builder even after
authority retirement; unused withdrawal preserves original reading,
acquired withdrawal revokes original. Lost owned recovery fails
closed. No second query queue or extra cache. No self-reference,
held reducer, or native call under ledger.

For plain output, retain actual Started/Mark receipts with ordinary
acknowledge; do not route plain marks through the resident cursor
reducer. Route terminal to acknowledge_plain_completion with original
context and active unit, after actual native backing drain. Final
actual terminal alone yields exact PlainGlobalUnit; do not translate
it into a guessed ClosedCursorAnchor. Use completed_plain_unit with
the final original tag before the next publication clears the
last-completed observation. Sequential end also needs original
PublishedPlainEndReceipt. Busy retains receipts and ownership. Exact
original-tag inventory remains independent of native drainage.

D0 fifth ce3c240e qualified eight enabled jobs and was integrated
only into isolated W2 branch (93e58ebb). W1-HOST owns executable
attachment; review the narrow 19e36d98 delta and use D0-approved
common reference, not historical branch wholesale. W1-MAC confirmed
correct separate plain mark/terminal routing; its rich fixture
does not exercise the plain owner. Physical native evidence remains
separate. Windows f22616a8 exact47701014309 failed both architectures:
registered event masks correct, zero queued events/signals and
missing genuine START/END despite successful file PCM output and
completion/status. No inferred terminal or selected audible health.
The existing file route does not qualify physical output. Preserve
failure and require actual supported native event evidence; no
further mask/deadline changes without material hypothesis.

## Seventh common: native selected-output qualification runbook

D0 issue6 comment7466565058 freezes the accepted host API and stops
same-file/hosted endpoint experiments. Seventh common a34fd244
includes W1-HOST58ca5b17, accepted af9f555f text delta and 437d36a7
fixture delta. No mandatory adoption before exact combined CI green.

Windows prerequisite is concrete, not an inference: cc8e753e exact
47711067192 both native architectures fail before attachment,
active_render_endpoints=0, default 0x80070490, original SAPI output
0x8004503A. Neither actual dispatch nor active interruption ran.
The existing repository has no repository-visible self-hosted runner.
Do not rerun the unchanged hosted case or add devices, change system
defaults, purchase/provision infrastructure or use the founder Mac.

For operator-authorized native qualification only:

1. W1-WINDOWS supplies the exact reviewed platform-only successor
   against D0-approved common, source SHA, unchanged/reviewed lock and
   exact native architecture. No historical branch wholesale merge.
2. Use approved non-founder Windows x64 and ARM64 interactive sessions
   with a supported already-active default render endpoint, installed
   SAPI voice, original fixture application/provider and independent
   acoustic/stop observer. Read-only endpoint inventory, actual ISpAudio
   and token identity must pass without fallback. This is not yet
   independently established mapping between SAPI and Core Audio IDs.
3. Reproduce the existing windows-native-reading-executable.yml native
   toolchain and locked build on each native architecture, not cross
   emulation. At cc8e753e the toolchain file pins 1.99.0; use the final
   approved candidate toolchain pin. PowerShell commands below reproduce
   the existing workflow build and executable arguments, not provisioning:

       cargo "+<approved-native-toolchain>" build --locked -p okur --bin okur --features native-preview-qualification
       target/debug/okur.exe qualify-native-reading --render-endpoint
       target/debug/okur.exe qualify-native-reading --render-endpoint --interrupt-after-start

   Native targets x86_64-pc-windows-msvc and aarch64-pc-windows-msvc.
   Preserve existing 90s executable deadline and actual native owner
   gates. Capture separate completion and interruption exit status
   and full output, exact executable hash, architecture, source
   identity, actual endpoint and selected voice/stream evidence.
   Do not treat a killed or timed-out process as resource drain.
4. Completion requires real original stream START/END, original
   reducer command exactly once, native terminal and backing drain,
   original refetch/anchor/end proof, all charges balanced. Interruption
   requires observed active original stream before scoped stop, exact
   native cancellation/drain, zero completion or advanced anchor and
   balanced inventory. Independent physical/acoustic witness is a
   separate required receipt; status/PCM alone cannot establish it.
5. Retain the original health ticket and timestamped observation
   across Busy. Renew only on actual observation of same selected
   voice/route, never insert probe utterance during active operation.
   cc8e753e code does this for ordinary renewal. Native-loop negative
   health currently returns error before original Session service;
   explicit uncertain fault is not a successful stop or drain. Native
   owner should qualify negative health during actual active dispatch:
   revoke and use cooperative original shutdown where supported,
   otherwise preserve explicit uncertainty and failed retirement.
   No extension of 250ms lease or origin expiry; no inferred completion.
6. Existing Windows linked-rich fixture has no original plain builder.
   Its successful qualification would not establish native plain reading.
   Native plain attaches only actual W3 builder and W1-HOST stable API;
   intermediate terminal has no global coordinate, final exact terminal
   supplies original global unit, verified End separately.

Linux: source-only charged overlay 2d00fa85 is not compiled or run.
The existing d9f4da66 runner allowlist is not authorization for a new
overlay. Operator approval for exact proposed source/lock/command
and normal native supervisor is required, without changing allowlist
or alternative execution. Existing defac239 selected SSIP health
method needs one retained original ticket/sample across Busy like
Windows; the concrete witness must independently establish current
selected route and exact message/client/terminal plus actual backend
operation retirement before release. Local socket close, PCM quiet,
225 acceptance and configuration are insufficient. Do not imply
opaque daemon allocator bound. W1-LINUX owns this integration.

macOS: normal authorized Apple Silicon SDK compilation and execution
of exact approved platform-only candidate, independent modeled input
witness and selected AVSpeech native route/terminal/drain needed.
Earlier denied publication operation remains denied until authorized
through normal channel. No founder Mac development or bypass.

All three platform gates remain separate. No product activation,
main merge, public release, budget change or oracle relaxation.
