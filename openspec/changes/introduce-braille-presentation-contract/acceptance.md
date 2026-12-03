# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W0-BRL-DESIGN: feasibility only; prerequisites W0-INTEGRATION; owner Braille feasibility owner; exclusive scope docs and synthetic translation/device fixture design; no driver or dependency install; gate G0 feasibility; final transport interface review after W0-CONTRACT before W4-BRL.
- W4-BRL: shared translation, native transport; prerequisites W0-BRL-DESIGN;W0-CONTRACT;W2-OUTPUT;W3-TEXT; owner Braille presentation owner + native transport owners; exclusive scope new optional shared presentation module and per-platform transport; API owner review before transport; gate G4 actual device/translation/routing/user.

## Capability cases

### AC-AA-BRL-01 — P2
**Scope/evidence:** Each claimed OS/device/transport/cell-count combination; viewer not hardware evidence; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Known synthetic uncontracted and contracted table with reference cell vectors.
- When: Translate text and formatting, switch table/locale with speech off.
- Then: Cells match independent approved vectors; source routing map valid, no speech dependency.

### AC-AA-BRL-02 — P2
**Scope/evidence:** Each claimed OS/device/transport/cell-count combination; viewer not hardware evidence; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: 20/40-cell display, focus and review separate, transient notification.
- When: Change tether, pan left/right, dismiss notification.
- Then: Cells follow chosen anchor, correct boundary and restore context, no hidden focus shift.

### AC-AA-BRL-03 — P2
**Scope/evidence:** Each claimed OS/device/transport/cell-count combination; viewer not hardware evidence; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Contracted cell spanning two graphemes and generated label; new revision.
- When: Route current cell, generated label, then old frame.
- Then: Correct supported source position; non-routable/stale cell refused; no wrong target.

### AC-AA-BRL-04 — P2
**Scope/evidence:** Each claimed OS/device/transport/cell-count combination; viewer not hardware evidence; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Device chords, pending contracted composition in A, switch B or disconnect.
- When: Enter chord/text, switch focus before commit.
- Then: Explicit commit only to verified A or cancel; no phantom key or text in B.

### AC-AA-BRL-05 — P2
**Scope/evidence:** Each claimed OS/device/transport/cell-count combination; viewer not hardware evidence; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Two supported devices and unsupported descriptor, incumbent owns one.
- When: Discover, explicitly claim free device, attempt busy one, disconnect.
- Then: Exact device/transport/cell capability, no forced takeover, unsupported not claimed.

### AC-AA-BRL-06 — P2
**Scope/evidence:** Each claimed OS/device/transport/cell-count combination; viewer not hardware evidence; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Physical display, acknowledged frame, unplug/reconnect during update.
- When: Deliver frame, detach, hand over to incumbent, reconnect.
- Then: Latest scoped frame delivered, no stale frame or phantom input, actual tactile evidence separate.

### AC-AA-BRL-08 — P3
**Scope/evidence:** Each claimed OS/device/transport/cell-count combination; viewer not hardware evidence; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Virtual viewer plus valid/invalid custom tables, physical display if claimed.
- When: Change input/output table and formatting, render frame.
- Then: Bad table rejected, viewer labeled simulation, real output separately qualified.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-BRL-01 → AC-AA-BRL-02, AC-AA-BRL-01: Qualification required; Speech disabled, supported display reports focus and recovery
- TO-BRL-02 → AC-AA-BRL-03, AC-AA-BRL-01: Qualification required; Contracted text and emoji, route to valid native caret or reject
- TO-BRL-03 → AC-AA-BRL-04: Qualification required; Press route/pan/chord keys; unrelated keyboard unaffected
- TO-BRL-04 → AC-AA-BRL-05, AC-AA-BRL-06: Qualification required; Unplug during output; no stuck ownership, recover or report
- TO-BRL-05 → AC-AA-BRL-05: Deferred source-specific expansion; Publish tested hardware/OS combinations and untested labels
- TO-BRL-21 → AC-AA-BRL-05: Qualification required; VoiceOver using display: do not claim it; release then manually retest
- TO-BRL-22 → AC-AA-BRL-05: Deferred source-specific expansion; Physically verify USB and Bluetooth device, routing/chords and release before model-specific claims
- BRL-01 → AC-AA-BRL-01: Qualification required; Semantic cells, locale/contracted tables and uncontracted fallback. Synthetic mapping and physical routing/reconnect/input validation; never infer tactile pass.
- BRL-02 → AC-AA-BRL-02: Qualification required; Independent focus/review, cursor and message restoration. Synthetic mapping and physical routing/reconnect/input validation; never infer tactile pass.
- BRL-03 → AC-AA-BRL-03: Qualification required; Cell-to-source identity and revision mapping; deny ambiguous route. Synthetic mapping and physical routing/reconnect/input validation; never infer tactile pass.
- BRL-04 → AC-AA-BRL-04: Qualification required; Device chords and contracted composition with target guard. Synthetic mapping and physical routing/reconnect/input validation; never infer tactile pass.
- BRL-05 → AC-AA-BRL-05: Qualification required; Explicit device capability/ownership, reconnect and fallback. Synthetic mapping and physical routing/reconnect/input validation; never infer tactile pass.
- BRL-06 → AC-AA-BRL-06: Qualification required; Frame generation, transport acknowledgement and stale-frame rejection. Synthetic mapping and physical routing/reconnect/input validation; never infer tactile pass.
- BRL-08 → AC-AA-BRL-08: Qualification required; Accessible virtual viewer, custom table validation and auto-scroll. Synthetic mapping and physical routing/reconnect/input validation; never infer tactile pass.
- NV-OUT-04 → AC-AA-BRL-02: Qualification required; Sound cues optional; essential state also tactile; restore user audio.
- NV-OUT-23 → AC-AA-BRL-08: Qualification required; Diagnostic trace not physical output; external controller optional.
- NV-BRL-01 → AC-AA-BRL-01, AC-AA-BRL-02: Qualification required; Independent speech-free presentation.
- NV-BRL-02 → AC-AA-BRL-01, AC-AA-BRL-03: Qualification required; Mapping generated labels to source or refusal.
- NV-BRL-03 → AC-AA-BRL-04: Qualification required; Pending contracted composition target guard.
- NV-BRL-04 → AC-AA-BRL-05, AC-AA-BRL-06: Qualification required; Device ownership release for another reader.
- NV-BRL-05 → AC-AA-BRL-05: Qualification required; Per-model/transport/cell count/routing/status capability matrix.
- NV-BRL-21 → AC-AA-BRL-05: Qualification required; HID including BLE and vendor protocols separately qualified.
- NV-BRL-22 → AC-AA-BRL-01, AC-AA-BRL-04, AC-AA-BRL-08: Qualification required; Input/output tables, formatting and separate speech settings.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.

## W0 feasibility fixture refinements (NOT RUN)

Use docs/allaloud/braille/fixtures.md F6-01–28 as proposed variants of existing canonical IDs, retaining all original source obligations. Require independent goldens, explicit index units, table provenance, negative routing and privacy checks. F6-27 distinguishes write completion without correlated acknowledgement from device acknowledgement; routing remains unavailable. F6-24 must also satisfy C1 protected lifecycle, AC-AA-SEC-03, AC-AA-SPK-06 and C-NV-TXT-04. Measure preparation separately from acknowledgement and tactile observation; missing ack is reported, never fabricated. W0 feasibility does not satisfy Q2/Q3 or G4.

Pinned upstream follow-up: see docs/allaloud/braille/pinned-feasibility.md and F6-29–34. Qualify translation directions independently; forward-only metadata or absent reverse evidence cannot authorize Braille text entry. Include pinned table closure audit and uncorrelated HID router history counterexample. No new acceptance status or canonical IDs.
