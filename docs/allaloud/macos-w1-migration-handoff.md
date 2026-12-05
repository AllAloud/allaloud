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

## Checkpoint 3 — exact native evidence and structural scope translation

Hosted native ARM64 run 47584219029 succeeded at
4ead300458d3b846a32bfdc275965ca949f62164. Diagnostic artifact
15960165156 was downloaded and inspected on aiserver: all 11 synthetic
capability rows PASS; physical keyboard, acoustics, application
compatibility and VoiceOver NOT RUN. Guarded capture denial, first lease,
old lease retirement, independent process exit and replacement lease
all passed. Reported old lease retirement 119 ms, new acquisition 217 ms
within the synthetic scenario. macOS 15.8.2 (24H232), Xcode 16.4,
Rust 1.99.0, ARM64. Development package artifact 15959758349.
These are not full reader or physical recovery latency measurements.
Hosted OpenSpec 47584221196 passed. Workspace CI 47584218989 passed
all executed jobs except Windows source gate: inherited Mac pilot tests
contained seven unwrap/expect and thirteen panic macro calls. No Windows
native behavior failure was reached in this gate.

8771c7776e19775ed7b463ac368d7796f9937c2b removes those forbidden
test calls while retaining failure assertions, including independent
unexpected dispatch checks. Local Mac source scan found zero violations.

62313a3810c2677f6fc4fc355c5195b6dacb6de2 adds native process lifetime
evidence (NSRunningApplication launchDate through a narrow exception-safe
shim), rejects changed observed lifetimes and exposes a revalidated
structural anchor only with positive lifetime and window-owner evidence.
The owner-local FocusScope translates these observations into opaque
C0 process, window and focus identities, rejects missing/regressing
anchors and permanently retires its provider on invalid evidence.
Three portable unit tests cover these invariants; native recovery fixture
now requires shared scope evidence across denial and distinct-PID
restart. No raw native launch timestamps exported. Same-PID reuse is
not physically qualified. No synthetic object or revision identity is
invented. New tests must pass hosted CI before qualification.

This is structural scope translation, not C1 EventSink authority,
NativeOwner registration, or typed live event delivery. The fixture
does not publish to C1, and the runtime still uses compatibility events.
Actual output revocation, live foreground resynchronization, independent
sensitivity/editability facts and owner request servicing remain open.
No active keyboard interception or new shared interface changes.
