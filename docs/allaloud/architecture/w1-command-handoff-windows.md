# W1-WINDOWS — native migration handoff

The [current shared runtime contract](w1-command-runtime-handoff.md) is
normative; use the [command inventory](command-migration-inventory.json)
for actual route availability, not binding presence.

Depends on D0 integration of W1-COMMAND. Start from the accepted integrated
branch, not this worktree or main. Keep the inherited Windows path selectable
as rollback; no claim of native qualification from the portable runtime.

## Implementation sequence

1. Inspect okur-windows/src/hook/windows.rs, key_input.rs,
   events/windows.rs and actions.rs. Implement KeyboardHook::start_shared
   with one InputOwner moved into the actual WH_KEYBOARD_LL callback owner.
   Select Passive first. Do not call the old synchronous engine callback
   in shared mode. Remove the legacy busy-engine swallow policy from the
   migrated path; do not silently use it on fallback.
2. Use actual keyboard scan/extended/virtual key identity and left/right
   distinction in PhysicalKey; only set device when the native source really
   supplies a reliable device identity. If indistinguishable simultaneous
   keys or missed transitions compromise pairing, report loss and stop.
   Classify injected flags, OS-reserved combinations, AltGr, layout,
   composition and context transitions independently. Pass unknown
   authority. Do not fetch UIA/IA2, call COM, allocate diagnostics or wait
   in the callback. Use InputOwner::offer; CallNextHookEx on Pass and
   suppress only ConsumeLocal/ConsumeCommand. A returned decision is not
   independent evidence of actual application input delivery.
3. Off hook, independently resolve current foreground/window/process,
   UIA or IA2 provider incarnation, focus, document, object revision,
   permission, sensitivity and editability. Publish the C1 group and source
   using the original live generation. For input witness, observe actual
   foreground and focus changes, desktop/secure transition, composition
   state and keyboard layout before trusting new keyboard context. Advance
   input epoch/disarm before an address-bar shortcut or native edit transition
   can race delayed accessibility focus. Begin preparation before resolution;
   use current reducer readiness, W2 epoch and the short lease. Unknown
   IME/edit/secure state is not ordinary browse authority. Do not infer
   protection from window text or log key content.
4. Preserve native-owned downs/repeats/ups across disarm and resume. Report
   suppression loss rather than manufacture a key-up or reinject a key.
   Handle Insert/CapsLock/ScrollLock standalone classification using
   separately qualified local OS semantics. Respect left/right and external
   keyboard identity limits. Explicit application profile scope is provider
   and process incarnation, never window title or PID alone.
5. Register the NativeOwner on the actual UIA/IA2 owner thread for each
   provider lifetime. Install a nonblocking owner-loop waker, discover
   pending entries, resolve original object/revision and capability
   immediately before query_command/action. Use measured role/name facts
   from registered sources. For Activate only independently observed effect
   evidence makes success; HRESULT or a successful COM call is a receipt,
   not an effect. No arbitrary native action fallback, new target, or retry.
   Provider loss invalidates outstanding original authority; retire the
   instance and re-register new identity when appropriate.
6. Only after W2 is connected and qualification permits it, select TypedFocus
   and run_with_shared_focus_output. Attest scalar role/name or default
   activation capability separately; explicit Activate binding is opt-in.
   Existing native editing remains native. There is no qualified live browse
   route yet; expand reducer routes through D0 rather than executing legacy
   commands from the hook.
7. Provide independent emergency keyboard/control-pipe and OS unhook path.
   EmergencyControl::stop is independent of normal command capacity;
   native removal and application delivery must be independently confirmed.
   Do not disable incumbent JAWS/NVDA. On unknown pairing or failed removal,
   stop the session and require a fresh native owner/session.

## Foreground transitions and recovery

Follow resynchronize_foreground for routine ordinary changed authority:
disarm on detection, pause old native capture, revoke old W2 output,
resolve independently, publish only at C1 quiescence, reacquire on Busy.
Initial publication/unchanged healthy heartbeat uses publish_live_contexts.
Never revive a retired session; independently remove and drain native
ownership and cancel W2 before a fresh runtime/session. Measure real
disarm, resynchronization, terminal retirement and recovery rates. Keep
incumbent reader and ordinary application input available. Candidate
profile bindings do not authorize deferred commands. Live interception
requires full W2 origin-fenced output/capture migration; no mixed mode.

## Evidence and qualification

Use the existing Windows lab validator tests/windows/migration_evidence.py.
Subscribe to TerminalObserver with bounded, nonblocking, content-free
recording. Normalize through LabCommandEvidence with actual registered
source and independently correlated fixture journal IDs. Preserve exact SHA,
scenario/provider, run ID/attempt and independent plan. Do not fabricate
effects, count speech submission as sound, or normalize a passed protected
key into a committed command. Report native delivery and physical unhook
timing separately from portable shared timings.

Run Windows x64 and ARM64 independently: KEY-01/02/03/05/CTX/PROFILE and
ADDR (Edge and Chrome delayed address-bar h123, then a real heading
navigation only when a live browse route is qualified); AltGr, dead keys,
CJK IME, password/secure desktop, two-sided modifiers, full lanes, stalled
provider, app A-B-A, layout/profile changes, missed releases, incumbent
reader, sleep/one-shot/emergency. KEY-04 pointer/touch is separate and not
enabled by this implementation. Use exact acceptance.md source obligations.
Do not promote partial or unsupported cases to pass.

Compile-checked example: crates/okur-runtime/examples/shared_command_adapter.rs
(windows_callback, prepare, connect_native_loop, service_query,
service_action, native_suppression_failed). Shared interfaces are frozen
for this wave as described in w1-command-runtime-handoff.md; WH_KEYBOARD_LL
translation, COM resolution, native pairing and removal are Windows-owned.
