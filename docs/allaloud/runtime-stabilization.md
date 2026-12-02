# Runtime stabilization checkpoint — 2026-12-03

Branch: openspec/stabilize-windows-baseline; base 441906e1. This is a partial
implementation, not native acceptance or a production-safety certification.
The inherited corpus, parity expectations and platform trait signatures are
unchanged. No macOS implementation changes or Windows lab workflow edits.

## Findings and controls

| Finding | Source and intervention | Evidence / outstanding work |
|---|---|---|
| F04 | runtime events.rs, host.rs: live ingress 256, speech marks 64, exit one slot, page-build budget four including pending results | Portable saturation and generation tests; on overload fail closed for reader state and fail open for new keys, rather than silently dropping essential events. No native soak or capacity calibration. |
| F04 speech | runtime speech/thread.rs: 512 requests, bounded startup wait, bounded batch draining, worker health | Portable tests; queued speech and native provider interruption still need investigation. |
| F05 | runtime host.rs, Windows events/windows.rs and event_capture.rs: listener before hook, registration handshake, periodic health checks, fault exit | Source and portable tests. WinEvent readiness requires foreground and focus coverage; optional UIA registrations still logged separately. Native fault injection pending. |
| F12 | Windows hook/windows.rs: startup timeout, message queue before readiness, failed reinstall/pump ends worker, bounded join, nonblocking cleanup, panic guard at callback | Native compilation and hook safety tests pending. Reader chords retain old transient-contention policy. |
| F12 | okur/src/run.rs: system stop on startup error, runtime fault produces nonzero exit | Existing external control pipe is retained, not proven independent of every runtime stall. Need external watchdog/escape and multiple-instance native qualification. |
| F13 | Linux events.rs and keyboard.rs: liveness reflects thread completion | Native Linux hook shutdown and provider stalls remain unqualified. |
| F04 stale | runtime host.rs rejects older document-build generations, Windows events/windows.rs checks foreground after capture | Does not provide complete source-side window/focus epochs; same-window navigation and queued focus races remain. |
| F11/F16 | Existing diagnostics may contain user content; native COM, UIA/IA2 and hook boundaries remain | Synthetic fixtures only for shared logs. Secure-field redaction and dependency advisories not completed. |

## Queue and lifecycle inventory

The changed host ingress and speech requests deliberately fault on capacity
exhaustion; this avoids silently deleting a focus, command response or speech
request. Shutdown is separately signalled. Overflow is a stop policy, not
normal event coalescing or automatic recovery. Capacities are provisional item
counts, not byte or native-memory limits. Standalone EventSink::new consumers
retain their compatibility unbounded channel.

Further source-confirmed boundaries requiring policy review: runtime
settings_file.rs (settings writes), ui_host.rs (IPC), logging.rs and host.rs
(console output); Windows actions.rs (normal and bulk action requests),
events/windows.rs (page requests), event_capture.rs (UIA focus/selection/live
regions/window-opened/notification/deferred collections), OneCore command
queue; Linux actions and page/field workers; core retire.rs. Distinguish
one-shot completion channels from sustained producers. Existing Windows
refresh settling coalesces some requests, but cannot establish a bound on
the waiting queue when a provider is stuck. Blocking COM and AT-SPI calls,
provider memory, nested native queues, and full keyboard callback latency
are not bounded by this patch. Linux joins may block. No new thread is
assumed safely cancellable merely because its Rust handle was dropped.

## Focused FFI review

Windows hook/windows.rs: low-level callback pointer is checked for null and
negative hook code before interpreting the native structure; Rust panics
are caught at the outer callback boundary, with pass-through and a quit
request. Pointer validity/lifetime still depends on Windows' callback
contract. Message loop checks error separately from normal quit; readiness
now follows message-queue creation. A timeout/failed post or unresponsive
native callback is not proof the hook actually uninstalled. Native COM
initialization/uninitialization balance, MtaElement Send assumptions,
provider object lifetimes, callback reentrancy and process/desktop security
require a broader review. No new unsafe trait implementation introduced.
No exhaustive unsafe audit or security assurance is claimed.

## Measurements and reproducibility

Linux aiserver, Rust 1.99, cargo test dev profile; 10,000 small synthetic
Focus events, receiver deliberately paused, timing around each enqueue
attempt. This compares the legacy unbounded compatibility path with the
bounded live policy in the same executable; it is not an end-to-end
benchmark or comparable delivered throughput.

| Metric | Legacy | Bounded |
|---|---:|---:|
| Enqueue attempts | 10000 | 10000 |
| Accepted / final queue depth | 10000 | 256 |
| Rejected after capacity (including first fault) | 0 | 9744 |
| Enqueue attempt p50 ns | 1134 | 702 |
| Enqueue attempt p95 ns | 5763 | 805 |
| Enqueue attempt p99 ns | 10756 | 2896 |

Most bounded timings are rejected attempts, so do not infer speedup.
The measured result is a queue-depth bound under a paused consumer, not
memory usage, successful processing throughput or audio performance.

Run: cargo test -p okur-runtime --lib --locked -- --nocapture
Observed 47 passed, 0 failed, 0 ignored, 0.19 s test execution.
Strict runtime clippy with -D warnings -D clippy::indexing_slicing
-D clippy::string_slice passed; OpenSpec strict validation passed.
Native Windows x64/ARM64, whole-workspace clippy, parity and live tests
require GitHub CI on the branch. Do not infer them from Linux runtime tests.

## Lab and macOS handoff

Proposed common measurement format (not yet agreed with other agents):
record commit, architecture, OS, application/fixture, synthesizer/voice,
cold/warm mode, event/command correlation ID, monotonic timestamp in us,
stage (capture/enqueue/dequeue/engine/announcement/audio onset/recovery),
queue depth/high-water, accepted/coalesced/rejected counts, CPU/RSS and
sample count. Report p50/p95/p99 and misses separately; include 1000
navigation transitions and a 30-minute synthetic soak, slow providers,
large documents, rapid input, speech stop, hook failure, crash, shutdown,
application switching and two-instance tests. Measure audio onset separately
from speech-log publication. No sensitive content in artifacts.

No platform trait signature has changed. New public RuntimeError and
ExitReason variants require consumers to consider exhaustive matches.
Coordinate any future source-side generation/cancellation contract with
macOS agent before changing it. Lab owns native harness/workflows; use
existing workflows on this branch pending integration with its changes.
Direct cross-agent agreement has not been obtained.

## Acceptance still open

All OpenSpec tasks remain open: partial source audit and regression tests
do not complete the investigation. Outstanding code work includes native
queues/coalescing, worker heartbeat and stalled providers, independent
emergency exit, robust key-up/modifier recovery, complete stale-result
rejection, speech fallback under ongoing failure, and diagnostic privacy.
External blockers: native CI outcomes and manual Office/Explorer/browser,
coexistence, secure desktop, recovery and multi-instance tests; real
audio and RSS/CPU measurements. Retain a working alternate reader; do
not distribute this checkpoint as a safe daily-driver release.
