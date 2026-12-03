# Proposed Braille architecture — W0 design, owner review pending

This design refines introduce-braille-presentation-contract only. The C0 API at cea495c8 remains authoritative; no production types or dependencies are added. C1 lifecycle/admission, W2-OUTPUT and W3-TEXT own their shared ports. No second accessibility tree, reducer, command resolver, settings UI or native action broker.

## Pipeline and ownership

Existing reducer publishes bounded, immutable semantic snapshot with C0 scope, source identity, revision, explicit sensitivity and text window; W3 text/review provides grapheme boundaries, native coordinate unit, continuation and focus/review anchor. W2 output policy supplies modality selection, priority and protected invalidation; Braille policy creates semantic runs (text, labels, attributes, messages), not speech-string retranslation. Translator owner converts runs into dot masks and relation map. Viewport owner calculates pan, wrapping, cursor/status and selection overlays; independent per-display mailbox passes frames to native transport owner. Device input is normalized at that owner and submitted via W1-COMMAND admission; actual edit/action via C0 native broker with independently resolved scope. All workers use immutable values, never native accessibility handles. No device means no Braille worker required; speech continues. No mandatory network.

## Illustrative Rust vocabulary, not a new frozen port

Use accepted okur_core::semantic_contract::{Scope, ObjectRef, RevisionRef, TextRevisionRef, TextRange, RequestMeta, Fact, Sensitivity, MonoInstant, CapabilityState}. Names below are local proposals; use C0 checked typed nonzero IDs and conjunctive ScopeState::matches, not raw native handles. New device/frame IDs are independent namespaces, never recycled in connection. Scope and source references retained even for generated cells; do not derive a target from text.

```rust
// pseudocode; not a compilable or normative ABI
struct BrailleSource {
    scope: Scope,
    object: ObjectRef,
    object_revision: Option<RevisionRef>,
    text_revision: TextRevisionRef,
    range: TextRange, // original provider coordinate, half-open
}
enum CellOrigin {
    Text { source: BrailleSource, grapheme_span: Range<u32>,
           anchor: Option<TextRange> },
    GeneratedLabel, Status, Padding, Message, Unknown,
}
struct Translation {
    table: TableIdentity, // engine, version, include closure digest, mode
    dots: Vec<u8>,
    // indexes local to bounded translation run, never native offsets
    input_to_cells: Vec<Range<u32>>,
    cell_to_input: Vec<Range<u32>>,
    origins: Vec<CellOrigin>,
}
struct Frame {
    id: FrameId, session: SessionId, device: DeviceSessionId,
    scope: Scope, generation: PresentationGeneration,
    settings: SettingsRevision, table: TableIdentity,
    dimensions: Dimensions, viewport: Viewport,
    dots: Vec<u8>, cursor: Option<CursorOverlay>,
    selection: Vec<CellRange>, status: Vec<StatusRegion>,
    origins: Vec<CellOrigin>, sensitivity: Sensitivity, priority: Priority,
}
enum Evidence { Prepared, Submitted, TransportCompleted,
                DeviceAcknowledged, PhysicalObserved, Unknown }
struct DeviceCaps {
    dimensions: Dimensions, dot_count: DotCount,
    routing: Fact<RoutingLayout>, pan: Fact<KeyLayout>,
    perkins: Fact<KeyLayout>, navigation: Fact<KeyLayout>,
    touch: Fact<TouchLayout>, status: Fact<StatusLayout>,
    transport: TransportKind, ack: AckCapability,
    battery: Fact<BatteryState>, firmware: Fact<FirmwareId>,
}
enum DeviceEvent {
    Route { session: DeviceSessionId, frame: FrameId, physical: RouterIndex },
    Key { session: DeviceSessionId, chord: Chord, phase: KeyPhase },
    Ack { session: DeviceSessionId, frame: FrameId },
    Lost { session: DeviceSessionId },
}
trait TranslationPort { /* bounded forward/back requests, table validation,
                          immutable result or typed error; owner-controlled */ }
trait BrailleTransport { /* start, offer, bounded release and input events;
                           native completion distinct from acknowledgement */ }
```

Cell masks use bit 0=dot1 through bit7=dot8. Store semantic cursor/selection separately from physical overlays: six-dot devices cannot represent dot7/8; do not silently corrupt 8-dot computer text. Negotiate compatible table or explicit unsupported. Status cells occupy declared physical region and reduce content width; labels/status/padding cannot route to arbitrary edit target. Do not derive route position from display string, physical orientation or current caret. Max dimensions/cell product checked before allocation, report layout bounded and parsed without executing descriptor data. Multiline model reserved but not enabled in initial single-row support.

## Source mapping and safe routing

1. Capture original exact text and native range; retain unit and revision, no normalization. For UTF16 use C0 offset_to_byte and W3 boundaries; opaque token ranges require native owner operation or non-routable. Keep original byte/scalar/UTF16 conversion, grapheme cluster boundaries, bounded text-window base and translation input index unit distinct. C translator widechar width inspected; Rust position unit verified, not assumed.
2. Build input runs with explicit source-span relation; generated indicators/labels have none. Translator maps can be asymmetric or lossy. Preserve interval relation and explicit uncertainty, check index bounds and consistency on each result; do not invert one anchor vector as though it were bijective. If engine supplies only representative positions, derive conservative spans only where table/fixture evidence supports them; otherwise non-routable. Prefix indicator may map to following grapheme only if verified. Expansion cells share grapheme start; contraction spans many graphemes. A unique, documented first-grapheme boundary may route on explicit qualified policy (not guessed from incomplete map); otherwise reject or offer expanded uncontracted view. No arbitrary middle-of-contraction caret; no route to combining mark or surrogate interior.
3. Translate logical run context (bounded paragraph/window with sufficient lookaround, no contraction across unqualified split). Preserve bidi source order, use explicit tested cell reading order and physical orientation mapping, never reverse based solely on RTL flag. Viewport slice maps local index -> global cell -> run relation -> original range. Wrap without losing cells; allow partial long words, no split causing new translation semantics. Pan changes presentation generation even if source unchanged. Caret tracking brings anchored cell into viewport unless independent review mode. Selection overlays cover cells whose spans intersect selection, mark partial contraction as approximate; no edit inferred.
4. Input event must carry verified device-session and exact frame binding. Validate current acknowledgement, newest generation, current settings/table, current scope and supplied object/text revision; resolve physical router index against negotiated descriptor, refuse out-of-range, ambiguous, generated, status and stale routes. For review route only review cursor, not native caret unless explicit command. For editable routing use W1 admitted command, C0 TextRevision minimum and actual TextRange; combine supplied object revision and relevant focus lease, document generation and native fresh permission. Validate again just before owner dispatch, require observed native caret position. Failure/unknown no retry or reinjection. No auto-activation from second router press until separate approved command. Status action only named non-edit command.
5. Real devices may not include frame ID in input or ack. Never tag uncorrelated input with latest generation as proof. While write pending/in-flight, new generation, ownership uncertain, device reset or stale input buffer: route disarmed. Enable only if protocol and native ordering establish correlation of current frame and button event; late untagged events require conservative rejection. No universal physical-ack support from HID or BrlAPI. Output-only device may be tested but routing and G4 blocked until owner-approved evidence or contract refinement; no weakening C0/current normative ack rule.

## Delivery and recovery

Per device at most one pending replacement and one charged in-flight frame. Prepared != submitted != transport completed != protocol/device ack != tactile observed. Ack includes session/frame or proven protocol correlation; incorrect/late ack counted, never current. Latest generation invalidates routing immediately, including while older cells remain physically raised. No new frame backlog: replace pending only with newer valid state; fairness to explicit pan, no starvation by background alerts. One bounded translation job plus replacement per active policy anchor, generation fence on completion, coalescing only replaceable presentation; lifecycle always wins. Transport write timeout is logical, keep charged until actual completion/helper exit; cannot forcibly cancel a native operation.

Initial provisional budgets for review: 2 active devices maximum, 256 cells per device, 16 KiB UTF8 source/run, 4K graphemes, 16K translated cells, 1 MiB total frame/map allocation per display (account real heap), max 8 compiled tables / 32 MiB measured cache target, reject/partial on limits rather than unbounded allocation. Input queue uses W1 capacity; no second unbounded queue. One dedicated bounded transport owner per device, one recovery attempt at a time, 3 attempts at 250ms/1s/4s after transient loss, then explicit retry; busy/permission denied requires user action rather than repeated takeover. Proposed deadlines: 250ms logical I/O timeout and 1s release, tune from physical evidence. Stop independent of data queue; invalidation before close; no forced thread kill. If stall retains device handle and cannot release, mark unavailable, disarm and require external recovery; do not claim release. No automatic device power cycle or system service changes.

| Event | Required behavior |
|---|---|
| detach / BLE loss / sleep | retire device session, invalidate all frame authority, discard pending composition/chords, clear counters; attempt release; wake new session/descriptor |
| denied / busy / other reader | report exact state, no takeover; user releases incumbent explicitly; reopen and qualify new session |
| reconnect / firmware restart | fresh dimensions, capabilities, IDs, no replay of old frames/keys; fetch current semantic state, initial blank or safe current frame |
| malformed report / impossible router / wrong ack | bounded parser rejects, structural counter; repeated faults quarantine device |
| write/read stall | deadline, health degraded, no routing, cancel pending; retain in-flight resource, no unbounded worker replacement |
| shutdown | independent stop, clear if safe/possible, release ownership; document residual tactile risk if unplugged/stalled |
| multiple displays | explicit primary control device, per-device generation and queue; initial secondary output-only if supported; no cross-device routing; no auto handover |

Manual handover: tell user which reader owns device if known, keep existing reader/keyboard and speech recovery available, ask user to release via incumbent's supported controls; confirm AllAloud acquires without privilege bypass. On exit explicitly release and guide user to reconnect with incumbent, verify user can read again. Do not disable VoiceOver, Narrator, JAWS, NVDA or BRLTTY automatically.

## Commands, modality and config

Hardware report -> bounded chord state keyed by device session and connection generation -> W1 resolver and reservation -> reducer -> C0 broker. Bindings are scoped and profile-revisioned; no duplicated keymap engine. Navigation commands (pan/review/tether/focus, status detail, activate, cancel/emergency) separate from text-producing chords. Report key-down/up/repeat semantics and reject incomplete/duplicate chord; disconnect discards state without synthesizing phantom releases. Perkins composition bounded (proposed 128 cells, word commit explicitly configured); bind verified editing context and current text revision, table/settings/permission and device session. Back-translate only ordinary authorized context, no speculative injection. On focus/revision/permission/table change, stop, timeout or disconnect, cancel composition by default; never commit to replacement target. Actual text insertion must use approved native edit dispatch, observe effect, no retries for unknown outcome. Protected editing text entry not supported initially; masked feedback only under explicit W2 policy.

Modes: speech+Braille, speech-only, Braille-only, focus/caret, review or explicit independent tether. Speech interrupts don't destroy Braille viewport; transient messages save scoped anchor, restore only if current, otherwise regenerate. Speech and Braille stalls cannot block each other or keyboard. Health comes from W2: if selected sole modality unavailable, fail open rather than swallow keys; speech fallback only preapproved. Auto-scroll opt-in, bounded timer reset on manual pan/route, notification, protection, lock or end; don't auto-move native caret.

Accessible settings use W2-CONFIG existing model: device discovery/selection, explicit ownership, input/output table and language, grade, cursor/selection/attributes, status layout, tether, wrap, auto-scroll rate, notification timeout, reconnection and diagnostic status. Keyboard/speech accessible, Braille-only preview where available, atomic validate-and-commit with rollback, keep old valid settings on bad table, no provider waits in UI. Settings revision change invalidates frames and composition. No new settings UI.

## Privacy and protected lifecycle

C1 content-free lifecycle event takes priority over translation/transport queues; classification at acquisition before text capture. Protected or unknown: no raw text/value, no cache, hash, log, diagnostic packet or key trace; invalidate prior editable frame routing and pending work. Ordinary previous frame can still physically remain when device stalled; request blank/masked frame on independent safe control path if possible, mark residual exposure and device unavailable otherwise. Never assert physical erase on write success. Masked feedback only from deliberate non-content marker, do not reveal length unless separately approved; no protected back-translation. Buffers scope-limited, no persisted text cache; best-effort zeroization and process isolation not guaranteed erasure of OS memory. Diagnostics default structural counters and monotonic stage metrics; no raw reports or input text, protected hashes or derived content. Synthetic consented test data separate. Test canary absence including errors, translator helper IPC, panic/log, queue, viewer and reconnect; verify old frame cannot be routed.

## Platform gates and latency

Windows x64/ARM64: native HidP or qualified hidapi backend, verify signed package and existing driver selection; never silently alter Narrator/JAWS driver bindings. Mac Apple Silicon: IOHIDManager or qualified HID backend, CoreBluetooth only if warranted, public APIs, documented permissions and VoiceOver release/reacquire. Linux: direct hidraw via least privilege or BrlAPI session authentication, test with Orca/BRLTTY, X11 and Wayland separately as required by focus ownership, no compositor bypass. Physical device, firmware, transport and arch are independent claims.

Stage measurements: monotonic semantic change T0; policy runs T1; translation start/end T2/T3; viewport/frame T4; offer T5; native submit T6; write return T7; actual protocol acknowledgement T8 if available; external tactile observation T9. Report p50/p95/p99, sample count, cold/warm, payload/table/language, build/CPU/RSS and queue high-water/drop/coalesce, failures and missing ack separately; no averaging successful subset without denominators. Proposed T0→T4 p95 50ms/p99 100ms per assignment; existing normative safety-performance.md also targets focus→ack 50/100ms; retain that distinct stricter gate pending D0 decision, not silently replace. Actual tactile T9 measure using independent observer/appropriate instrument with clock uncertainty; never infer from write/ack. Test 1k sequential events and 1k burst events at 20/40 cells, cold tables, repeated pan, long contracted text, mixed language, speech stalled and device delayed/missing ack; count latest frame completion and stale suppression, CPU/RSS, latency of normal keyboard/speech compared to no-device control. Targets provisional, no measurements in W0.
