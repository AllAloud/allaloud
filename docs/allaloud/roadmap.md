# AllAloud engineering roadmap — 2026-12-27

**Canonical entrypoint.** Read [AGENTS](../../AGENTS.md), [status and branch disposition](engineering-status.md), and [ADR 001](../../openspec/adr/001-xa11y-upstream-first.md). OpenSpec deltas and the checklist for the selected change govern implementation; historical documents and prior receipts are evidence, not alternative instructions. This roadmap changes work order, not the acceptance status of old changes.

## Product target

An efficient, open, offline-first Rust screen reader, initially for Windows x64/ARM64 and macOS Apple Silicon. Familiar keyboard-first behavior, native speech, concise useful announcements, accessible settings, independent recovery and English/Hebrew/Russian speech are core. Correctness, privacy, safety and real usability take precedence over speed, while measured responsiveness remains essential. The first closed beta is deliberately limited to consenting testers and ordinary desktop applications, not a replacement for everyone's incumbent reader.

## One active implementation sequence

One implementer owns `integration/xa11y-upstream`, the sole active development branch alongside `main`; the second agent, if available, is an independent reviewer. Do not resurrect dozens of parallel phase branches, duplicate qualification infrastructure, or mechanically merge divergent candidates. Use small reviewed checkpoints and the current handoff. Progress may pause for a specific authorized physical test, but complete reversible work without waiting.

| Sequence | Active change | Exit gate |
|---|---|---|
| 1 | [converge-xa11y-upstream-foundation](../../openspec/changes/converge-xa11y-upstream-foundation/proposal.md) | Official registry 0.17.2, evidence-backed capability and vendor-diff map, safe integrated Windows and macOS native vertical slices; independent acceptance |
| 2 | [qualify-windows-closed-beta](../../openspec/changes/qualify-windows-closed-beta/proposal.md) | First ordinary Windows session, then practical x64/ARM64 app and multilingual acceptance, recovery and portable packaging |
| 3 | [qualify-macos-closed-beta](../../openspec/changes/qualify-macos-closed-beta/proposal.md) | Apple Silicon native app/keyboard/speech/permission and settings acceptance, multilingual, coexistence and accessible package |
| 4 | [qualify-linux-native-foundation](../../openspec/changes/qualify-linux-native-foundation/proposal.md) | Separately authorized Linux native X11 + AT-SPI2 + Speech Dispatcher + GTK 4 Control Center vertical slice (x64 & ARM64) + evidence-based Wayland capability/HOLD matrix; preserves unresolved Windows/macOS human gates |
| 5 | [enable-interactive-macos-windows-beta](../../openspec/changes/enable-interactive-macos-windows-beta/proposal.md) & [qualify-everyday-screen-reader-beta](../../openspec/changes/qualify-everyday-screen-reader-beta/proposal.md) | Everyday interactive macOS Apple Silicon & Windows x64/ARM64 beta: native menus/editors, shared `ObjectReviewCursor` + AX/UIA single-step review, native browser access (Safari WebKit / Chrome / Edge Browse & Forms, live regions, modal dialogs), event-driven runtime loops, Win32 layout & Command Reference UX, `--release` performance & CI packages (`52698565643` 7/7 green); preserves all physical human acceptance & signing gates |
| 6 | [harden-everyday-beta-navigation-and-lifecycle](../../openspec/changes/harden-everyday-beta-navigation-and-lifecycle/proposal.md), [complete-allaloud-rebranding](../../openspec/changes/complete-allaloud-rebranding/proposal.md) & [polish-everyday-live-commands-and-reliability](../../openspec/changes/polish-everyday-live-commands-and-reliability/proposal.md) | Hardened browser-document selection, incremental subtree sync with `CursorAnchor` preservation, causal live regions, nested modal unwinding, 6.5× Windows epoch-bound UIA review cache (`1.84 ms` p50), complete workspace/binary/UI/CI/locale rebranding (`AllAloud.app`, `AllAloud.exe` + `AllAloudUI.exe`, `allaloud-*` crates, case-insensitive audit ledger), fixed Say Selection vs Say All scoping, web Tab cursor sync, automatic CoreAudio/WASAPI audio-device recovery, live rate/time/date/page-summary commands, non-elevated `allaloud-setup` tests, refreshed `--release` CI packages (`52818317446` 7/7 green, `6c11e3d4`), accessible onboarding guides, and EN/HE/RU invitation drafts; preserves physical listening, real Safari, physical x64, incumbent coexistence, signing, and private hosting approval gates |

The first ordinary native vertical slice is part of step 1, not a reason to defer all real testing until the end. Prioritize Windows first within that change, then Mac; the latest safe Windows and Mac work is evidence/source input, not authority to merge unrelated code. Use the same bounded tests and fixtures across steps; do not expand a lab for its own sake. A qualified beta is not a publication authorization.

## Disposition of older active changes on default branch

| Older OpenSpec change | Scheduling | Treatment / retained requirements |
|---|---|---|
| establish-windows-validation-lab | Step 1, then 2 | Reuse existing diagnostics, same-SHA gates, replay, speech and shutdown evidence; only add missing functional tests; never declare old failures closed without equivalent evidence. |
| stabilize-windows-baseline | Step 1, then 2 | Keep safe hooks/FFI, bounded queues, privacy, failure injection, latency and ordinary native tests; advanced Office and privileged surfaces are outside initial beta, leaving those historical tasks open. |
| implement-macos-native-foundation | Step 1, then 3 | Reuse reviewed native source and permission/host contracts; requalify current Apple Silicon implementation; no blanket acceptance of old pilot. |
| establish-blindbase-integration-testing | Step 2, then 3 | Preserve synthetic chessboard/dialog/focus fixture scope; actual private-app checks only on authorized hosts with sanitized results. |
| establish-allaloud-identity | Steps 2/3 & 6 | Active workspace crates, binaries (`AllAloud.app`, `AllAloud.exe` + `AllAloudUI.exe`), localization, CI, packaging, and onboarding completed in `complete-allaloud-rebranding` (`b65ab62f`, 7/7 CI green); code signing/notarization, installer distribution, and public publication remain owner-gated. |
| prepare-cross-platform-extension-architecture | Deferred after initial beta | Preserve proposal; do not implement speculative extension/plugin infrastructure now. |

Historical reference benchmarks, ARIA-AT, replay, app fixtures and handoffs are retained and useful when they test the specific admitted contract; do not rerun sprawling obsolete suites solely to check boxes. Existing unchecked items stay unchecked until exact evidence or explicit owner scope disposition; no archive or implied waiver. For overlapping proposals, implement once and cross-reference the evidence; if requirements conflict, stop the conflicting task for independent review and explicit owner decision, not the whole reversible implementation.

## Not in initial beta

Wayland production (HONEST HOLD pending compositor keyboard-consent paths; Linux X11 x64/ARM64 is now a separately authorized supervised private-beta vertical slice awaiting physical Linux human acceptance), secure desktop/elevation/UIAccess, advanced Office parity, extensions, Braille, OCR, AI services, mandatory network, broad incumbent-reader compatibility guarantees, Intel Mac unless separately qualified. Do not force disabling a user's existing reader; test only controlled coexistence/handover where safe and leave incumbent recovery available. Unsupported behavior is discoverable and fails safely.
