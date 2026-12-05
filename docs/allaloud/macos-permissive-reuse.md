# macOS reuse review — 2026-12-03

Implementation branch remains Apache-2.0. No GPL source, fixtures or source-derived TurnOver algorithms have been imported or inspected by this implementation agent. Consulted the research branch at 90ef7bb7740480a6c9936c397d41c622dc1eb807 only for its README, Vosh licensing entry and independent-development recommendation, not its TurnOver architecture/app implementation material. The MIT voiceover-quiet candidate is held pending independent file-level review and separate safety authorization. No automatic VoiceOver handover.

## Vosh review

Pinned https://github.com/Choominator/Vosh/tree/3dd234021db86f5186d2b0cf5a7600d0198d6438.
Actual LICENSE: BSD-2-Clause, copyright 2023-2026 João Santos. Package.swift:
Swift 6.4, macOS 26, five supporting modules, no external Swift packages.
Individual inspected source files have no conflicting license header; a full
shipping dependency/file review is still required before copying code. No code
was copied in this batch, so no third-party source or notice is added to the
distribution. Retain BSD notice in source and binary distribution if adopting
code later. The public README describes an experimental abandoned reader.

| Subsystem (Vosh source) | Existing AllAloud/xa11y | Decision |
|---|---|---|
| Element/Element.swift, ElementLegacy.swift | AX attribute conversion, role mapping, safe Objective-C exception wrapper | Keep Rust/xa11y. Vosh force-casts/fatal errors and unsafe bridges are undesirable on malformed AX objects. Parameterized attribute reads worth independently evaluating. |
| Element/ElementActor.swift | Dedicated ReaderSession owner | Retain single owner in Rust; Swift actor custom executor uses unsafe casts and synchronous waits, requires newer toolchain, no demonstrated speed advantage. |
| Element/ElementObserver.swift | AXObserver wrapper with per-app registration and fallback | Explicit source removal on owner thread adopted as an architectural principle using existing safe wrapper pattern. Avoid unbounded stream and fatal paths. |
| Input/Input.swift | Session CGEventTap with bounded dispatch | Do not import HID kernel connection/Caps Lock state manipulation or auto-rearm on timeout. Investigate external Insert and reversible laptop profile under separate acceptance. |
| Access/AccessFocus.swift, Access.swift, AccessEntity.swift | Shared focus model, xa11y get_parent/get_children/actions | Reuse existing traversal rather than parallel entity engine; Vosh filtering semantics need behavioral evidence, no adoption. |
| Output/Output.swift, OutputSemantic.swift | Shared speech semantics and AVSpeech adapter | Keep single speech thread, bounded prioritized queue. Vosh delegate completion is candidate for measured native improvements; mutex/delegate ordering requires review. |
| Vosh/VoshAgent.swift, VoshAppDelegate.swift | Console lifecycle, explicit stop, permissions | Native accessible app bundle later; no permission escalation or automatic VoiceOver changes. |

Earlier OS compatibility: public AXUIElement/AXObserver, CGEventTap and AVSpeechSynthesizer
are the selected integration path; no claim that the current Vosh Swift 6.4/macOS 26
package backports unchanged. Build and test deployment targets separately.

## xa11y inventory (verified source, not live behavior)
`ax.rs` has focused_app, get_children, get_parent, press, focus,
set_text_selection, subscribe and native timeout paths; `input.rs` supplies
event generation; `exception_safe.m` guards CF/AX calls. Its full provider
constructor includes a Screen Recording permission gate. The reader-specific
session uses the same internal helpers, avoids the full generic tree cache
and screen recording request, and owns observer resources on one thread.
Native action integration for arbitrary document nodes remains deferred
until stable object identity and authorization are designed.

Apple public references:
- https://developer.apple.com/documentation/applicationservices/axuielement_h
- https://developer.apple.com/documentation/applicationservices/1459345-axuielementsetmessagingtimeout
- https://developer.apple.com/documentation/applicationservices/axattributeconstants_h/miscellaneous_defines
- https://developer.apple.com/documentation/appkit/nsaccessibilityprotocol
- https://developer.apple.com/documentation/avfaudio/avspeechsynthesizer

No independent comparative native performance or functional test has run.
