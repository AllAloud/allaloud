# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W1-COMMAND: C1 admission + existing profile adapter; prerequisites W1-ARBITRATION; owner Shared runtime owner; exclusive scope okur-runtime/host.rs, hook.rs; okur-core/{input,command}.rs, engine command seam; serialize with arbitration; gate G0/G1 reservation, lease, no hook engine lock.
- W1-LINUX: C4 capability-gated Linux input adapter; prerequisites W1-COMMAND; owner Linux adapter owner; exclusive scope okur-linux and okur-linux-model only; native Linux fixture paths; gate G1 Linux X11 safety when claiming active support; no Wayland claim.

## Capability cases

### AC-AA-KEY-01 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Two commands with same candidate binding; JAWS/NVDA/Mac profiles.
- When: Select profile, input help, attempt reserved emergency rebinding.
- Then: Command IDs stable, conflict readable, help no app action, emergency binding immutable.

### AC-AA-KEY-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Pass and accepted down/up, repeats, both left/right modifiers; capacity zero.
- When: Inject ordered pairs and bypass mid-chord.
- Then: Unowned sequence exact, accepted pair only suppressed while hook valid, no stuck foreign modifier; rejected reservation creates no command.

### AC-AA-KEY-03 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: German AltGr, dead accent and CJK IME on native edit.
- When: Type @, é and composed sample with delayed focus.
- Then: Exact native committed text, no browse commands, no composition fragments or protected keys logged.

### AC-AA-KEY-04 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Pointer hover/click and supported alternate gesture fixture.
- When: Review pointer target, invoke explicit gesture and switch app.
- Then: Correct scoped target, ordinary pointer action passes, no synthetic button stuck on stop.

### AC-AA-KEY-05 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Incumbent reader and app hook installed; independent emergency control.
- When: Pass one gesture, enter sleep, resume, then hang provider and bypass.
- Then: One-shot affects one gesture only, sleep retains pass-through, no automatic reader disable, emergency unaffected.

### AC-AA-KEY-CTX — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Same h in browse root, address bar, editable field, IME and ambiguous focus.
- When: Offer h in each, change profile epoch before commit.
- Then: Only proven browse context consumes; every other h native, reservation canceled if epoch wins.

### AC-AA-KEY-PROFILE — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: JAWS desktop/laptop, NVDA desktop/laptop and Mac-native candidate bindings.
- When: Run shared command IDs through supported profiles and input help.
- Then: Same semantic intent, correct layout-specific binding, unsupported gesture explicit, no profile parity claim without tests.

### AC-AA-ADDR — P0
**Scope/evidence:** Windows x64 and ARM64; equivalent other OS paths separately qualified; Q1 portable + Q2 native.
- Given: Edge and Chrome address bar focus event delayed, input h123.
- When: Type h123, then browse document and invoke next heading.
- Then: Exact native input, no quick-key command until fresh document context, actual heading after return.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-RUN-03 → AC-AA-KEY-05: Qualification required; Start with VoiceOver, hand over manually and return: at least one usable output path persists, no lost keys
- TO-IN-01 → AC-AA-KEY-02: Qualification required; Inject synthetic event fields and manually test keydown/up, flood and timeout
- TO-IN-02 → AC-AA-KEY-CTX: Qualification required; Conflict between app, reader and OS: explicit priority and no accidental consumption
- TO-IN-03 → AC-AA-KEY-PROFILE: Qualification required; Same semantic task across profiles; OS shortcuts remain available
- TO-IN-04 → AC-AA-KEY-01: Qualification required; Help mode announces chord without invoking app action; search and edit conflicting binding, exit and resume ordinary input
- TO-IN-05 → AC-AA-KEY-05: Qualification required; Next chord passes fully; sleep preserves ordinary input
- TO-IN-06 → AC-AA-KEY-03: Qualification required; Hebrew/English switch, dead key, Japanese composition: no corruption or premature echo
- TO-IN-07 → AC-AA-KEY-04: Qualification required; Hover synthetic control; stop pointer mode; no unintended click
- TO-IN-21 → AC-AA-KEY-PROFILE: Qualification required; Laptop and external keyboard complete same task without OS shortcut loss
- TO-IN-22 → AC-AA-KEY-04: Deferred source-specific expansion; If feasible, test opt-in gesture and VoiceOver conflict before promotion
- TO-TXT-03 → AC-AA-KEY-03: Qualification required; IME commit, delete cluster, password: correct echo or none
- KEY-01 → AC-AA-KEY-01: Qualification required; Semantic command registry, accessible bindings and conflict help. Test key-down/up/repeat, mode transitions, IME and native pass-through with fallback.
- KEY-02 → AC-AA-KEY-02: Qualification required; Fail-open paired down/up/repeat and modifier transitions. Test key-down/up/repeat, mode transitions, IME and native pass-through with fallback.
- KEY-03 → AC-AA-KEY-03: Qualification required; Native composition and candidate ownership; no raw printable capture. Test key-down/up/repeat, mode transitions, IME and native pass-through with fallback.
- KEY-04 → AC-AA-KEY-04: Qualification required; Pointer/touch exploration only with capability and consent; no activation by review. Test key-down/up/repeat, mode transitions, IME and native pass-through with fallback.
- KEY-05 → AC-AA-KEY-05: Qualification required; Pass-through, temporary bypass, emergency independent of engine. Test key-down/up/repeat, mode transitions, IME and native pass-through with fallback.
- NV-RUN-02 → AC-AA-KEY-05: Qualification required; Independent emergency bypass under provider load.
- NV-RUN-03 → AC-AA-KEY-05: Qualification required; Reader handover with no implicit disable of existing reader.
- NV-IN-01 → AC-AA-KEY-02: Qualification required; Key pairing and delivery.
- NV-IN-02 → AC-AA-KEY-01: Qualification required; Command context and deterministic precedence.
- NV-IN-03 → AC-AA-KEY-01: Qualification required; Familiar layouts; semantic command IDs not physical binding.
- NV-IN-04 → AC-AA-KEY-01: Qualification required; Input help/gesture discovery.
- NV-IN-05 → AC-AA-KEY-05: Qualification required; One-shot pass-through and temporary sleep distinct.
- NV-IN-06 → AC-AA-KEY-03: Qualification required; Physical layouts, dead keys and composition.
- NV-IN-07 → AC-AA-KEY-04: Qualification required; Pointer and alternative gestures.
- NV-IN-21 → AC-AA-KEY-01: Qualification required; Desktop/laptop NVDA-style presets independently specified.
- NV-IN-22 → AC-AA-KEY-03, AC-AA-KEY-04: Qualification required; Windows touch and IME separate capabilities.
- NV-NAV-05 → AC-AA-KEY-05: Qualification required; Menus/context actions without intercepting native shortcuts.
- NV-EXT-21 → AC-AA-KEY-01: Qualification required; App-specific versus global commands/output observers; conflict policy.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
