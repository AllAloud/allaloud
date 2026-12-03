# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W2-OUTPUT: C5 output epochs and policy; prerequisites W1-COMMAND; owner Shared output owner; exclusive scope okur-core/{announcement,speech,pronounce}.rs and engine/say_all.rs; okur-runtime/speech, synthesizer.rs; no native backend rewrite; gate G0/G1 interruption/privacy; G2 actual audio.

## Capability cases

### AC-AA-SPK-01 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Two same-name buttons with different roles/state, contextual verbosity options.
- When: Read both, then deliberately repeat one.
- Then: Correct distinct role/state and relevant context; repeated intentional read preserved; no blanket string suppression.

### AC-AA-SPK-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Long read-all, focus interrupt, urgent alert, late native mark.
- When: Interrupt, observe actual audio and callback sequence.
- Then: Retired speech stops within acoustic budget, no stale cursor mark, urgent policy applied.

### AC-AA-SPK-03 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Installed stock/local voices with same display name and differing IDs; missing saved ID.
- When: Enumerate, choose exact ID, restart offline, remove voice.
- Then: Exact provider ID persisted, explicit local fallback/failure, no silent cloud or download.

### AC-AA-SPK-04 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Mixed Hebrew/English, punctuation, emoji and profile pronunciation rules.
- When: Read at two symbol verbosity levels and language switch.
- Then: Selected language/symbol policy applied where supported, original text retained, unsupported voice reported.

### AC-AA-SPK-05 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Audio route unplugged or backend stalled, incumbent available.
- When: Speak, disconnect route, switch to permitted fallback, stop.
- Then: No keyboard lockout, fallback reported once, actual audio returns or safe passive, global audio unchanged.

### AC-AA-SPK-06 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Native edit abc and password sentinel PVT123; rapid typing/deletion.
- When: Type in ordinary/protected fields and inspect output/history/logs.
- Then: Ordinary committed feedback accurate; protected sentinel absent from speech/Braille/history/diagnostics.

### AC-AA-SPK-07 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: History of submitted utterances, optional native marks, synthetic diagnostic viewer.
- When: Open history, explicitly copy item, export trace.
- Then: Labels distinguish submitted/native/acoustic, bounded retention, no recursive log feedback or private value.

### AC-AA-SPK-09 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Speech off/on/on-demand and healthy Braille vs no output.
- When: Switch modes, request speech, disconnect only output.
- Then: Respect deliberate mute, essential tactile output when enabled; no active takeover without usable modality.

### AC-AA-VIS-02 — P2
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Focus A and review B, browse highlight optional.
- When: Toggle each highlight, switch app and stop.
- Then: Separate correct geometry, stale overlays removed, no focus steal or color-only essential info.

### AC-AA-SPK-CUES — P2
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Independent optional sound cue and essential notification with speech muted.
- When: Trigger cue, turn cue off, route essential state to Braille.
- Then: Cue optional, essential state still available, no global audio changes.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-RUN-22 → AC-AA-SPK-05: Qualification required; Speak while media and VoiceOver active; stop affects own audio only
- TO-SEC-02 → AC-AA-SPK-07: Qualification required; Enter synthetic secrets via all channels: no leak in default logs/history or protected data in opt-in export
- TO-AX-06 → AC-AA-SPK-01: Qualification required; Toggle verbosity on same AX fixture; only intended words change
- TO-TXT-03 → AC-AA-SPK-06: Qualification required; IME commit, delete cluster, password: correct echo or none
- TO-TXT-04 → AC-AA-SPK-06: Qualification required; Focus password then ordinary field: no secret in speech/history
- TO-TXT-08 → AC-AA-SPK-04: Qualification required; Change punctuation and locale; same native text produces intended speech
- TO-OUT-01 → AC-AA-SPK-02, AC-AA-SPK-01: Qualification required; Interrupt long utterance; old callback cannot advance new one
- TO-OUT-02 → AC-AA-SPK-05: Qualification required; Unplug Bluetooth or stall synthesizer; report degraded state, recover without replaying secrets
- TO-OUT-03 → AC-AA-SPK-02: Qualification required; Pause, stop, restart: no out-of-order marker
- TO-OUT-04 → AC-AA-SPK-CUES, AC-AA-SPK-09: Qualification required; Disable cues without disabling speech; stop only own sound
- TO-OUT-05 → AC-AA-SPK-07: Qualification required; Review recent synthetic announcements with submitted-vs-heard provenance; clear/disable works and no secure text appears
- TO-OUT-21 → AC-AA-SPK-03: Qualification required; Choose installed nondefault voice, remove it or disconnect optional engine: explicit fallback without forced network/download
- TO-OUT-23 → AC-AA-SPK-05, AC-AA-SPK-03: Qualification required; Switch voice, rate and route; verify actual audible result
- SPK-01 → AC-AA-SPK-01: Qualification required; Keep typed facts; context-sensitive policy before rendering. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- SPK-02 → AC-AA-SPK-02: Qualification required; Retire obsolete speech by epoch, preserve independent urgent alerts. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- SPK-03 → AC-AA-SPK-03: Qualification required; Explicit fallback, settings and voice availability; native startup failure. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- SPK-04 → AC-AA-SPK-04: Qualification required; Language spans and punctuation/pronunciation, correct profile snapshot. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- SPK-05 → AC-AA-SPK-05: Qualification required; Observe actual audible onset, route/reconnect and error state. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- SPK-06 → AC-AA-SPK-06: Qualification required; Native edit echo without exposing secret input. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- SPK-07 → AC-AA-SPK-07: Qualification required; Bounded opt-in history labelled submitted versus heard; recursion guard. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- SPK-09 → AC-AA-SPK-09: Qualification required; Quiet/on-demand/normal modes, cues and urgent policy. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- VIS-02 → AC-AA-VIS-02: Qualification required; Preserve existing highlight; validate bounds and stale clearing. Opt-in geometry and visual usability, no stale highlight or focus disturbance.
- NV-RUN-01 → AC-AA-SPK-03: Qualification required; Explicit partial readiness and braille-capable indication.
- NV-AX-06 → AC-AA-SPK-01: Qualification required; Semantic verbosity and contextual output.
- NV-TXT-03 → AC-AA-SPK-06: Qualification required; Typed echo and deletion, protected input.
- NV-TXT-04 → AC-AA-SPK-06: Qualification required; Secure editing across modalities.
- NV-TXT-08 → AC-AA-SPK-04: Qualification required; Locale symbol and language preferences.
- NV-TXT-23 → AC-AA-SPK-04: Qualification required; Advanced pronunciation and language behavior.
- NV-OUT-01 → AC-AA-SPK-01, AC-AA-SPK-02: Qualification required; Urgent alerts independent of ordinary interruption.
- NV-OUT-02 → AC-AA-SPK-03, AC-AA-SPK-05: Qualification required; Actual audible recovery, not callback-only.
- NV-OUT-03 → AC-AA-SPK-02: Qualification required; Audible progress and page-turn callbacks scoped.
- NV-OUT-04 → AC-AA-SPK-09: Qualification required; Sound cues optional; essential state also tactile; restore user audio.
- NV-OUT-05 → AC-AA-SPK-07: Qualification required; History provenance and explicit clipboard copy.
- NV-OUT-21 → AC-AA-SPK-03: Qualification required; SAPI/OneCore/optional licensed local engines.
- NV-OUT-22 → AC-AA-SPK-04: Qualification required; Queue snapshots of profile and language.
- NV-OUT-23 → AC-AA-SPK-07: Qualification required; Diagnostic trace not physical output; external controller optional.
- NV-VIS-02 → AC-AA-VIS-02: Qualification required; Separate highlights for focus/review/browse/math.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
