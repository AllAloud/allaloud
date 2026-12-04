# W1 command commitment, accounting and recovery audit

## Linearization and ownership

InputOwner is exclusive on the actual callback owner. Initial physical
downs first receive a native-owned pair slot; an unknown, reserved,
injected, uncertain, stale, busy or full disposition stays native. A
successful semantic down must first resolve the immutable profile under
the admission state try-lock, check witness equality, reserve a command
slot invisibly, and recheck route readiness and original authority.
The same state lock freezes preparation/snapshot and binding/profile
revision until publication. No native/engine/output operation is under
this lock. A local modifier has no semantic command reservation; it
still needs original authority and qualified native local semantics.

The final readiness sample begins the successful commit validation.
C1 then samples the original activation token and checks monotonic
foreground generation, closed state, document epoch and both original
deadlines. W1 checks sleep, exact even resync ticket, exact output word,
and activation again. If all succeed, the original authority was valid
at the readiness sample: a changed generation/document/output/resync
cannot return to the old value, expiry cannot move backwards, and a
sleep/resume or disarm cannot rearm the same token. Readiness may pause
transiently; a changed published generation or browse/clock capability
disarms the old token. A successful sample before a concurrent pause or
revocation wins only that original logical commitment. No claim that
the OS suppression or native invocation is atomic with it.

After the final validation, every step is infallible: set the reserved
pair to reader ownership, update its non-wrapping ID, publish the reserved
command (or immediate terminal for local bypass), release state lock,
signal the reducer and return ConsumeCommand. No late authority check
can convert it to Pass. Failure before commitment drops the reservation
and leaves the pair native. Repeat uses the same pair, a separate invisible
reservation and final revalidation; only a fresh same-context heartbeat
can supply its own intent, never rebind the original down. Failed repeat
does not release original ownership. Key-up and pair drain remain local
even when the original command is stale. Lost native pairing/suppression
is reported, not guessed or repaired by synthetic input.

Reducer admission and C1 native dispatch independently recheck original
authority. Native dispatch/cancellation linearize at the C1 token; the
actual native effect may occur afterwards. An independently observed
effect is distinct from a receipt or speech submission. W2 owns final
output admission and tagged callback fencing. Ordinary output or
foreground revocation after logical commitment cancels not-yet-entered
work; it never changes physical disposition. An already entered
operation may be unresolved, not falsely canceled. C1 legacy conflict
quarantine remains conservative.

## Stalled shutdown inventory

At stop: independent emergency path revokes authority and requests
native hook shutdown, then bounded reducer grace (50 ms in host).
After grace, shutdown_inventory cancels only Ready entries, drains
already-terminal entries and snapshots every still-running command.
RunningPhase distinguishes reducer entry, semantic execution,
native submission, and linked native request. Linked entries expose
provider/request/operation; C1 reports pending, logical dispatch in
flight, terminal, or unresolved when lock/evidence unavailable. These
are nonterminal observations at snapshot time, not inferred effect.

No slot is freed merely because a reducer is stalled. The running work
token alone settles the terminal; a late finish or drop after shutdown
enables unique drain via the same ledger and observer. A dropped
already-entered semantic operation is conservatively Unknown; native
dispatch cancellation/return follows existing C1 exact receipt/effect
rules and retains native charges until actual return. A known observed
effect is not undone by abandonment. The exact invariant (under state
lock) is committed = drained + ready + running + terminal.
Reservations are invisible; canceled/uncommitted ID gaps are not
commits. Unresolved shutdown observations may precede late terminal
observations of the same ID; count them separately, not as two terminals.
The bounded snapshot contains at most 64 structural records, no content.
A trusted observer must remain bounded/nonblocking; its execution is
outside the ledger lock.

A permanently blocked foreign call or killed process cannot guarantee
a later terminal, durable delivery of diagnostics, physical release or
acoustic silence. Host logs unresolved IDs and structural counts before
returning; external supervision/independent fixture journal must record
process death and unresolved effect, never invent completion or retry.
No durable crash journal or forcibly interruptible native call is
claimed. Do not reuse a compromised session.

## Availability and qualification

Ordinary resynchronization serializes a changed C1 group with idle
reducer state while commands are disarmed. A busy reduction yields Busy,
not terminal retirement; only after independently reacquiring and
publishing changed authority may fresh preparation arm. Preserve the
250 ms health bound. Never keep stale authority alive to wait for a
stalled worker. Terminal retirement requires a new runtime and new
native ownership as described in the canonical handoff.

Synthetic coverage includes 1,000 foreground transitions with 100
deliberately injected active-reduction conflicts, successful retry
and no terminal retirement; actual blocked existing-engine reducer
resync and shutdown, past grace late settlement; native in-flight
action shutdown; original token, document and output changes, sleep/
resume, profile/lease/witness, lane capacity, emergency pre/post commit.
These are portable deterministic tests, not measurements of the
frequency of real application switching, hook removal or speech.
The native agents must measure normal disarm/resync/terminal retirement
rates, actual unhook/drain, recovery times and incumbent-reader
coexistence; W2 must qualify final cancellation and acoustic behavior.
