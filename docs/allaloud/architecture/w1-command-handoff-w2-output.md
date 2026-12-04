# W2-OUTPUT — command-origin and availability integration

The [current shared runtime contract](w1-command-runtime-handoff.md) is
normative; use the [command inventory](command-migration-inventory.json)
for actual route availability, not binding presence.

The shared command owner does not implement W2's output scheduler. The
existing legacy speech thread is not an origin-fenced replacement for W2.
Use the explicit SharedFocusOutput port in host::run_with_shared_focus_output.

## Contract

- attach receives the existing CommandAdmission. Publish actual selected
  modality health with OutputState { epoch, availability } via
  publish_output_state; monotonically increase the epoch on any health,
  selection, deliberate mute, loss or recovery change. Unknown at start
  cannot arm. The short immutable eligibility snapshot binds this epoch
  and its own expiry; do not keep extending availability without independent
  health evidence. W2 owns active output lease/health monitoring.
- Usable means at least one actually selected, usable feedback modality.
  MutedWithoutAlternative is deliberate mute, not a provider fault;
  Unavailable is no usable feedback, Unknown is insufficient evidence.
  A verified selected Braille modality may preserve usability without
  speech. Do not fake availability from configured-but-unconnected devices,
  a queued utterance, or mere synthesis-provider existence.
- The focus route submits borrowed role/name ProviderFacts via submit with
  CommandOutputOrigin. Store only budgeted necessary data; never log raw
  protected or ordinary content as diagnostics. This is partial scalar
  focus reading, not full state/value/context announcement. Original
  command_id, scope(), generation(), output_epoch() and is_current()
  remain tied to the original activation and never refresh from new focus.
  Submission means bounded semantic acceptance only, not audible output.
- W2 must reserve bounded output capacity before acceptance, enforce its
  own immutable output lease and epoch, and fence final publication against
  original command/scope/revision and cancellation. is_current is a
  validation sample, not a transaction lock: a concurrent revocation can
  occur after it returns. Coordinate the final output commit fence with D0
  rather than treating a pre-check as an irrevocable permission to speak.
  Tag each native output and callback with original command/output ID and
  epoch; reject stale callbacks after cancellation, replacement, loss or
  session retirement. Prevent stale content from speaking in another app.
- Independent interrupt/stop must operate without the engine, regular
  speech queue or blocked provider. Connect EmergencyControl and actual
  modality cancellation; physical native unhook and acoustic stop are
  separately measured. Deliberate mute and no usable feedback disarm new
  ownership but must not silence the independent recovery mechanism.
  Recovery publishes a fresh epoch and requires fresh native preparation;
  do not implicitly rearm.
- Existing C1 native-action results are independent of W2: action receipt
  is not observed effect, and neither is evidence of audible output.
  Unknown effect cannot be retried. Do not claim full keyboard or speech
  migration from the scalar/action pilot. W2 must implement the real output
  port and qualify cancellation/replacement, no selected modality,
  deliberate mute, stalled provider, Braille coexistence, tagged stale
  callback, emergency stop and actual acoustics with independent evidence.

The command owner preserves terminal identity and releases query
reservations when the bounded consumer returns. W2 owns all subsequent
output reservations and final outcome evidence. Keep one semantic engine
and one command ledger; do not introduce an independent command queue.

The exhaustive Command::output_policy_intent interface is the shared
selector for nine W2 policy operations. It does not activate them. The
155 detached routes require origin-fenced document/text integration before
live use. During cooperative foreground resynchronization revoke old output
and pause capture before C1 publication; Busy is not permission to renew
old output. Physical recovery and fresh-session replacement require
independent cancellation. No mixed legacy/typed production configuration.
