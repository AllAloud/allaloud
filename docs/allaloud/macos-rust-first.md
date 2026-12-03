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
