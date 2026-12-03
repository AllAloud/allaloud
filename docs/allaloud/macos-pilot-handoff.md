# W0-MAC-PILOT implementation and qualification handoff

Scope: native adapter pilot only, starting 4a70c0b02fa0969a60ecd7400e5f43f237bcd51d. D0 architecture cccc7b06 and C0 interface reference 52e9834c reviewed as read-only. The founder's explicit assignment permits targeted native pilot changes; the canonical W0 table says existing evidence/no port edits, so D0 must review this narrow scope extension before integration. No C0/C1 merge, shared engine, Cargo dependency, shared entry point or Windows/Linux change.

## Independent audit and implemented changes
- ReaderSession owns AX/CF on one thread, uses CF equality and local generations. System AX and Workspace identity conflicts reject acquisition; re-query focus/window after attributes. Previously failed snapshots left stale leases and observer initialization was attempted only once per PID. Retire leases on failed sample, check focus owner PID, reject generation overflow, retry failed observer registration with a two-second backoff, check permission and final traversal deadline. Individual 150 ms AX calls do not establish a transaction deadline. Partial notification registration, PID reuse/process incarnation and late label/state semantics still need C3.
- MacEvents owns one worker; on bounded stop timeout it formerly discarded its JoinHandle. Retain it and reject restart until old worker terminates; report panic. This does not forcibly cancel a provider call or guarantee entire-process stop. EventSink is legacy, and admission may lose an already accepted chord after stale focus; C1 reservation and terminal-outcome gate still required.
- Rust CGEvent tap has a bounded dispatch channel (8), no AX or TTS work in callback, exact physical-code chord and fail-open behavior. Poll secure input even without a keyboard event; check AX authorization and observed Input Monitoring revocation outside callback. Tap disables rather than auto-rearming. The preflight result alone is not actual tap readiness. Same-code simultaneous keyboards, left/right modifiers, secure transitions between polls and physical suppression remain unqualified. No additional ordinary-key interception.
- AX text stays opt-in, fixture/TextEdit only, small AXTextArea values (16,384 UTF-16 units), checked selection before full value read, revalidate focus and range after read. Expanded fixture checks exact selected emoji and Hebrew word without logging text. Scalar offsets do not establish grapheme, wrap, caret direction, large-document range or committed edit parity. AX parameterized ranges should be implemented alongside C3/C5 scoped revision and bounded partial text semantics; a local excerpt masquerading as the full TextContext would corrupt shared offsets and continuous reading.
- Native actions: MacActions::focus/activate return false. AomNode does not carry owner-resolved live target identity or authorization; no action based on label, index or native pointer. Existing xa11y action name/settable/action APIs can be used in a future fixture only with explicit target and observed state. Keep runtime action unsupported until C3; no input injection fallback.
- Speech: public AVSpeechSynthesisVoice catalog with exact identifiers/language, validate explicit selection, capture selected ID per utterance and re-resolve at submission on both backends. Missing voice fails rather than silently substituting. Shared queue unchanged except immutable voice selection; default Objective-C backend retained, Rust opt-in. Enumeration uses a small synchronous exception-contained shim because NSArray bindings would require dependency feature changes. Catalog failure leaves only system-default available; no claim about Siri voices or downloaded quality. Existing sync bridge can stall main dispatch; migrate to bounded owner lane after equivalence, no extra scheduler. Mark state remains callback-based; late-mark cancellation race, pause/resume, route changes and acoustic verification remain open.
- Packaging: existing ad-hoc ARM64 portable archive now records exact SHA, OS/build, architecture and Mach-O deployment metadata. Native workflow records SDK/toolchain environment. No stable installed app identity, signing/notarization or macOS 14 claim; TCC behavior not qualified. No security-policy changes.
- No new dependencies, copied competitor code, private API, private strategy or cloud speech. Native shims: existing AX/CF exception containment, Carbon public secure-input query, established Objective-C speech bridge plus catalog; keep until Rust coverage and exception containment verified. AppKit identity and tap remain Rust-owned.

## Evidence ledger
Historical pinned run 47060928512: GitHub API confirms SHA 4a70c0b02fa0969a60ecd7400e5f43f237bcd51d, native job 144095927713, conclusion success, ARM64 verification/format/lint/tests/build/package/fixture/tap/both speech steps success. Permission-gated job steps may succeed on exit 77; detailed historical logs were unavailable via gh in this session. No new native PASS inferred. New branch workflow must be reviewed at its exact SHA. CI records build environment, sample count, p50/p95/p99/max successful snapshot duration, failures and structural outcomes. These are provider acquisition times, not key-to-audio. Use PASS/FAIL/BLOCKED/UNSUPPORTED/NOT RUN per task, OS build, fixture version, SHA, observed state and timing stage. No private text or key logs.
- AC-AA-MAC-AX: expanded native regression pending new CI; provider restart/malformed CF failure and missing-vs-unsupported semantics NOT RUN.
- AC-AA-MAC-OPT: explicit provider opt-in NOT RUN.
- AC-AA-MAC: physical input, acoustics, sleep/wake and VoiceOver coexistence BLOCKED (no physical Mac in server session).
- AC-AA-OBJ-04: runtime actions UNSUPPORTED until C3 target identity and effect evidence.
- AC-AA-TXT-01/02: bounded scalar conversion and fixture Unicode selection, not grapheme/visual line/revision routing.
- C0 migration: owner-confined typed identities and process incarnation; map native missing/error to Fact states, selection direction Unknown, bounded query receipts and observed action outcome. Keep native tap until C1 reservation/terminal model; retain actual AX objects only on owner. Do not mark tasks complete from CI alone.

## Application/task matrix (pilot, not product compatibility)
| App | Task | New qualification |
| --- | --- | --- |
| AppKit synthetic fixture | Focus button, checkbox off/on, protected field, bounded window, caret/word/emoji/Hebrew selection | Native CI requested, pending |
| TextEdit | Synthetic text char/word/logical line/paragraph/selection/delete/read-all/interrupt | NOT RUN physical |
| Finder | Select synthetic files; focus name and role, title; rename via native keys | NOT RUN |
| Terminal | Navigate controls; native typing and output; independent stop | NOT RUN |
| System Settings | Permission navigation and state; no automatic grants | NOT RUN |
| BlindBase | Focus announcements, game list, notation and board; normal shortcuts | NOT RUN |
| Safari/WebKit, Chromium/Electron | Synthetic fixture focus/name/state only; no virtual document cursor | NOT RUN |
| VS Code, Xcode, Word, Excel, Pages, Numbers, Keynote, Preview, Mail, Notes | Focus/menu/dialog/edit task using synthetic content | NOT RUN |
Record actual app version, OS build, task, observed effect, result, limitations; never transfer one app's evidence to another.

## Pilot keyboard compatibility
| Environment | Current behavior / qualification |
| --- | --- |
| Built-in Mac keyboard | Ctrl+Cmd+Shift plus Tab/T/B/Space/Escape and scoped text comma/K/I/P/S/A; physical positions not localized symbols |
| External keyboard | Same CGEvent codes if delivered; simultaneous same-code keyboard pairing NOT RUN |
| Fn/function keys, Insert | No pilot binding; system/app keys pass, Fn behavior and external Insert NOT RUN |
| Caps Lock | Not used as prefix; ordinary system behavior; no final profile |
| Left/right modifiers | Aggregate modifier flags, physical behavior NOT RUN |
| Non-US, dead keys, IME | Printable typing not broadly intercepted; exact chord physical position may differ; NOT RUN |
| VoiceOver, system and app shortcuts | No automatic disable; possible conflicts with exact pilot chord; pass other keys, verify on physical machine |
Later profile owner maps familiar JAWS/NVDA/Mac command IDs, layout behavior and conflicts.

## Physical acceptance and acoustic comparison
Use a test account, a local folder, synthetic fixture and normal reader available. See tests/macos/VALIDATION.md. Record SHA/build info, device, OS, output route, keyboard layout, incumbent reader and app version. Run doctor then permission-gated lab, then explicit reader run; verify Ctrl+C and independent recovery before any extended test. If blocked or silence, stop and revert to prior qualified package. Do not change VoiceOver or system audio settings automatically.
Compare both speech smoke modes using identical installed explicit English voice ID, same rate/volume/pitch and output route. Separate request time, delegate start, audio onset, delegate completion, actual audible completion, stop request and actual silence. CI only observes starts/idle. Use external microphone/recorder with consent (synthetic content only), or separate permitted loopback capture; synchronize timestamps with a recorded reference signal and report clock uncertainty. Repeat at least 20 samples before p95, 100 before p99; report maximum and missed samples. Human listening records quality and interruption, not calibrated milliseconds. Verify pause/resume, rapid replace, stale marks, device change and recovery manually. No actual acoustic results yet.
For coexistence: keep VoiceOver running, confirm regular commands and ordinary typing; test AllAloud only in fixture, silence it and stop, return to VoiceOver; repeat permission denial/revocation and sleep/wake only with safe recovery reader. If conflict or lost access, immediately stop AllAloud and record FAIL. Do not disable VoiceOver automatically. No physical results yet.

## Remaining gates
Stable bundle/TCC/installation, supported OS version, native action identity and safe effects, scoped large text acquisition, wrapping/graphemes/IME, provider restart and exact failure classification, end-to-end key admission, pause/resume and late callbacks, measured CPU/RSS/startup/acoustic output, actual app tasks and coexistence. Preserve existing completed OpenSpec history and leave incomplete items open. D0 reviews branch and migrates contracts at gate; no merge into main.
