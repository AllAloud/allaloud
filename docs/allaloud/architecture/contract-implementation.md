# Normative implementation blueprint, revision 2

This is specification and pseudocode only, not production Rust. Public Rust names below are the agreed initial shape; implementation may adapt an internal name only with a compatibility review. Do not create parallel engines, a second event runtime or a global provider interface requiring unsupported methods. `contracts.md` supplies the privacy, lifetime and evidence rules; this document fixes admission, sequencing and migration ambiguities.

## 1. Versioned value types and module placement

Add small value types in okur-core (proposed module `semantic_contract`), no native dependencies, existing replay wire format unchanged. A separate envelope in okur-runtime carries live metadata; portable event payload stays AccessibilityEvent during migration. Names below normative for logical fields, not ABI or serialized memory layout.

```rust
// Pseudocode: typed integers with private constructors, checked generation increment.
struct Scope {
    session: SessionId,
    provider: ProviderInstanceId,
    process: ProcessIncarnation,
    window: WindowIncarnation,
    root: RootIncarnation,
    document: DocumentGeneration,
    focus: FocusGeneration,
}
struct ObjectRef { scope: ObjectScope, token: ObjectToken }
struct RevisionRef { object: ObjectRef, revision: Revision }
enum ScopeMatch { Session, Provider, Window, Document, Focus, ObjectRevision }
struct RequestMeta {
    id: RequestId, target: RequestTarget, required_match: ScopeMatch,
    deadline: MonoInstant, budget: Budget, cancellation: CancellationToken,
}
struct Budget { max_items: u32, max_bytes: u32, max_depth: u16 }
enum Fact<T> { Known(T), Absent, Unknown, Unsupported, Denied, Protected, Unavailable }
enum Admission { Accepted(Sequence), Coalesced(Sequence), Shed(ShedReason), Stale, FullFault, Closed }
enum ActionOutcome { Rejected(ErrorCode), CancelledBeforeDispatch,
    Dispatched(NativeReceipt), Observed(EffectEvidence), OutcomeUnknown(ErrorCode) }
struct LiveEnvelope {
    schema: Version, scope: Scope, matching: ScopeMatch,
    source_seq: SourceSequence, observed_at: MonoInstant,
    enqueued_at: MonoInstant, causal: Option<CausalId>,
    target: Option<ObjectRef>, sensitivity: Sensitivity,
    event: AccessibilityEvent,
}
enum OffsetUnit { Utf16, UnicodeScalar, Utf8Byte }
enum RangeCoordinate { Numeric { unit: OffsetUnit, start: u64, end: u64 },
    NativeToken(ProviderRangeToken) }
struct TextRange { revision: RevisionRef, coordinate: RangeCoordinate }
enum Selection { None, Range { start: Offset, end: Offset,
    direction: Fact<SelectionDirection> }, Unavailable }
```

ObjectScope includes session, provider instance, process, window, root and object generation, not focus. Stable semantic anchor can survive revision changes within a root; an action includes required focus/document revision as appropriate. Do not make every object expire on focus change; do not reuse a stale focus-bound action because an object still exists. Scope counters are monotonic within a session; overflow is terminal fault, never wrap to a valid previous token. PID, HWND, AX pointer, UIA runtime ID and text alone are not process incarnations. A native owner may conservatively issue a fresh token when equivalence cannot be established, with explicit invalidation. At most 8192 live native tokens per provider initially, evict unpinned least-recently-used handles on the owner thread. Eviction invalidates token, never silently remaps it.

No timestamp global ordering. At observation, increment per-source sequence; reducer rejects retired producer incarnation and non-monotonic sequence except explicitly marked coalesced gap. A native lifecycle notification advances relevant epoch before expensive capture; do not allow a background app update to advance active focus/document. System wake/session restart retires session. Provider capability cache keyed by provider instance, app identity/version and capability, invalidated on permission, reconnect or provider change. A provider-specific unknown is not false.

## 2. Hook admission: linearization and ownership

Existing source shows `host::take_for_key` waits up to 150 ms and `busy_key_action` can Consume unexecuted reader chords. Existing test `a_busy_engine_keeps_the_okur_keys_from_the_application` intentionally encodes this legacy behavior. Keep it for the old policy path; introduce new policy tests and explicitly migrate the old expectation, never silently weaken it. Mac keyboard.rs has sync_channel(8) and accepted explicit command may later be dropped after epoch change; preserve its nonblocking pattern but move acceptance to shared admission. Native tap remains owner of pairs.

The runtime hook callback must not acquire the engine mutex, perform provider calls, format speech, wait on channel, or execute application effects. It reads a bounded immutable eligibility snapshot published by reducer/native context, and uses a fixed-size per-native-key ownership ledger. Lease includes session epoch, input/focus/document generation, native foreground and editable/IME/protected classification, binding/profile revision, expiry monotonic instant, modality health and reader mode. Unknown, stale or ambiguous native foreground/editability => ordinary keys pass. A native context check may use a proven local constant-time OS state read (not AX/UIA/COM/provider RPC); if no safe read, disable interception of unmodified quick keys during transitions. Explicit reader chords still require active lease and valid profile. Do not use a recent accessibility notification as the sole proof that a browser edit is not focused.

Admission protocol:
1. Native callback first handles emergency escape/control and existing owned down/up/repeat ledger; normal policy is applied to new downs only. Emergency control independent of queue and engine; reserved emergency gesture not configurable by app profiles.
2. Evaluate a pure shared binding resolver against immutable lease. System/reserved OS gesture, IME/dead keys, ordinary typing, passive observation and uncertain context => Pass. Native reader modifier may be accepted as a *local ownership action* (no queued semantic command) only while armed, pairing guaranteed, bounded chord state. Other reader-owned keys are never swallowed merely because engine busy.
3. For a semantic command, reserve bounded slot and byte budget without waiting. If capacity unavailable or ledger cannot store pair, Pass and record overload counter. Reservation is invisible to reducer until commit. No side effects before commit.
4. Immediately before commit recheck atomic health/epoch/lease, commit the command and ledger as one native-owner decision. The callback's suppression decision and published command share one linearization point: commit sets native disposition Consume; do not re-check health afterwards and return Pass for the same committed key. If invalidation wins before commit, abort reservation and Pass. If invalidation wins after commit, suppress this accepted down, discard stale command before native effects and drain owned pair. Never allow the app and reader to both execute same key by publishing then returning Pass.
5. Consumer sees only committed slots, checks scope again before semantic work and native dispatch. Every accepted command reaches exactly one terminal status (Completed, CancelledStale, CancelledStop, Failed, OutcomeUnknown); canceled accepted chord may receive a short non-stale status only when output healthy, no raw reinjection. Unaccepted normal keys never become reader commands.
6. Repeat policy is explicit per command. Pass-down passes repeat and up; owned-down retains repeat/up ownership even if mode changes. Owned repeat can enqueue a fresh command only if allowed and capacity; otherwise skip repeat action (count). Track left/right modifiers separately and device where platform identifies it. Do not manufacture releases for another app or reader. OS secure transition or revoked tap may prevent paired release: clear only at observed new input epoch, record pairing loss and disarm; physical tests required. Emergency disarms new downs, drains owned pairs while native hook is valid for at most 250ms or explicit OS teardown; remaining pairing uncertainty is degraded/blocked, not success.
7. Bypass changes epoch, rejects new admissions, cancels queues; native unhook owner and out-of-process stop available. No engine mutex needed for external stop. Emergency bypass cannot guarantee recovery from an OS-wide hang; qualification tests intentionally hang only reader components.

Command lane initially fixed 64 entries / 64KiB (including reservations), independent from existing EventSink capacity 256 / 4MiB. This is not a second event reducer: reducer selects command and observation lanes with fairness (at most 8 commands then poll observation, lifecycle and stop always first). Atomic producer reservation may be implemented with bounded ring or existing channel permit; no unbounded task spawn. Overflow on command offer before reservation => pass, critical event overflow => fault and resync. Explicit cancel path for all outstanding reservations on session end. Raw physical events not exported to diagnostics.

## 3. Runtime reducer and native query protocol

Preserve EventSink::bounded, DocumentEpoch, Registry/WorkerWatch and existing worker supervision. Add typed send_live and legacy bool wrapper (legacy bool behavior remains for standalone/replay only; native input admission must not depend on it). Add byte accounting on admission and release on consume/drop; enforce max payload before allocating large snapshot. Reserve stop/control outside all lanes. Event envelope class table:

| Class | Admission and reduction |
|---|---|
| session/process/window/root/focus lifecycle | critical ordered within source; invalidate scope before other work; no silent drop |
| command terminal / native action result | critical, dedup by unique request ID only; retain outcome unknown |
| focused text/selection/property | latest wins only when same target, revision and fact type with no intervening command; count superseded |
| background document delta | revision checked; bounded merge or resync marker, never replace foreground |
| notification/live alert | preserve independent notifications; correlate only same confirmed semantic transition, bounded correlation index |
| mouse motion / redundant polling | replaceable; shed with counter |

Queries use an owner-thread registry and bounded queue per provider (16 outstanding requests, max two independent lanes only if native thread model allows; UIA MTA ownership, other COM apartment requirements or AX owner affinity may require one). Queue deadline (initial P0 focus/action 75ms, text 150ms, document first usable 800ms) is logical, not a claim of OS interruption. Deadline expiration cancels before dispatch; in-flight query becomes retired and result dropped. Permit stays charged until native call returns or isolated helper exits; cannot reclaim a stuck thread and spawn another indefinitely. Stalled lane -> disarm relevant input, report health, quarantine. One replacement worker per provider incarnation if native API safe, then terminate/restart isolated helper or reader. No arbitrary thread kill. Stop independent of query queue. Partial pages carry same root+revision, next token, explicit completeness; unknown count remains unknown. On delta base mismatch request bounded resnapshot; retain old complete buffer only as read-only stale evidence, do not act through it.

Native Action port is additive beside ApplicationActions: existing bool return retains existing dispatch semantics, not effect. Legacy implementations may expose DispatchUnknown capability and cannot claim observed result. New typed action path returns receipt and separate native observation. Validation on broker's owning thread just before dispatch, consent token bound to current app/action/content hash of *nonprotected synthetic/consented content*, expiry and user decision; protected content not hashed/exported. Non-idempotent action never retries. Observation correlates actual state transition or target-specific postcondition; unrelated events are not evidence of success. Timed out in-flight action reports OutcomeUnknown and late receipt only updates diagnostic history, not active focus; user can request fresh state. Existing native provider-specific action methods for Excel etc. stay supported, no cross-platform emulation.

## 4. Text/document and output

Offsets half-open, revision scoped; opaque native ranges cannot be numerically converted without provider operation. Unicode policy: UAX #29 grapheme/word segmentation with version-pinned data, do not confuse word movement exposed by provider with language-neutral segmentation. Preserve explicit provider visual line, unknown selection direction. Test text A😀é אב: UTF16 boundaries [0,1,3,4,5,6,7,8]; emoji range [1,3], grapheme e+combining [3,5]; reject interior surrogate 2, distinguish valid scalar offset 4 but not grapheme boundary; no normalization that changes native offsets. For large editable documents, provider window includes base position and bounded continuation; never pretend window is full text. Shared cursor references semantic anchor+revision, separate native focus/review/browse/text anchors. No full document rebuild on each unrelated update.

Speech policy retains Announcement, SpeechFormatter, TtsEngine and SpeechThread. Add output envelope {session, output_epoch, utterance_id, source_scope, priority, voice_id, settings_revision, segments, marks}. Stop increments epoch before enqueue; late callback discarded. Priorities: emergency (independent control), explicit user interrupt, urgent alert (configured), focused feedback, continuous read, background; no starvation of intentional user commands. Every queued segment has immutable profile snapshot. Speech modes off/on/on-demand distinguish deliberate silent mode from failed synth. Silence command never depends on provider; if user explicitly chose mute and healthy Braille, no forced speech. If no usable output according to selected profile, no active interception. Legacy TtsEngine marks with follows_marks=false mean submitted, not audible or reliable cursor advancement. Native backend callbacks tagged with native utterance/session ID, separately report submitted/native started/native idle/acoustic observed. Existing Mac AVSpeech main-thread-local objects remain; cancellation can stop queued dispatch but not already executing Apple calls. Rust pilot remains opt-in until actual acoustic/recovery equivalence. Native voice catalog asynchronous and exact IDs, offline fallback latch retained, no automatic cloud or unconsented provider installation; preserve the owner-approved portable beta natural-first provisioning with pinned integrity, explicit installation/elevation consent and conventional fallback. Voice/device permission and route change must not change global user audio settings.

Braille port: add optional narrow transport start/offer_frame/release and input callback, with provider+device incarnation, frame revision, cell count and routing key. Shared translator returns cells and reversible source map (non-routable generated labels explicit). Current acknowledged frame + current target revision required for routing; disconnect invalidates frame and pending composition; release with bounded deadline, no forced take-over. Initial latest-frame capacity one pending plus one in-flight; actual device acknowledgement distinct from human tactile evidence. Do not select translation library/driver before feasibility/license review.

## 5. Migration and test seams

| Phase | Existing code seam | Add / preserve | Gate |
|---|---|---|---|
| C0 | okur-core event.rs/aom.rs/actions.rs; okur-runtime events.rs | typed metadata and compatibility adapter; no replay schema change | golden legacy serialization and roundtrip; identical inherited exact-match denominator |
| C1 | okur-runtime host.rs/hook.rs/watchdog.rs | pure resolver+lease, reservation lane, independent control; keep legacy path for replay until parity | deterministic race fixture (stop before/after commit), cap and byte tests, all ordinary keys pass on overload |
| C2 | Windows hook/windows.rs, actions.rs, events/windows.rs | native ledger and scopes; preserve chrome fix, atomic event and console guards | both native archs, ordinary keys, actual actions, no duplicate or stuck pairs |
| C3 | Mac keyboard.rs/tap_policy.rs/events.rs/xa11y-macos reader.rs | map existing native queue and epochs into shared admission, retain owner threads and secure checks | native fixture plus physical TCC/IME/VoiceOver; don't duplicate command engine |
| C4 | okur-linux events.rs/keyboard.rs | capability-gated migration; retain X11 behavior; no Wayland assumption | AT-SPI/X11 replay/native; compositor-specific unknown remains |
| C5 | engine/page.rs, editing.rs, speech/thread.rs, synthesizer.rs | staged revisions and output epochs, typed postconditions; preserve parity | text/virtual buffer and actual acoustic tests |
| C6 | optional new Braille port, UI/extension broker | separate transport and bounded scoped recipes | no dependency on optional modality to start, actual device/security acceptance |

Single contract owner reviews type signatures, compatibility shims, enum exhaustiveness and test data. Production default changes only after same-SHA qualification. Legacy branch/portable package remains fallback. Every phase independently reversible; keep old adapters behind explicit feature/config gates until regression evidence accepted; never run two active hooks simultaneously.

## Platform documentation constraints
A committed native callback decision is the internal linearization point, not an OS acknowledgement that a key was suppressed. OS timeout/revocation can still cause uncertain delivery. On detected timeout, loss of hook/tap or permission transition, disarm, retire leases and cancel unstarted commands; report pairing uncertainty, never synthesize foreign releases. Do not dispatch sensitive actions on uncertain context. Windows documentation states hook callbacks precede asynchronous key state updates and recommends immediate offload to a dedicated hook thread; an overlong hook may be silently removed. Track event-side key state rather than treating GetAsyncKeyState as proof of the current transition. CallNextHookEx on unprocessed events and negative hook codes. UIA event subscriptions must respect documented COM MTA ownership; IA2/other providers retain their appropriate apartment rules. Mac event tap disable notifications require requalification, not blind re-enable; AX messaging timeout is not a transaction-level cancellation guarantee. Unicode default extended graphemes follow a pinned UAX #29 revision and verified dependency data; native word/visual line semantics remain capability-specific. GlobalShortcuts portal is a shortcut API, not a proof of general Wayland interception. See public-api-references.md.

## Normative boundary refinements

- Scope is hierarchical: session always present; provider/process/window/root/document/focus fields optional only for observations whose kind does not require that scope (e.g., startup health). ScopeMatch declares the minimum fields required; missing required fields => Unknown/Stale, not wildcard. RequestTarget is Session, Provider, Window, Root or Object; object-targeted effects require ObjectRef and matching revision when editing/routing. ObjectScope is session/provider/process/window/root plus generation; a missing document root is valid for a native non-document control, not a wildcard for document actions. MonoInstant is a local monotonic counter, not serialized wall-clock time; trace clock ID included.
- Fact::Absent means the provider successfully determined that the property has no value; Unknown means insufficient evidence; Unsupported means no exposed capability; Denied/Protected prohibit acquisition; Unavailable is transient failure. Known(false) and Known(empty) are valid distinct results. Default legacy adapter maps ambiguous false/None to Unknown where no evidence exists; does not alter historical replay output.
- Query completion is Complete {facts, revision}, Partial {facts, revision, continuation}, Error {code}. Continuation is opaque, scoped and budgeted; cancel/retire invalidates. Action completion is stage-tagged and unique per request; Dispatched receipt is intermediate, Observed or OutcomeUnknown terminal. Error codes in contracts.md; do not turn provider exceptions into success.
- Command offer logical API: try_offer(PhysicalKeyEvent, EligibilityLease) -> Pass(reason) | ConsumeLocal(pair_id) | ConsumeCommand(command_id, reservation_id, pair_id). PhysicalKeyEvent includes physical scan/code, optional device, left/right side, down/up/repeat, observed flags, layout ID, origin/injected classification, and monotonic sequence; raw text never sent to diagnostic export. Stable CommandId is existing Command semantic variant mapped to stable locale-independent string; versioned alias table preserves saved profiles. Resolver cannot call provider. One native owner controls ledger per input stream; fixed table allocation before hook install. Reserve unpublished slot, write immutable command and scope, compare-and-exchange current armed epoch against lease as commit decision, then publish ready with release ordering and record native pair. Failure before linearization discards permit and passes key. Stop after linearization cannot free producer-owned slot or make callback return Pass; consumer discards retired command. Permit released exactly once. OS suppression uncertainty remains separately observable and disarms; no guarantee of OS-level acknowledgement.
- Session health lease and focus eligibility are distinct. Initial health heartbeat ceiling 250ms (supervisor checks at least every 100ms); expiry disarms new input. Renew only on current required lane health, not merely process alive. Focus/editability lease invalidates on native context change and cannot be extended by stale provider data. For unmodified quick keys, require current native context evidence adequate to exclude chrome, editor, composition or protected focus; if provider cannot establish that safely, use explicit modifier command or passive mode and mark quick-key capability unqualified. No expensive polling from callback.
- Speech/Braille control is independent of optional output queues. If the user deliberately mutes speech and has no usable tactile modality, normal input passes; only reserved recovery/unmute/stop controls remain available if supported. On-demand speech with a healthy configured synthesizer is a usable modality. Native audio route/voice failure does not silently enable cloud or unapproved alternate device. Device session and output epoch retire on reconnect.
- The first implementation owner may choose efficient Rust storage (Arc/small immutable values, fixed ring/channel permit) without changing these semantics. All shared API changes require coordinator review; add no unnecessary crate, generic provider method or duplicated runtime.
