# AllAloud portable multilingual planner — qualification history
December 28, 2026. Historical standalone research checkpoints below. The current harness re-exports the single workspace implementation in crates/okur-language; see Workspace admission. No native playback or real user settings are activated.

## Reproduce
- cargo +1.97.1 test --release --offline --locked -- --nocapture
- cargo +1.97.1 clippy --all-targets --all-features --offline --locked -- -D warnings
- cargo +1.97.1 run --example measure --release --offline --locked

Seven tests pass. Corpus: original project synthetic R2 at 103997bd (300 isolated words across six directed pairs, 30 edge partitions, 50 unsupported distractors), plus 18 independently authored synthetic phrases. 318/318 isolated targets and exactly three runs each; all 30 edge source partitions reconstruct. All feasible fragment byte budgets and run limits 1..16 on three mixed fixtures have identical per-byte evidence/native routes and exact reconstruction. No human review or actual auditory evidence. As expected, unsupported distractors remain a limitation: 40/50 are classified as the supported script guess and 10/50 abstain; use explicit language metadata and distinguish script guess from identification. This matches old R2 script-first baseline; no general language claim.

Unicode 16 exact dependencies, research admission only:
- unicode-segmentation =1.12.0, MIT OR Apache-2.0
- unicode-script =0.5.7, MIT OR Apache-2.0
- unicode-general-category =1.1.0, Apache-2.0
All three table versions are Unicode 16.0; no transitive runtime packages. Cargo.lock pins registry checksums. Prior to any production use, review archive provenance/license notices, security and versions in the actual repo; no dependency admission implied here. Frozen R2 material belongs to AllAloud project; do not publish it separately.

Prototype: borrowed original admitted unit <=16 KiB; max 4 KiB grapheme-safe native fragment, <=16 native runs, one pending evidence span emitted into synchronous observer and reused bounded run buffer. No per-scalar maps. Original offsets are UTF-8/scalar/UTF-16, neutral routing survives intra-unit fragmentation, no text accepted for protected/unknown, Off bypass, Metadata-only no script classifier, exact/inherited normalized byte hints, scoped manual and literal ranges, explicit missing/offline fallback resolution. Invalid/conflicting hints typed refusal in this probe rather than historical diagnostics/ignore; reconcile before production. Scope profile/source revisions are checked before each fragment; runtime owner/lease and native revalidation still mandatory. Huge indivisible grapheme larger than fragment budget returns typed refusal without partial consumption. Document units larger than 16 KiB require the original owner’s bounded continuation and cross-unit neutral/EGC state; see Phase 3 for the standalone continuation prototype. URL auto-detection, source metadata normalization/native coordinates, BCP47 locale parsing, dictionary/markup/source mapping, real voice catalog, native job/rate/token readback, actual charge, cancellation/retirement and speech are not implemented. Route records in this probe identify effective language slot; actual immutable provider+token/rate identity needs production handoff and validation. No new queue or scheduler.

Measured aiserver x86-64 release benchmark see benchmark.txt. Short mixed phrase p50 5.17 us, p95 5.48 us (5000 samples). Ordinary 11.7 KB p95 2.27 ms, 3 fragments/3 runs. Mixed 14.8 KB p95 2.19 ms, 75 fragments/1200 runs (extreme repeated language switches). Alternating 10.5 KB 438 fragments/7000 runs, planning completes; real voice-switch cost is not measured. Process HWM 2276 KiB; includes whole benchmark executable, not incremental production overhead. Stack/owned planner type 440 bytes plus bounded run buffer <=896 bytes, not whole-process capacity proof. Benchmarks only portable planning.

Next: independent code/contract review and actual integration design approval, implement source-owner unit continuation and typed metadata/mark mapping, preserve Off parity and existing aggregate charge. Bind one existing speech owner to exact immutable local voice profiles, serialize child runs and prevent stale callbacks. Then qualify real listening, exact token readback, multilingual settings/restart, offline and interruption on Windows/macOS. No live tests or release authorization.

## Phase 2: exact registered speech marks
Portable mark transform experiment in src/marks.rs. Separates original, prepared and XML-escaped payload coordinates (UTF-8, scalar, UTF-16), retaining only explicitly registered marks. Generated labels have no original span; ambiguous boundary requires explicit affinity. Replacement interior cannot invent a source mark. Removed text can collapse distinct original marks to one native offset: raw coordinate callback is rejected as ambiguous; exact registered ID remains distinguishable. Rejects invalid EGC offsets, invalid control characters, overlapping edits, duplicate IDs, unbounded output and protected/unknown input. Source <=4 KiB, max64 edits/marks, prepared/native each <=16 KiB. Actual aggregate owner charge must cover both payloads, sparse mappings and native copies; no runtime admission implied.

Each tracker validates session, original revision, profile generation, manager generation, child stream and ordinal, rejects stale, cancelled, duplicated/out-of-order, ambiguous/unregistered callbacks, and cannot silently skip registered marks. Does not authorize native playback, advance a real cursor, infer a provider's offset unit, or treat child completion as parent completion. Explicit actual provider mark/offset identity and source-owner charge must be validated during native integration.

13 portable tests pass in total (seven planner tests, six mapping/tracker tests). Independent source/callback tests cover A&amp;ב with raw and rendered coordinates, generated labels, expansion/contraction/deletion, UTF-16 surrogate interior, combining clusters, wrong owner/generation/stream/ordinal and cancellation. No production runtime, native API, or audible evidence. The standalone workspace intentionally does not participate in the root workspace dependency graph or activate any functionality.

## Phase 3: read-all document continuation
src/document.rs is an incrementally fed, revision-bound standalone planner for arbitrary source lengths. It accepts caller-owned UTF-8 transport chunks even inside a scalar/extended grapheme, validates incrementally, withholds final EGC until subsequent context or EOF proves its boundary, and preserves absolute UTF-8/scalar/UTF-16 coordinates. It reuses the script/evidence decision and voice resolution policy of the single-unit planner. Global byte hints/literal ranges and stale/malformed boundaries are checked as source is revealed. It carries previous supported route and explicit bounded default for initial neutral text whose next strong evidence lies beyond a 16 KiB lookahead. No silent truncation, unbounded source allocation, native I/O or new scheduler.

Buffer bound: input 16384 bytes, output text 4096 bytes, at most 16 native runs (896 bytes of run storage); one pending evidence span streamed to a synchronous observer. A document source owner must supply bounded chunks and drain each fragment before submitting the next. Active generation/revision checked before feed and output; cancellation clears retained input (best effort), old output/native buffers remain original owner's retirement responsibility. Input validation rejects malformed UTF-8, incomplete final scalars, conflicting/stale hints and interior EGC boundaries; giant indivisible EGC is a typed error, never split. It deliberately batches read-all input to 4 KiB or EOF; single-character/word commands retain the existing small-unit entrypoint.

Five additional tests (18 overall) compare every byte chunk width on short mixed strings, 201000-byte mixed source across 1,3,7,17,4093,8191,16383,16384-byte transports, cross-fragment neutral route, long initial-neutral bounded default, source reconstruction and independent grapheme boundaries, invalid UTF-8, future metadata, protected sources and stale/cancelled owner. All pass with strict Clippy. Reproduce with the commands above, and cargo +1.97.1 run --example measure_document --release --offline --locked. On aiserver, 20 warm samples of 1.05 MB ordinary text: p50 112.44 ms, p95 117.07 ms; 1.005 MB mixed: p50 77.60 ms, p95 91.67 ms. This is full portable planning only, not audio timing. Synthetic mixed case deliberately generates 60000 language runs; audible switching and native work still require qualification.

Integration: use existing original document owner/continuation, charge the bounded input/copy/runs plus prepared/native backing, and bind every child to actual owner/source revision/profile/session generation. Native delivery of a document fragment must interpret mark mapper positions relative to the fragment with the absolute origin and preserve one parent owner. No production dependency admission, settings integration, native voice selection/readback, marks/actual audio or real-user acceptance is inferred. No native runtime edits in this research commit.

## Phase 4: shared speech-owner serial child contract
src/owner.rs adds a metadata-only coordinator for the existing single speech owner, not a new queue/thread/scheduler. One logical parent binds session, utterance, source revision, profile generation, output epoch, manager generation. Admit exactly one contiguous bounded child using explicit original source span and charged backing. Select verified local route and confirm actual opaque provider token + rate before submission. The call effect is fenced through Reserved -> VoiceVerified -> Dispatching -> Submitted; uncertain submission faults with retained charge, not retry. Matching native stream ID and child ordinal are mandatory. Started is a provider event, not audible onset. Genuine terminal AND backing-release observations (either order) are required before another child or parent EOF; no cursor progress from completion. Cancel revokes future admission and marks immediately; charge remains until verified release or independently proven owned process termination. Recovery never replays uncertain output; faults stay faults. Exact mark tracker identity now also includes utterance and output epoch, guarding recycled stream IDs. Registered original source coordinates are translated to the absolute run origin only after exact child/mark validation.

Five new tests (23 total) pass: terminal/release order, prohibited overlap, wrong source/credit/token/rate, cancellation at every phase, uncertain submission and forced recovery, wrong parent/utterance/epoch/stream, and a 55,000-byte mixed document through 3,000 synthetic serial language children, exact original text and registered source endpoints without missing or repeated output. Strict Clippy passes. The test uses synthetic readback/signals; this is portable protocol evidence, not actual speech, provider latency, audio continuity or production charge verification.

### Integration seams on the current branch
- Windows supervised runtime: crates/okur/src/preview.rs owns engine speech bridge; crates/okur-windows/src/tts/verified.rs owns the SAPI engine, selected token and existing session output epoch/queue. Introduce the serial contract beneath that owner, not above it or via a second queue. Actual get/set rate and opaque GetVoice ID readback must match; bind native stream and release observations to the exact original child. No blind asynchronous global voice mutation.
- macOS supervised runtime: crates/okur-macos/src/session.rs owns the EngineSpeechBridge; reader_native.rs / reader_native.m own native speech driver and delegate generation. Feed exact local voice ID and rate per child with actual readback, serial callbacks, bounded independent retirement. Reuse currently qualified single voice path for Off.
- The general crates/okur-runtime/src/speech/thread.rs already has a speech thread and Say All marks; integrate once beneath that original owner and preserve original Off semantic parity, never route ordinary flows through two independent schedulers.
- The original owner, not this metadata coordinator, must charge real source/presentation/native backing and verify source/lease/profile generation immediately before invoking native APIs. The caller must establish terminal/release or owned process termination using actual native evidence. No implicit new dependencies or safety claims. Exact voice profiles, source semantic metadata acquisition, presentation transformations, native event/mark units, real listening, stop/interrupt timing and actual charge still require integration/admission and owner-authorized qualification.

## Phase 5: combined bounded native-owner handoff
`src/session.rs` combines the existing revision-bound document planner and
serial lease into one caller-driven portable adapter. The original owner feeds
bounded bytes only after draining the prior fragment, obtains a borrowed ready
run, reserves it without supplying replacement text or routes, verifies exact
local voice/readback and delivers native terminal/release observations. Source
advances only after a started-and-finished child with released backing; a
missing start is now an explicit fault rather than false success. Stale current
generation is rejected before reservation, voice or dispatch. Off and protected/
unknown content never enter the planner; cancellation revokes source access
immediately while retaining charged in-flight backing until verified retirement.
No scheduler, native calls or production configuration are added.

The fixed planner heap reservation is 20 KiB plus bounded run storage; actual
capacity is checked at construction. The caller must separately charge its
retained native/presentation backing in the existing aggregate owner ledger.
This adapter does not claim to operate that ledger or verify native events.
All production-library indexing/slicing warnings have been resolved with
checked access; `cargo clippy --lib --offline --locked -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice` passes.
Five integration-contract tests, 28 tests overall, cover 94,208 bytes / 12,288
synthetic serial children, exact all-coordinate reconstruction, credit release
ordering, missing start, stale epochs, missing voice, protected/Off refusal and
cancel/uncertain-submission behavior. Test calls synthesize events; no actual
provider token, audio, device or cursor behavior is claimed.

The pre-dispatch mapping seam now separates `PreparedMapping` from a bound
`Mapping`. It prepares exact plain/escaped text and checks its capacity against
the existing child reservation before native submission, then consumes the
unbound mapping to attach the actual native stream ID. Callbacks cannot be
tracked from an unbound mapping, and a wrong child cannot bind it. Preparation
is refused after submission begins. The 29th test verifies the complete
prepare → voice/readback → submit → native stream → started → mapped progress
→ cancel/retire sequence, including duplicate and incorrect child rejection.

## Workspace admission
The single implementation now lives in `crates/okur-language`; this research
workspace re-exports that library rather than retaining a separate parser.
The 29 tests continue to exercise the actual implementation, including the
historical corpus. The optional `okur-runtime/multilingual-routing` feature
adds a `SpeechFence` around the existing SessionGate, refusing stale focus,
document, output, source, voice profile and manager generations. No existing
native reader or SpeechThread is wired to the feature yet, and it is disabled
in default native builds. Actual provider ownership, settings, audible speech,
charge ledger and native revalidation remain mandatory before activation.
