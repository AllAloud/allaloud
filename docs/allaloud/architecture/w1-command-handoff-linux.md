# W1-LINUX — capability-gated native migration handoff

The [current shared runtime contract](w1-command-runtime-handoff.md) is
normative; use the [command inventory](command-migration-inventory.json)
for actual route availability, not binding presence.

Start after D0 accepts W1-COMMAND. Scope is okur-linux and okur-linux-model;
do not change shared command semantics unilaterally. X11 active
interception requires actual qualification. Wayland is not an active
global-key capture capability in this wave.

## Implementation sequence

1. Inspect okur-linux/src/keyboard.rs, events.rs and actions.rs. On the
   actual X11 owner thread implement KeyboardHook::start_shared with one
   InputOwner; select Passive before qualification. Do not dispatch the
   inherited blocking engine callback in shared mode. Determine native grab
   and replay/suppression capability from actual environment, not merely a
   session-type string. Fail open where capture is not supported.
2. Map native keycode, device and side where independently identifiable,
   actual repeat/release and injected/unknown provenance; classify XKB
   modifier/layout and AltGr, OS shortcuts, XIM/IBus/Fcitx composition and
   focus context transitions. If device/side or provenance cannot be known,
   do not pretend certainty. No AT-SPI/DBus provider work, text logging
   or waits on the native callback. InputOwner::offer determines disposition;
   use qualified native replay/forwarding on Pass without synthesizing
   uncertain input. Report lost suppression/grab/pairing and stop.
3. Off hook independently resolve actual foreground/focus and provider
   instance (AT-SPI bus/object lifetime and scope), permissions, protected
   and editable state, revision and composition. Publish C1 contexts and
   registered sources. Advance input witness and disarm on transitions
   before delayed AT-SPI events can authorize stale browse behavior.
   Begin preparation before acquisition; require original lease, matching
   witness, current reducer readiness and W2 epoch. Unknown secure or
   composition state is not positive authority.
4. Maintain whole down/repeat/up ownership across normal disarm. Keep
   modifiers native unless separately qualified local behavior is
   available. Never inject a missing release. Sleep/bypass preserve
   whole physical sequences. EmergencyControl::stop must independently
   release native grabs and leave application input usable; do not disable
   Orca or another incumbent. On pairing uncertainty require fresh session.
5. Register actual AT-SPI owner thread per provider lifetime, owner-loop
   waker, and drain pending_command_request. Resolve original object and
   revision before query_command/action; provide actual registered source,
   measured scalar facts and independent action effect. A successful
   DBus response alone is not evidence. Retire lost bus/provider identity;
   no retry/re-target. Use the one C1 ledger, never a separate queue.
6. Connect actual W2 port; opt into TypedFocus only after qualification.
   Live browse route is not enabled. On Wayland or unqualified X11,
   remain passive/unsupported and retain native application input.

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

Record exact SHA, provider, display/compositor environment and independent
application effects. On qualified X11 run native KEY-01/02/03/05/CTX/PROFILE
and equivalent ADDR only if supported; test repeat and two-sided modifiers,
keyboard layout/AltGr/dead keys/IME, protected and native edit, stale
A-B-A and provider loss, saturation/stall, grab loss, Orca coexistence,
sleep/bypass and independent ungrab. KEY-04 and Wayland remain separate
unsupported capabilities, not passed tests. Actual latency, physical
recovery and acoustic results require independent evidence; portable timing
is not sufficient. Fall back to passive when uncertain.

Compile-checked pattern: crates/okur-runtime/examples/shared_command_adapter.rs
(x11_callback, prepare, connect_native_loop, service_query, service_action,
native_suppression_failed). Shared contract: w1-command-runtime-handoff.md.
X11 ownership/grabs, AT-SPI provider resolution and native security are
Linux-specific. No parallel semantic queue.
