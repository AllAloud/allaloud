# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W3-TEXT: C5 text and object review; prerequisites W1-COMMAND;W2-OUTPUT; owner Text/review owner; exclusive scope okur-core/{editing,document,screen_model,cursor}.rs, engine/cursors.rs and text_feedback.rs; native range adapters separately; gate G2 editing, review, Unicode and native effects.

## Capability cases

### AC-AA-NAV-01 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Native focus A, browse cursor B, object review C, caret D.
- When: Move each independently and query current focus.
- Then: Each cursor retains own anchor, no implicit native focus change, deliberate sync moves only selected cursor.

### AC-AA-NAV-02 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Two windows with native controls and text geometry.
- When: Switch object/document/screen review, inspect bounds, switch window.
- Then: Correct scoped review, unsupported screen geometry explicit, no stale coordinate action.

### AC-AA-NAV-03 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Three paragraphs with marks, interrupt at second, late first mark.
- When: Start read-all, stop, resume from current verified anchor.
- Then: No stale mark cursor move, no obsolete audio resumes, progress stage labeled.

### AC-AA-NAV-04 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Editable control caret offset 3, review offset 1; selection backward.
- When: Sync review to caret, then explicitly route review to caret.
- Then: Observed native caret moves only on explicit action; direction unknown if unsupported, no inferred selection.

### AC-AA-TXT-01 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Text A😀é אב with line break and wrapped line; provider advertises word/visual line.
- When: Read char/grapheme, word, logical and visual line, paragraph.
- Then: Combining cluster not split for grapheme navigation; visual line only if exposed, exact expected unit text.

### AC-AA-TXT-02 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Revision 1 UTF16 indices 1..3 emoji, invalid 2, edit revision 2.
- When: Convert ranges and route old revision.
- Then: UTF16 2 rejected, scalar/grapheme mapping correct, stale route rejected, no normalization changing offsets.

### AC-AA-TXT-03 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Editable text abc with caret at 1, backward selection bc, undo capability.
- When: Insert X, delete, select and undo in native editor.
- Then: Exact resulting content/caret/selection observed, echo once per committed change, no wrong-document edit.

### AC-AA-TXT-04 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Document with bold word, misspelling, comment and link.
- When: Navigate range and request formatting/spelling.
- Then: Supported annotations read at exact range, absent vs unsupported distinguished, no fabricated formatting.

### AC-AA-TXT-05 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Synthetic document alpha beta alpha; clipboard initially sentinel.
- When: Find next/previous alpha, copy selected beta with explicit command, switch target mid-copy.
- Then: Boundary reported, clipboard changes only on authorized copy and equals beta; stale copy denied.

### AC-AA-NAV-COL — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: List of 1000 items with 10 loaded and unknown total variant.
- When: Move to boundary, request next page, change revision.
- Then: Loaded vs total accurate, bounded page, stale next token rejected, no invented item.

### AC-AA-NAV-DIALOG — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Modal dialog with Cancel, parent focused button and nested sheet.
- When: Open, navigate, dismiss and verify restored focus.
- Then: Native modal context correct, no background activation, actual focus restored or reported unknown.

### AC-AA-NAV-MENU — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Menu with disabled command and context submenu.
- When: Open via native shortcut, navigate, activate enabled item and cancel.
- Then: Correct enabled/disabled state, actual selected effect, no stolen native shortcut.

### AC-AA-NAV-FIND — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Tree with repeated labels and hidden item.
- When: Find next/previous, chooser select scoped object, reach boundary.
- Then: Correct eligible target and boundary, stale choice rejected, no unintended activation.

### AC-AA-TXT-PROVIDER — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: TextEdit, Notepad, Chromium editor and AT-SPI editor with long text and mixed offsets.
- When: Query capability-specific ranges, selection and visual line.
- Then: Per-provider supported operation, partial/unsupported explicit; no claim based on different provider.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-NAV-01 → AC-AA-NAV-01: Qualification required; Move review cursor without changing actual keyboard focus
- TO-NAV-03 → AC-AA-NAV-COL: Qualification required; 10000-item fixture: traverse visible items, no full scan
- TO-NAV-04 → AC-AA-NAV-DIALOG: Qualification required; Open nested sheet, dismiss, restore prior focus
- TO-NAV-05 → AC-AA-NAV-MENU: Qualification required; Open menu, move selection, escape: no stale context
- TO-NAV-06 → AC-AA-NAV-01: Qualification required; Two windows same title; choose intended one
- TO-NAV-07 → AC-AA-NAV-FIND: Qualification required; Find nonexistent item reports boundary; no focus change
- TO-NAV-22 → AC-AA-NAV-COL: Qualification required; Scroll virtual list, revalidate identity and report position only if exposed
- TO-TXT-01 → AC-AA-TXT-01: Qualification required; Long document, wrapped lines, invalid UTF-16: accurate units or unsupported
- TO-TXT-02 → AC-AA-TXT-02: Qualification required; Reverse selection, rapid caret movement: no stale speech
- TO-TXT-03 → AC-AA-TXT-03: Qualification required; IME commit, delete cluster, password: correct echo or none
- TO-TXT-05 → AC-AA-TXT-04: Qualification required; Bold span and spelling marker read if available; unknown distinguished
- TO-TXT-06 → AC-AA-TXT-05, AC-AA-TXT-03: Qualification required; Copy/cut/paste/undo/redo synthetic text; newer clipboard and nontext formats remain intact, actual outcome reported
- TO-TXT-21 → AC-AA-TXT-PROVIDER: Qualification required; Same edit task in four providers; unsupported explicitly recorded
- TO-TXT-22 → AC-AA-TXT-04: Qualification required; Toggle bold in synthetic editor: insertion and selected rendered formatting reported separately or unknown without whole document read
- TO-WEB-07 → AC-AA-NAV-03: Qualification required; Interrupt long web reading, resume at validated anchor
- TO-OUT-03 → AC-AA-NAV-03: Qualification required; Pause, stop, restart: no out-of-order marker
- NAV-01 → AC-AA-NAV-01: Qualification required; Distinct focus, caret, review and read-all anchors. Review independently, validate position against native caret, cancel retired reading.
- NAV-02 → AC-AA-NAV-02: Qualification required; Object/document/screen strategies with clear mode and boundary. Review independently, validate position against native caret, cancel retired reading.
- NAV-03 → AC-AA-NAV-03: Qualification required; Speech progress, pause/resume/cancel tied to current reading session. Review independently, validate position against native caret, cancel retired reading.
- NAV-04 → AC-AA-NAV-04: Qualification required; Explicit route to caret/focus, stale and scroll geometry guards. Review independently, validate position against native caret, cancel retired reading.
- TXT-01 → AC-AA-TXT-01: Qualification required; Native and semantic unit boundaries; wrapped lines and unsupported units. Unicode boundary and revision fixtures, native edit/selection round trip; reject invalid ranges.
- TXT-02 → AC-AA-TXT-02: Qualification required; Revision-tagged UTF-16/scalar/byte conversions and grapheme-safe positions. Unicode boundary and revision fixtures, native edit/selection round trip; reject invalid ranges.
- TXT-03 → AC-AA-TXT-03: Qualification required; Selection direction, actual edit and typed feedback, no stale caret. Unicode boundary and revision fixtures, native edit/selection round trip; reject invalid ranges.
- TXT-04 → AC-AA-TXT-04: Qualification required; Structure, formatting, annotation and change semantics as available. Unicode boundary and revision fixtures, native edit/selection round trip; reject invalid ranges.
- TXT-05 → AC-AA-TXT-05: Qualification required; Find and copy explicit selection, embedded object handling. Unicode boundary and revision fixtures, native edit/selection round trip; reject invalid ranges.
- NV-NAV-01 → AC-AA-NAV-01: Qualification required; Review independent of native focus.
- NV-NAV-06 → AC-AA-NAV-01: Qualification required; Window/app/system shell navigation.
- NV-NAV-07 → AC-AA-TXT-05: Qualification required; Find/chooser and boundaries.
- NV-NAV-21 → AC-AA-NAV-02: Qualification required; Object/document/screen review.
- NV-NAV-22 → AC-AA-NAV-02: Qualification required; Window and desktop navigation explicitly tested.
- NV-TXT-01 → AC-AA-TXT-01: Qualification required; Text units and ranges.
- NV-TXT-02 → AC-AA-TXT-03, AC-AA-NAV-04: Qualification required; Caret/selection synchronization.
- NV-TXT-03 → AC-AA-TXT-03: Qualification required; Typed echo and deletion, protected input.
- NV-TXT-05 → AC-AA-TXT-04: Qualification required; Spelling, formatting and annotations.
- NV-TXT-06 → AC-AA-TXT-05: Qualification required; Clipboard deliberate and verified.
- NV-TXT-07 → AC-AA-TXT-02: Qualification required; Unicode/bidi editing.
- NV-TXT-21 → AC-AA-TXT-02: Qualification required; Provider-specific ranges; no offset equivalence assumption.
- NV-TXT-22 → AC-AA-TXT-01, AC-AA-TXT-03: Qualification required; Complex layouts, selection direction and native effect.
- NV-WEB-07 → AC-AA-NAV-03: Qualification required; Read-all progress and selection.
- NV-OUT-03 → AC-AA-NAV-03: Qualification required; Audible progress and page-turn callbacks scoped.
- NV-APP-07 → AC-AA-TXT-03: Qualification required; Notepad multi-tab, Go To Line and wrong-document save prevention.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
