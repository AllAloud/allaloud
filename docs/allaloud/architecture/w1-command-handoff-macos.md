# W1-MAC — native migration handoff

The [current shared runtime contract](w1-command-runtime-handoff.md) is
normative; use the [command inventory](command-migration-inventory.json)
for actual route availability, not binding presence.

After D0 accepts the shared implementation, reconcile the existing pilot
252eb385489e84b4362fda20e24b338dd0dd16f5 (reviewed read-only) onto the
integrated baseline in your dedicated worktree. Preserve the tested AX
acquisition and macOS-specific behavior; do not transplant another queue.

## Implementation sequence

1. Inspect okur-macos/src/tap.rs, tap_policy.rs, keyboard.rs,
   events.rs and actions.rs. Replace the pilot's separate command ingress
   and bitmask pairing policy in the migrated path with KeyboardHook
   start_shared and the exclusive InputOwner on the actual CGEventTap owner.
   Begin in Passive/listen-only mode. Do not run a second semantic engine
   or keep the old queue as a fallback for accepted commands.
2. Translate CGEvent keycode, down/up/flagsChanged and actual repeat,
   left/right modifier and device data when reliable, into NativeInput.
   Keycode is a physical identity, not a Unicode character. Do not guess
   device identity, Fn or modifier remapping; ambiguous sequences remain
   native or cause loss-of-pairing recovery. Classify system/VoiceOver
   shortcuts, injected input, secure input and layout/IME transitions.
   The tap callback must not synchronously call AX or wait on another
   thread, and must never log text. Call offer; pass the original event
   or suppress as the decision requests. Report actual disabled-tap or
   suppression failure, not a synthesized release.
3. Off tap, use actual active application/window/focus, AX permissions,
   provider lifetime, independently obtained ordinary/noneditable context
   and revision; observe input source, secure input and IME state before
   granting authority. Advance witness epoch/disarm on relevant native
   transitions before delayed AX notifications. Begin preparation before
   acquisition; publish C1 contexts, register sources and obtain matching
   lease. A reenabled tap is not permission to rearm. Unknown secure/IME
   state and unavailable AX pass. Tap-disabled/timeouts with lost pairing
   demand fresh owner/session, not clearing an ownership bitmask.
4. Keep passed and owned pairs consistent; use modifier release
   classification only for separately proven native CapsLock/reader
   modifier behavior. No modifier reinjection. MacNativeCandidate is a
   68-ID logical candidate map, not a complete Mac profile; map a deliberately qualified reader modifier
   without overriding system Command/Option or VoiceOver. Do not assert
   hardware equivalence from the candidate table.
5. Register the C1 NativeOwner on the actual AX owner thread/run loop for
   each provider lifetime; signal its loop using the registered waker.
   Discover pending entries, independently resolve original target and
   revision, acquire budgeted role/name facts with actual registered source.
   For explicit Activate, qualify the actual AX action and independently
   observe the effect. AX success alone does not count. Provider or
   permission loss revokes the instance; no request retry/re-target.
6. Connect W2 and select TypedFocus only when the above guarantees hold.
   Live browse remains unqualified. EmergencyControl::stop is independent;
   native tap removal, physical release/drain and preserving incumbent
   VoiceOver are your explicit responsibilities. Test permission recovery
   without automatic rearming or forcibly disabling another reader.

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

## Qualification

Use independent native fixture input/effect observation and exact provider,
run identity and SHA. Test native KEY-01/02/03/05/CTX/PROFILE and equivalent
ADDR where supported, plus Hebrew/English input sources, dead keys,
Japanese composition, system/VoiceOver conflicts, external keyboard,
secure input, AX revocation, tap timeout, saturation, sleep/bypass/stop,
app A-B-A and rearm. KEY-04 pointer/alternate gesture and touch remain
separate capabilities; do not claim them. Keep TO/NV source obligations
separate and measure actual callback and physical recovery latency. No
acoustic/tactile claim from successful speech submission. Roll back to
passive/previous qualified pilot if safety cannot be established.

Compile-checked pattern: crates/okur-runtime/examples/shared_command_adapter.rs
(macos_callback, prepare, connect_native_loop, service_query, service_action,
native_suppression_failed). Shared contracts in w1-command-runtime-handoff.md
remain fixed; AX/CGEventTap acquisition, identity, permission, suppression
and recovery are macOS-specific.
