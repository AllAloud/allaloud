# macOS, extensions and BlindBase feasibility

## Native macOS
Strong feasibility for basic desktop navigation; high uncertainty for JAWS-like
virtual document and professional application parity. Existing xa11y-macos
contains AX reads/actions, input and exception-safe bridge. The shared model's
web pivot and host ports reduce work; no okur-macos driver currently dispatched
(main.rs:5-8). Reuse core behavior, not Windows ABI. Apple AXUIElement APIs can
return cannot-complete/unresponsive errors; AXObserver registers notifications
per target. References:
- https://developer.apple.com/documentation/applicationservices/axuielement_h
- https://developer.apple.com/documentation/applicationservices/1462089-axobserveraddnotification
- https://support.apple.com/guide/mac-help/allow-accessibility-apps-to-access-your-mac-mh43185/mac
- https://github.com/TurnOver-For-Mac/turnover (alternative reader advertises
  Windows-style keys and macOS 14+; architecture/licensing not audited)
- https://github.com/Choominator/Vosh (native accessibility consumer, concurrency cautions)
Study these as design references only; no code copying or license assumption.

Vertical slice after approval:
1. Permission preflight, explicit denial guidance, stable bundle identity.
2. AX focused app/element snapshot and observer lifecycle; bounded AX timeout;
   translate names/roles through model.
3. Native speech adapter (evaluate AVSpeechSynthesizer/NSSpeechSynthesizer),
   interruption, voice selection and failure notification.
4. CGEventTap on dedicated runloop: only agreed chords consumed, no blocking AX
   calls in callback; tap disabled recovery, fail-open and emergency stop.
5. Focus read, next/previous basic control, native action; preserve OS shortcut
   semantics (Cmd vs Ctrl, Insert/CapsLock availability). No secure-input bypass.
6. Stop removes observers/taps and restores keyboard; verify VoiceOver coexistence
   with independent fallback. Then browser AX tree/text markers, text selection,
   native settings, application-specific actions and localization.
7. Apple Silicon CI compile/tests; real macOS TCC, event taps, browser AX,
   secure input, speech and signing/notarization manually verified. Do not claim
   access at login/lock or elevated/security-sensitive screens.

## Extension SDK
Existing core application behavior and upstream docs/references/extension-sdk-*
are valuable starting points, not stable extension contracts. Inventory app
dispatch and settings before extracting extension points. Prefer declarative
versioned profiles for app identity, role normalization, announcement templates,
keyboard bindings with conflict resolution. Test recorded synthetic event replay.
Only later evaluate capability-scoped WASM/scripting with memory/time limits,
explicit grants, no default network/filesystem/raw key stream, opt-in install,
revocation and kill switch; version handshake and fail-open on crash. Never put
mandatory inference or network on basic keyboard/speech path. Local MCP should
be read-only by default, restricted to allowlisted app and redacted data; actions
explicit, no password/secure field capture or unrestricted keyboard injection.
No SDK implementation or external code reuse in this audit.

## BlindBase lab
Owner observed ARM64 working in BlindBase (historical). Tauri webview is useful
for testing native focus/ARIA live regions across platforms and chess-specific
announcements. Do not modify or expose private BlindBase repo. Use a synthetic
public fixture with board, notation, menus, dialogs, settings, changing ARIA
announcements, rapid move and focus events; test actual app separately on
authorized local environment with nonpersonal games. Pin version and expected
semantic announcements, test stability and latency, record platform and reader
commit. Future extension can be developed as an isolated opt-in profile.
