# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W2-CONFIG: settings/profile/localization; prerequisites W1-COMMAND;W2-OUTPUT; owner Configuration owner; exclusive scope okur-core/settings*, messages.rs; okur-runtime/settings_file.rs/ui_host.rs; okur-ui-model, okur-ui; platform UI coordinated; gate G2 keyboard settings, safe rollback, locale.

## Capability cases

### AC-AA-VIS-04 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: High zoom/high contrast user, keyboard-only settings and speech.
- When: Open settings, resize, change contrast/profile and exit.
- Then: Visible focus and accessible labels, no clipped essential controls, native reader usable.

### AC-AA-CFG-01 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Keyboard-only accessible settings, invalid setting fixture.
- When: Navigate, change speech rate and attempt invalid value.
- Then: Labels/state reachable, valid value persists, invalid rejected without trap.

### AC-AA-CFG-02 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Global profile and app A override, queued utterance at revision 1.
- When: Switch app and profile, rebind gesture.
- Then: Deterministic precedence, queued speech snapshot retains revision, no reserved binding override.

### AC-AA-CFG-03 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Existing valid settings file, interrupted atomic save and invalid import.
- When: Restart, recover last good version.
- Then: No truncated settings, accessible error, original usable profile remains.

### AC-AA-CFG-04 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Input help, safe mode and diagnostic export; extension fails.
- When: Open help, restart safe mode, review/redact export.
- Then: Emergency and help available, optional extension disabled, no automatic upload.

### AC-AA-CFG-05 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Portable and installed package in isolated native test; previous settings.
- When: Install/update/rollback with permission denial and offline start.
- Then: Last usable state recoverable, installed and portable claims separate, no unsolicited elevation.

### AC-AA-I18-01 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: English and Hebrew UI catalogs, missing translated label.
- When: Switch locale and invoke same command.
- Then: Stable command ID, translated labels/fallback predictable, no change in binding meaning.

### AC-AA-I18-02 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Mixed RTL/LTR text with emoji, backward selection and visual line.
- When: Move logical/visual units, select and copy.
- Then: Correct provider direction where known, exact selected string, unknown direction not fabricated.

### AC-AA-I18-03 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Combining mark, ZWJ emoji, CJK and locale punctuation.
- When: Run segmentation fixtures with pinned Unicode data and provider words.
- Then: Expected grapheme boundaries, native word differences explicit, no invalid offset or split surrogate.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-RUN-04 → AC-AA-CFG-02: Qualification required; Change profile keyboard-only, restart, verify persisted settings
- TO-RUN-05 → AC-AA-CFG-05: Qualification required; Upgrade then reject invalid update; restore usable prior version
- TO-IN-04 → AC-AA-CFG-04: Qualification required; Help mode announces chord without invoking app action; search and edit conflicting binding, exit and resume ordinary input
- TO-IN-06 → AC-AA-I18-03: Qualification required; Hebrew/English switch, dead key, Japanese composition: no corruption or premature echo
- TO-TXT-07 → AC-AA-I18-02, AC-AA-I18-03: Qualification required; Emoji ZWJ, combining mark, Hebrew mixed digits: no split or wrong index
- TO-APP-09 → AC-AA-CFG-01: Qualification required; Change reader rate keyboard-only; permission denied path accessible
- TO-VIS-02 → AC-AA-VIS-04: Deferred source-specific expansion; Enable/disable overlay while Zoom active; no focus theft
- VIS-04 → AC-AA-VIS-04: Qualification required; Accessible settings, contrast and modality independence. Opt-in geometry and visual usability, no stale highlight or focus disturbance.
- CFG-01 → AC-AA-CFG-01: Qualification required; Keyboard-first settings, labels and status; native accessible UI. Keyboard-only configuration, invalid file recovery, profile transitions and accessible diagnostics.
- CFG-02 → AC-AA-CFG-02: Qualification required; Deterministic app/global precedence and atomic context switching. Keyboard-only configuration, invalid file recovery, profile transitions and accessible diagnostics.
- CFG-03 → AC-AA-CFG-03: Qualification required; Versioned migration, rollback and last usable configuration. Keyboard-only configuration, invalid file recovery, profile transitions and accessible diagnostics.
- CFG-04 → AC-AA-CFG-04: Qualification required; Accessible help, onboarding and redacted diagnostics. Keyboard-only configuration, invalid file recovery, profile transitions and accessible diagnostics.
- CFG-05 → AC-AA-CFG-05: Qualification required; Portable/install/autostart opt-in, rollback and fallback. Keyboard-only configuration, invalid file recovery, profile transitions and accessible diagnostics.
- I18-01 → AC-AA-I18-01: Qualification required; Message catalog, independent command identity, locale fallback. Hebrew/Arabic, CJK, combining marks, mixed-script caret, locale voice fallback.
- I18-02 → AC-AA-I18-02: Qualification required; Logical versus visual position and mixed-script editing correctness. Hebrew/Arabic, CJK, combining marks, mixed-script caret, locale voice fallback.
- I18-03 → AC-AA-I18-03: Qualification required; Graphemes, word breaks and locale-sensitive symbols/pronunciation. Hebrew/Arabic, CJK, combining marks, mixed-script caret, locale voice fallback.
- NV-RUN-04 → AC-AA-CFG-01, AC-AA-CFG-02: Qualification required; Accessible profile switching and error feedback.
- NV-RUN-05 → AC-AA-CFG-03, AC-AA-CFG-05: Qualification required; Install/update rollback and last usable state.
- NV-RUN-21 → AC-AA-CFG-05: Qualification required; Windows installed versus portable startup distinct.
- NV-IN-04 → AC-AA-CFG-04: Qualification required; Input help/gesture discovery.
- NV-IN-06 → AC-AA-I18-03: Qualification required; Physical layouts, dead keys and composition.
- NV-TXT-07 → AC-AA-I18-02: Qualification required; Unicode/bidi editing.
- NV-TXT-08 → AC-AA-I18-03: Qualification required; Locale symbol and language preferences.
- NV-TXT-23 → AC-AA-I18-03: Qualification required; Advanced pronunciation and language behavior.
- NV-OUT-22 → AC-AA-CFG-02: Qualification required; Queue snapshots of profile and language.
- NV-VIS-04 → AC-AA-VIS-04: Qualification required; Combined modalities and truthful availability.
- NV-SEC-05 → AC-AA-CFG-04: Qualification required; Accessible safe mode, crash recovery and no silent upload.
- NV-EXT-22 → AC-AA-CFG-04: Qualification required; Catalog optional, safe-mode restart without add-ons.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
