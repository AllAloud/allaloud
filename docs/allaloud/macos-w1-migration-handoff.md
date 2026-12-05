# W1-MAC initial integration checkpoint

Baseline: 5575fab4de65464d0c393ae6d1d2ac6b837b1c58.
Reviewed pilot: 252eb385489e84b4362fda20e24b338dd0dd16f5.
Reconciliation merge: 9df785ca566afd79ee9342db9f1cfe7bd7be1fcc.
The design and specification retain D0's canonical additions. The tasks
retain W0's historical checked items and D0's unchecked acceptance gates.
Prior evidence remains historical and is not reclassified as W1 qualification.

Default keyboard route now negotiates SharedHookMode::Passive and accepts
the exclusive InputOwner through KeyboardHook::start_shared on the
native tap thread. It does not inspect event fields, suppress keys, offer
NativeInput, dispatch legacy callbacks, or maintain a second command
queue. Startup refuses the legacy callback contract. Tap termination
retires the owner; unexpected termination signals runtime failure.
LegacyMacKeyboard remains separate historical implementation, never a
fallback in the migrated path. Actual native disposition, paired physical
input and typed focus are not qualified.

D0 review: the reconciliation includes the pilot's existing shared
workspace membership, lockfile, crate-layer declarations and host CLI
changes, with no new unilateral shared interface edits. Review those
merged changes before integration. In particular the historical shared
startup banner in crates/okur/src/macos.rs still lists legacy shortcuts;
replace it with accurate passive status and independent stop guidance.
The native launcher and package README now identify passive-only behavior.
The legacy freshness/epoch constructor arguments are intentionally unused
by the new keyboard path; D0 can simplify the shared wiring later.

Open: typed AX ingress, independently witnessed native authority,
NativeOwner requests, foreground resynchronization, secure-input and
provider recovery migration, W2 publication fencing, physical keyboard,
VoiceOver coexistence, acoustic and full-reader performance qualification.
Do not enable TypedFocus or distribute as a daily-use product.
No new shared semantic registry, contract, scheduler or dependency.
Native and workspace CI must qualify the exact migration commit; prior
pilot run 47190383585 cannot substitute for this.

## Checkpoint 2 — native startup and protected acquisition

Initial native CI 47583623263 failed at host compilation: the pilot
macOS System::serve returned unit while the accepted common host
expects Result<(), String>. The Mac-specific compatibility fix is
e2b5a8087c12424f9047d745c5e5ea4081ffe890, for explicit D0 review;
the shared host contract remains unchanged. Signal listeners are
registered before startup succeeds and the misleading legacy chord
banner is replaced by passive status.

Native acquisition guard commit:
0de326af117afea8d302fc40140b7b893fdaa681.
Check permission/secure input before focus payload acquisition,
guard bounded text and window reads, and recheck before publication.
Protected focus and permission loss use C1 content-free invalidation;
the worker terminates, rather than silently continuing with old authority.
This is a conservative interim policy, not full protected-context
recovery or W2 output fencing. The fixture recovery scenario now
requires synthetic policy denial, old lease rejection and independent
reacquisition before the original two-process recovery test. The
classifier rejects missing denial evidence. No actual TCC revocation,
physical input or acoustic qualification is implied.

Portable classifier tests 6/6; strict OpenSpec 29/29; formatting and
whitespace checks pass. Hosted OpenSpec 47583636287 passed at 0e2b98cc;
workspace CI 47583633832 included a Windows failure and native Mac
failure, with other jobs still running at this checkpoint. Requalify
the new exact revision. Native typed AX ingress and independently
verified process/window/object identities remain open. The existing
event source still uses the compatibility event route, not a qualified
typed capture route. No active interception enabled.
