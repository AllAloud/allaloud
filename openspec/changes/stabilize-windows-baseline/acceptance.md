# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W1-WINDOWS: C2 native safety; prerequisites W1-COMMAND;W0-LAB; owner Windows adapter owner; exclusive scope okur-windows/{hook,actions,events,text_context}; Windows-specific control path; do not edit shared ports; gate G1 native x64/ARM64 stop, input, permission, scope.

## Capability cases

### AC-AA-RUN-01 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Reader cold start, required native event source unavailable, then selected output unavailable.
- When: Start, restore event source, restore output and explicitly arm.
- Then: No interception until both required paths ready; accessible status identifies each missing path; startup budget measured after installed output is available.

### AC-AA-RUN-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Two instances in one desktop and another isolated session; provider query held.
- When: Start second instance, hand over, switch session and restart first.
- Then: At most one active input owner per desktop; old session request retired; no implicit incumbent reader shutdown.

### AC-AA-RUN-03 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Provider and reducer blocked by independently controlled barriers, speech worker held.
- When: Invoke independent bypass and external stop while pressing ordinary key q.
- Then: q reaches fixture once within emergency ceiling; queues cancel; stuck native call reported, no unbounded replacement workers.

### AC-AA-RUN-04 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: 100 lifecycle cycles followed by 8h soak, provider handles and worker counters instrumented.
- When: Cycle apps, voices, sleep/wake, provider errors and shutdown.
- Then: All handles released or quarantined within caps; no upward unbounded queue/RSS trend; no ordinary key loss.

### AC-AA-SEC-01 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Session/desktop switch, secure input or locked surface.
- When: Enter protected surface, wake, return to allowed session.
- Then: No unauthorized interception or data access, fresh explicit readiness, stale handles retired.

### AC-AA-SEC-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Permission denied/revoked mid-action, consent token bound to target/content.
- When: Request action, change target/permission before dispatch.
- Then: Reject unauthorized action; ordinary keys pass; no bypass or silent escalation.

### AC-AA-SEC-03 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Synthetic password sentinel across UIA/IA2/AX/AT-SPI where supported.
- When: Read, type, export traces and inspect caches.
- Then: No secret in any modality, history, cache or exported logs; unknown protection fails closed for capture.

### AC-AA-SEC-05 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Corrupt update and simulated crash with optional extension.
- When: Update, fail validation, restart safe mode, rollback.
- Then: Prior signed/checksummed build/settings usable, no silent upload or lost recovery.

### AC-AA-SEC-06 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Network physically disconnected; installed local voice and profile.
- When: Start, navigate, edit and stop; optional online service fails.
- Then: Core tasks and emergency work offline, no hidden download/cloud fallback.

### AC-AA-INGRESS — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Existing EventSink bounded cap 8, critical and mouse observations.
- When: Fill with mouse then focus; fault on full critical, stop.
- Then: Typed disposition exact, cap bytes/count maintained, critical overflow faults before optional logging.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-RUN-01 → AC-AA-RUN-01: Qualification required; Deny AX or disconnect speech, start: no takeover; restore and explicitly retry
- TO-RUN-02 → AC-AA-RUN-03: Qualification required; Stall AX and engine, invoke bypass: input immediately reaches app
- TO-RUN-06 → AC-AA-RUN-02: Qualification required; Switch user, sleep/wake, kill and relaunch same app: no stale actions
- TO-RUN-21 → AC-AA-RUN-01: Qualification required; Revoke permissions while active: bypass and actionable status
- TO-SEC-01 → AC-AA-SEC-01: Qualification required; Lock, password entry and TCC revoke: no content capture or suppression
- TO-SEC-02 → AC-AA-SEC-03: Qualification required; Enter synthetic secrets via all channels: no leak in default logs/history or protected data in opt-in export
- TO-SEC-03 → AC-AA-RUN-03: Qualification required; Hang provider, storm events, stop independently and recover
- TO-SEC-05 → AC-AA-RUN-03: Qualification required; Crash worker with a live tap; normal input and fallback remain usable
- TO-IN-05 → AC-AA-RUN-03: Qualification required; Next chord passes fully; sleep preserves ordinary input
- TO-TXT-04 → AC-AA-SEC-03: Qualification required; Focus password then ordinary field: no secret in speech/history
- TO-AI-02 → AC-AA-SEC-02: Deferred source-specific expansion; Revoke active trial; subsequent requests denied
- RUN-01 → AC-AA-RUN-01: Qualification required; Distinguish input, event and audible readiness, fallback on failed optional service. Independent readiness/stop, fault injection and repeat lifecycle; no silent critical event loss.
- RUN-02 → AC-AA-RUN-02: Qualification required; Safe single-instance handover, restart and process/session ownership. Independent readiness/stop, fault injection and repeat lifecycle; no silent critical event loss.
- RUN-03 → AC-AA-RUN-03: Qualification required; Timeout and isolate hung provider; independent stop. Independent readiness/stop, fault injection and repeat lifecycle; no silent critical event loss.
- RUN-04 → AC-AA-RUN-04: Qualification required; Bound queues, handles and worker lifetimes through soak and recovery. Independent readiness/stop, fault injection and repeat lifecycle; no silent critical event loss.
- SEC-01 → AC-AA-SEC-01: Qualification required; Secure/lock/elevated surfaces restricted; no bypass. Canary secret never enters output/logs; emergency path and failed authorization preserve access.
- SEC-02 → AC-AA-SEC-02: Qualification required; Least privilege, explicit permission and installation boundaries. Canary secret never enters output/logs; emergency path and failed authorization preserve access.
- SEC-03 → AC-AA-SEC-03: Qualification required; Redact before semantic output, logging, history and extension. Canary secret never enters output/logs; emergency path and failed authorization preserve access.
- SEC-05 → AC-AA-SEC-05: Qualification required; Integrity, trusted update and recoverable migration. Canary secret never enters output/logs; emergency path and failed authorization preserve access.
- SEC-06 → AC-AA-SEC-06: Qualification required; No mandatory network, separate consent for optional features. Canary secret never enters output/logs; emergency path and failed authorization preserve access.
- NV-RUN-01 → AC-AA-RUN-01: Qualification required; Explicit partial readiness and braille-capable indication.
- NV-RUN-02 → AC-AA-RUN-03: Qualification required; Independent emergency bypass under provider load.
- NV-RUN-03 → AC-AA-RUN-02: Qualification required; Reader handover with no implicit disable of existing reader.
- NV-RUN-05 → AC-AA-SEC-05: Qualification required; Install/update rollback and last usable state.
- NV-RUN-06 → AC-AA-RUN-02: Qualification required; Application/session lifecycle; retire obsolete work.
- NV-RUN-21 → AC-AA-RUN-01: Qualification required; Windows installed versus portable startup distinct.
- NV-RUN-22 → AC-AA-SEC-01, AC-AA-SEC-02: Qualification required; Secure desktop/elevation specifically gated.
- NV-AX-25 → AC-AA-RUN-04: Qualification required; Native handle and resource lifetime.
- NV-NAV-02 → AC-AA-SEC-02: Qualification required; Verify actual target/outcome before reporting success.
- NV-TXT-04 → AC-AA-SEC-03: Qualification required; Secure editing across modalities.
- NV-SEC-01 → AC-AA-SEC-01, AC-AA-SEC-02: Qualification required; Permission/secure boundaries.
- NV-SEC-02 → AC-AA-SEC-03: Qualification required; Redaction/review/retention before export.
- NV-SEC-03 → AC-AA-RUN-03: Qualification required; Bounded provider/plugin failure and cancellation.
- NV-SEC-04 → AC-AA-SEC-02: Qualification required; Additional explicit target/action/content-bound consent for send/purchase/clipboard/remote; revoke on change.
- NV-SEC-05 → AC-AA-RUN-03: Qualification required; Accessible safe mode, crash recovery and no silent upload.
- NV-EXT-03 → AC-AA-SEC-05: Qualification required; Additional explicit package trust, safe extraction, revocation and provenance separate from behavioral trust.
- NV-EXT-04 → AC-AA-RUN-03: Qualification required; Resource/privilege limits and fault containment.
- NV-REM-03 → AC-AA-SEC-01: Deferred supplementary expansion; active safety/negative tests remain required; Authenticated transport and deny secure-session crossing.
- NV-VAL-22 → AC-AA-RUN-04: Qualification required; Stress repeated app/voice/device/extension cycles and sleep/wake.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
