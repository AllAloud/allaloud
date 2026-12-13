# Cross-platform architecture and ADRs

One reducer/semantic command engine owns the user-facing meaning. Native objects never cross their owner thread as pointers. Existing Okur names remain until a separately justified branding migration. Capability-oriented ports, not a Windows-shaped lowest common denominator. Keep legacy replay wire format versioned; live envelopes evolve independently. No new production code in this branch.

| Layer | Shared owner / existing seam | Native owner / migration |
|---|---|---|
| 1 Acquisition | EventSource/EventSink admission | UIA, IA2, existing legacy Windows; AX on Mac; AT-SPI Linux |
| 2 Identity | semantic anchors, scoped IDs | native object registry, process/window/root incarnation, owner thread |
| 3 Ingestion | okur-runtime EventSink bounded, envelope | source sequence, observe time, redaction before transfer |
| 4 Semantic object | okur-core AOM, okur-model element/web | fact acquisition, unknown/unsupported, native role provenance |
| 5 Arbitration | single reducer in core/runtime | independent OS notifications, native actions effects |
| 6 Commands | Command enum, stable IDs and profiles | physical mapping, platform-only operations by capability |
| 7 Input | immutable context lease, reservation | hook/tap/X11 permission, pair ledger, bypass |
| 8 Document | VirtualBuffer, VirtualCursor, engine/page | bounded native snapshot/delta with stable root |
| 9 Review | independent focus/object/text/document cursors | scoped native focus/action, geometry |
| 10 Text | TextContext adapters, Unicode/grapheme and selection policy | native offsets and range operations, unsupported distinction |
| 11 Speech intelligence | typed Announcement, SpeechFormatter, say-all | optional language and voice support metadata |
| 12 Synthesis/audio | output priority/epoch and TtsEngine compatibility | Windows OneCore/SAPI, Mac AVSpeech, Linux existing speech backend/device |
| 13 Braille | translation, presentation, tether and routing | transport ownership, device enumeration and release |
| 14 Adaptations | existing app rules; scoped declarative profiles | app identity, provider-specific selectors, authorized actions |
| 15 Config/localization | settings_layers, catalog, UI model | accessible platform UI and permission controls |
| 16 Safety | health coordinator, supervisor and cancellation | emergency path independent of reducer/provider/output, process termination fallback |
| 17 Testing | inherited corpus, property/replay fixtures, evidence schema | native labs, acoustic/tactile, real application tests |
| 18 Developer tooling | local scoped MCP/fixture authoring, offline schema validation | permission broker, native inspection limited to selected app |

### Decision records
ADR-01 Accepted direction: evolve Okur, no parallel Mac core. Alternative full rewrite rejected: corpus and working semantics would be jeopardized. New ports are adapters first. Review only when measured incompatibility cannot be contained.

ADR-02 Scoped identity, not universal OS handles. Native opaque tokens and epochs are separate from logical buffer IDs. Cross-provider equivalence must be proved, never infer from title/text. Old scope invalidation wins over late event.

ADR-03 Single semantic arbitration, independent OS acquisition. Never suppress native event because a keyboard hook did or did not consume a key. Background updates maintain only their own document; deliberate user repeats are meaningful.

ADR-04 Input lease and reservation: pass ordinary keys if uncertain, fail open on overload. Accepted command is a reserved work slot + validated scope + explicit policy, not mere enqueued key. No automatic reinjection of stale command.

ADR-05 Native calls are not generally cancellable. Cancel queued work and reject late results; quarantine unresponsive lane, bounded worker pool; separate helper process where OS/thread affinity allows, restart entire reader otherwise. Never attempt unsafe thread kill.

ADR-06 Modalities independent. Speech request submitted/started/idle != audio. Braille delivery/ack != tactile. No healthy user-selected modality means do not intercept. If sole Braille fails, fallback speech only with user-approved policy; else bypass.

ADR-07 Text positions use explicit unit+revision, not platform pretending to use scalar indexes. Map to grapheme boundaries with a versioned segmentation policy; preserve visual vs logical lines and selection direction uncertainty.

ADR-08 Extensions data-first. Existing app rules retained with narrow compatibility seam; no arbitrary native code in process. Optional sandboxed execution deferred until permissions, resource bounds, isolation and license reviewed. Local MCP off by default.

ADR-09 Platform scope proposal: Windows 11 x64/ARM64 qualified versions; macOS 14+ Apple Silicon candidate floor pending actual SDK/deployment/runner checks, Intel build-compatible where possible but no supported release claim until physical Intel qualification and maintainer capacity. Do not commit a market support promise without founder decision. Linux AT-SPI/X11 preserve; Wayland compositor-specific public APIs only, no grab bypass.

ADR-10 Public evidence separate from private strategy. No raw password/keys or private content in diagnostics by default; synthetic fixtures public. Apache-2.0 and attribution retained. No competitor implementation imports. No cloud dependency for primary reader.

ADR-11 Incremental virtual documents: retain buffer/index; immutable snapshots bounded by bytes/nodes and page continuation; invalidate on root changes, apply deltas only to matching revision, retain cursor anchor if still present else announce boundary and resync. No speculative full rebuild on each background event.

ADR-12 Performance gates are hypotheses until measured. Optimize provider round trips and allocation hotspots based on traces, not Rust marketing. Native keyboard budgets independent of speech audible onset.


### Multilingual speech decision (2026-12-13)
Extend layer 11 with bounded revision-bound language spans, local
recognition and immutable per-utterance language-to-voice preferences.
Layer 12 remains the original tagged output owner; no new scheduler,
global voice change per word, or silent remote provider. Preserve layer 10
source offsets and logical RTL, layer 15 transactional settings and layer
16 independent stop. VoiceOver-quality switching is the measured target,
not an accepted capability. See establish-seamless-multilingual-speech.
D0/W2 must approve the exact shared interface before native adaptation.


### Renderer direction (2026-12-13)
Retain shared semantic UI model and independent helper, native Windows
through beta, native recovery regardless of future main renderer.
Compare AppKit and GPUI Kit in deferred evaluation, not in active runtime.
