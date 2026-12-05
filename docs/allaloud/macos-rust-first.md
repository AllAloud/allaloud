# Rust-first macOS architecture — accepted 2026-12-03

Founder decision. AllAloud remains Apache-2.0, using the shared Rust engine
and native adapters. Native baseline f79d7954 / CI 47005887778 is green:
70 unit tests passed, 4 ignored; live AX fixture, 13-node window walk and
speech delegate/interruption passed (stop-to-reported-idle 100 ms).
No physical keyboard, audible output, broad application or VoiceOver
coexistence acceptance is implied.

## Boundary

okur-core owns semantics, commands, virtual and text navigation.
okur-runtime owns shared lifecycle/speech ports. okur-model converts native
objects into shared models. okur-macos owns native event/tap/speech workers,
threading and commands. xa11y-macos remains the single AX acquisition and
exception-containment backend. Keep CF and Objective-C ownership at their
boundaries; do not reinterpret Retained/CF pointers without explicit ownership
and lifetime rules. No separate Swift runtime, C++ engine or browser engine.
No direct raw keystroke logging, secure-input bypass or automatic VoiceOver
disable.

## Framework investigation

Reviewed published objc2 0.6.4 and generated 0.3.2 framework API docs;
AppKit, Foundation, CoreGraphics and core objc2 also checked against cached
crate source. Feature selection and signatures still require actual target
compilation. These are architectural candidates, not all dependencies.

| API family | Selected approach | Evidence / rationale |
|---|---|---|
| objc2-core-graphics | Adopt narrow CGEvent feature now; next port tap ownership, callback and key flags | CGPreflightListenEventAccess, CGEvent::tap_create, CGEventTapCallBack cover public C API. Exact callback ABI, key-up pairing, disabled tap fail-open and CF ownership must be tested. |
| objc2-app-kit | Adopt selectively for NSWorkspace and NSRunningApplication, app lifecycle and accessible settings UI | Public retained foreground app and bundle/PID methods exist. Keep exception handling and verify reconciliation on a GUI session. |
| objc2-foundation | Adopt selectively for NSString, NSArray, notification/observer and delegate payloads | Retained ownership and autoreleasepool; retain main-thread marker. Avoid duplicate generic conversion layers. |
| objc2-avf-audio | Preferred next speech spike: AVSpeechSynthesizer, AVSpeechUtterance, delegate, voice enumeration | AVSpeechSynthesis feature covers APIs. Need main-thread ownership, delegate identity/lifetime, stop and pause/recovery. No Swift needed for these APIs. Existing ObjC bridge stays until native parity and exception safety proven. |
| objc2-core-audio | Deferred, investigate output device and property change notification | AudioObjectGetPropertyData/AddPropertyListener cover hardware properties. AVSpeech handles ordinary TTS output; do not add a custom HAL/audio callback stack merely to use Rust. |
| objc2-application-services | Evaluate narrowly, not a replacement for xa11y | Generated AXUIElement/AXObserver bindings exist. Existing exception-safe AX/CF shim has real correctness rationale; do not bypass it to use a generated binding. |
| core-foundation / objc2-core-foundation | Existing core-foundation for existing CF ownership and run loops; evaluate generated CF bindings where useful | Do not mix ownership conventions or migrate all vendored xa11y just for consistency. |
| Carbon secure input | Retain minimal public native query for now | Confirm actual SDK ABI before direct Rust declaration; never capture/override protected input. |

References:
- https://docs.rs/objc2/0.6.4/objc2/struct.MainThreadMarker.html
- https://docs.rs/objc2/0.6.4/objc2/exception/index.html
- https://docs.rs/objc2-app-kit/0.3.2/objc2_app_kit/struct.NSWorkspace.html
- https://docs.rs/objc2-foundation/0.3.2/objc2_foundation/
- https://docs.rs/objc2-core-graphics/0.3.2/objc2_core_graphics/struct.CGEvent.html
- https://docs.rs/objc2-avf-audio/0.3.2/objc2_avf_audio/struct.AVSpeechSynthesizer.html
- https://docs.rs/objc2-avf-audio/0.3.2/objc2_avf_audio/trait.AVSpeechSynthesizerDelegate.html
- https://docs.rs/objc2-core-audio/0.3.2/objc2_core_audio/fn.AudioObjectAddPropertyListener.html
- https://docs.rs/objc2-application-services/0.3.2/objc2_application_services/

## Exception safety and bridge inventory

objc2 message sending can still encounter Objective-C exceptions; catch-all
converts exceptions into Rust panics, and catch behavior depends on unwind
configuration. Do not enable catch-all as a substitute for returning errors.
No foreign exception or Rust panic may cross a non-unwind callback boundary.
Keep xa11y exception_safe.m for untrusted native CF/AX objects; native.m
currently handles foreground metadata, secure input, CGEventTap, and
AVSpeech synthesis and delegates. Retain tested interop where replacement
would weaken lifetime or error handling. The first migration removes the
C preflight and main-loop-pump wrappers; Rust now holds the main thread
marker and pumps CFRunLoop inside an objc2 autorelease pool. Existing native
speech callbacks stay on the main queue. Objective-C test fixture is not a
production runtime dependency.

## Vosh

See macos-permissive-reuse.md for the pinned BSD-2-Clause review at
3dd234021db86f5186d2b0cf5a7600d0198d6438 (João Santos).
Prioritize evaluating bounded parameterized text reads and observer lifetime
behavior for Rust ports. Do not import its custom Swift executor, unsafe
casts, private HID machinery, or a parallel navigation engine. Existing
observer cleanup and main-thread speech behavior already meet initial
native gates; do not port duplicate components. Any actual source adaptation
must record source file, commit, license text, copyright, changes and tests.
No Vosh code ported in this initial migration, so do not claim reuse or add
a misleading copied-code attribution. No GPL source or source-derived specs.

## Migration gates

1. Initial small direct API migration (this change). Verify native compile,
   signing, AX window/caret/secure fixture and speech-start/stop gates.
2. Rust tap owner with exact C ABI and owned CF source; test allowed keys,
   unrelated pass-through, key pairing, disabled tap and shutdown.
3. AppKit identity and lifecycle, then Rust AVSpeech delegate pilot.
   Preserve callback ordering, bounded queues, main-loop service, emergency
   exit and voice settings. Compare same environment before replacing bridge.
4. Evaluate audio routing/recovery only for demonstrated need, then broader
   text, object, browser and app acceptance. Measure p50/p95/p99 plus misses.
5. Record physical audio/keyboard and VoiceOver coexistence separately.
   Native API timings are not audible latency.

No Swift has a concrete justification at present. A proposed exception must
name the unavailable/unreliable Rust API, alternative tried, reproducible
failure or maintenance burden, scope, safety and build/licensing costs,
and obtain founder approval. Correctness and maintainability outrank LOC.

## Dependency and license review

Initial Cargo additions are target-only objc2 0.6.4 and objc2-core-graphics
0.3.2, with existing core-foundation 0.10. Resolved objc2-encode 4.1.0 and
objc2-core-foundation 0.3.2. No unrelated lockfile version changes. Cargo
metadata declares MIT for objc2 and objc2-encode, Zlib OR Apache-2.0 OR MIT
for the two generated framework crates (choose Apache-2.0). Preserve
upstream license statement and links in the distribution. The upstream
license itself notes uncertainty about generated Apple SDK derivatives;
do not represent this as a legal clearance of Apple SDK redistribution.
No SDK headers or framework binaries are vendored. Confirm all third-party
notices and deployment compatibility before a production release.


## Rust keyboard-tap migration — implementation evidence

The native Rust adapter now owns CGEvent tap creation, CF Mach port and
run-loop source lifetime, event decoding, fail-open command pairing, and
shutdown. The Objective-C tap state, callback and run-loop implementation
are removed. objc2 CoreGraphics and CoreFoundation provide the typed native
objects and retain/release ownership. One private direct C declaration of
CGEventTapCreate deliberately allows a null callback event: the generated
0.3.2 callback signature uses NonNull, whereas disabled notifications must
be handled without dereferencing any event. The existing tiny secure-input
query is retained to preserve SDK Boolean conversion; no protected input
is observed or bypassed.

The explicit command table is the source of truth for the consumed-key
bitset. Rejected commands and their repeats pass through; accepted commands
pair down/up; passive editing keys never consume; unrelated key codes never
enter command dispatch. Secure input clears pairing state before fields are
examined. Disabled notifications stop the tap, without automatically rearming.
The callback is bounded, does not retain events, allocate a log, call AX,
or wait for the engine; Rust panic containment disables the tap. The CF
source is removed and both source and Mach port invalidated before callback
state expires, including ordinary Rust unwinding. Failed shutdown retains
worker handles so the next start cannot overlap an old tap.

New validation:
- Four portable policy regressions (17 total portable adapter tests passed).
- Native unit tests use synthetic in-memory CGEvent objects, never posted;
  validate decoded fields, pairing, secure rejection and null disabled event.
- `macos-lab --tap-smoke` starts a permission-gated listen-only tap, ignores
  every input event, and explicitly shuts down. It emits only a structural
  pass/fail record; it is not physical keyboard/interception acceptance.
- No Swift, new Vosh port, private API, global event injection or new
  dependency family. CoreFoundation feature selection is target-only.
- Native CI of this migration remains required; active interception,
  ordinary application Tab behavior, TCC revocation and VoiceOver coexistence
  still need physical validation. Native speech bridge remains unchanged.


## AppKit migration boundary: preliminary source review

Cached objc2 0.6.4 src/exception.rs distinguishes the explicit exception
feature (exception::catch returns Result) from catch-all (panics after
message-send exceptions). The explicit catch calls a small Objective-C
helper through C-unwind; it does not catch Rust panics, is not suitable
under panic=abort, and documents exceptional failures during exception
memory management. Do not turn catch-all on globally. Candidate for a
small AppKit identity adapter: use narrowly scoped typed NSWorkspace /
NSRunningApplication queries and return only owned PID / allowlist
decisions; test failures and exception handling on native CI before
replacing wrappers. Keep xa11y CF/AX exception guards, including release
and type checks, for potentially malformed provider objects. A full
migration must demonstrate no regression in the already-green 71/71
foreground acquisition fixture. No additional AppKit or exception
dependency is introduced by the keyboard migration.


## Native keyboard test correction and AppKit consolidation

CI 47008719041 at 8a7ad577 passed native strict lint but failed one of
19 okur-macos native unit tests. The failing test built a generic CGEvent
and assumed it supplied keyboard fields, and its closure compared the
entire flags bitmask instead of the real command policy. Commit beb7efad
uses CGEventCreateKeyboardEvent through objc2's test-only feature, distinct
unposted down/up events, direct field assertions and the actual command
matcher. CI 47058117727 passed native lint and the complete native unit-test
step. Live gates are separate; do not infer physical interception success.

The AppKit migration consolidates foreground identity and exact bundle
matching in xa11y-macos/src/app_identity.rs. All four bespoke Objective-C
AppKit wrappers are removed. The typed Rust NSWorkspace and
NSRunningApplication calls are enclosed in explicit objc2::exception::catch
and an autorelease pool, not catch-all; errors, invalid PIDs, disappeared
processes and nonmatches fail closed. Raw application bundle strings are
not exported. The AX foreground reconciliation remains unchanged, and
remote AX/CF exception handling is not replaced. Secure input is checked
both before and after the AppKit text allowlist decision. Existing AX
rechecks remain necessary; a PID/bundle allowlist is not a code-signing
identity or a defense against a malicious impersonating app.

Dependencies: objc2-app-kit 0.3.2, objc2-foundation 0.3.2,
objc2-exception-helper 0.1.1, dispatch2 0.3.1 (transitive). Cached Cargo
metadata and upstream commits were reviewed; the same licensing statement
and SDK caveat apply. No unrelated Cargo.lock changes. Locked offline
metadata resolution for aarch64-apple-darwin passes; this is not a native
compile. Portable adapter 17/17, strict portable Clippy passed. Native
identity tests and synthetic fixture must pass before marking AppKit
migration verified. No Swift or Vosh source added. AVSpeech and Carbon
secure-input query remain in native.m.


## Verified keyboard baseline and Rust speech pilot

CI 47058117727 at beb7efad was fully green: 76 native unit tests passed,
four ignored; 73/73 AX snapshots, 13 window controls, secure redaction,
caret and selection passed; listen-only tap lifecycle passed without
reading input; speech stop to reported idle 116 ms (not audible latency).
AppKit CI 47058798389 compiled and linted but a unit test assumed a command
line process had a LaunchServices PID. The API documents -1 for apps
without a PID. e6fe24e6 corrects the test, while the bundled synthetic
fixture remains the positive identity test. CI 47060178600 passed native
lint and unit tests; live evidence pending at this checkpoint.

The opt-in ALLALOUD_MAC_RUST_SPEECH=1 backend implements AVSpeechSynthesizer
and its delegate in Rust through objc2-avf-audio 0.3.2 (AVSpeechSynthesis
feature). Published crate provenance: objc2 commit
7b1abfd750a2cacaea71d6a56ecfb83cb7de560b. No Swift, new engine semantics,
or CoreAudio HAL dependency. The existing worker, queue, speech port,
mark API, and stop/pause/resume contracts are shared by both backends.
Existing Objective-C backend remains default.

Native synthesizer and retained utterance objects live exclusively in a
main-thread-local session. The Rust-defined AnyThread delegate holds a
mutex of scalar identity/mark state only. Old callbacks cannot advance
a different current utterance; native operations never execute under the
delegate mutex. Main-thread dispatch uses dispatch2, explicit objc2
exception::catch, and Rust panic containment. Worker response wait is
bounded to two seconds; queued operations can be cancelled before start.
Session ownership token prevents stale work or cleanup from targeting
a different session. Already executing Apple APIs cannot be cancelled;
a genuinely wedged main thread remains a recovery limitation. Cleanup
is ordered on the main queue, plus explicit shutdown at main-loop exit.
The pilot currently uses the system-default voice, as does the bridge.

CI runs both backends with the same three ordered marks and interruption
test. The added stale-callback regression is native-only. Native
compilation and both speech runs are required before promotion; real
audible, pause/resume, voice enumeration and coexistence acceptance
remain separate. Dependency resolution for ARM64, 17 portable adapter
tests and strict portable lint passed. No unrelated lockfile changes.
