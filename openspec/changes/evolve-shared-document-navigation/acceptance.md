# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W3-WEB: shared virtual document; prerequisites W3-TEXT;W1-ARBITRATION; owner Document owner; exclusive scope okur-core/buffer.rs, linearize.rs, engine/page.rs; okur-model/web.rs; native web adapters by platform owner; gate G2 browser task and background isolation.

## Capability cases

### AC-AA-WEB-01 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: HTML heading, input, contenteditable and address bar; two tabs.
- When: Browse heading, tab into input type h, switch mode and tab.
- Then: Native h typed, browse quick command only with valid root lease, correct mode announced.

### AC-AA-WEB-02 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: 10k nodes, hold A snapshot while navigate B, then mutate B 100 nodes.
- When: Load partial pages, deliver A late and B delta.
- Then: B remains active, first usable partial identified, matching revision applied, anchor retained or explicit boundary.

### AC-AA-WEB-03 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: HTML h1 Intro, h2 Details, links A/B, hidden heading.
- When: List headings/links and next/previous navigation.
- Then: Only eligible visible semantic entries, correct order and anchor, boundary explicit; hidden node excluded.

### AC-AA-WEB-04 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Form checkbox, combo and custom ARIA widget with editable subfield.
- When: Toggle, choose item, type native text, verify submitted synthetic values.
- Then: Actual values correct, no quick key capture in native editing, unsupported custom action explicit.

### AC-AA-WEB-05 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Table with spanning header, merged cells, nested table and partial virtual rows.
- When: Navigate across row/column, ask headers/count, enter nested table.
- Then: Correct applicable headers and cell coordinates, loaded vs total distinguished, no invented counts.

### AC-AA-WEB-06 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Landmarks, list nesting, visited link, annotation, expanded state.
- When: Navigate/read with verbosity profile.
- Then: Role/state/structure correctly reported when exposed, unsupported facts not guessed.

### AC-AA-WEB-07 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Same synthetic fixture separately on Edge, Chrome, Firefox, WebView2, Safari where applicable.
- When: Perform heading, link, input, table and live-update tasks on each.
- Then: Per-browser provider result and actual effect; unsupported/blocked browser not pass; no transfer of Edge evidence to Safari.

### AC-AA-WEB-08 — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Two document paragraphs with virtual selection crossing link, native focus unchanged.
- When: Select, read, copy selection, update document before stale copy.
- Then: Exact selection text and source revision, no unintended focus/action, stale copy denied.


## Deferred scope (not implementation tasks)

- AC-AA-WEB-CANVAS: Future canvas editor with accessible or inaccessible public semantic provider; Unsupported canvas not silently claimed; no private injection, source repair preferred

## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-WEB-01 → AC-AA-WEB-01: Qualification required; Navigate heading, enter edit, escape to browse without stealing typing
- TO-WEB-02 → AC-AA-WEB-06: Qualification required; Synthetic HTML headings/landmarks/form: correct order and labels
- TO-WEB-03 → AC-AA-WEB-03: Qualification required; Navigate next heading/link; select list entry in same generation
- TO-WEB-04 → AC-AA-WEB-05: Qualification required; Merged cells and header associations; no fabricated coordinates
- TO-WEB-05 → AC-AA-WEB-02: Qualification required; SPA route change and stale link action rejected
- TO-WEB-07 → AC-AA-WEB-08: Qualification required; Interrupt long web reading, resume at validated anchor
- TO-WEB-08 → AC-AA-WEB-07: Qualification required; Same task across browser versions; independent compatibility record
- TO-WEB-21 → AC-AA-WEB-07: Qualification required; Large Safari fixture, fast focus switch: latest page wins
- TO-WEB-22 → AC-AA-WEB-07: Qualification required; Browser version change disables incompatible optional profile safely
- WEB-01 → AC-AA-WEB-01: Qualification required; Browse/focus transitions and native editable contexts; address bar always native. Compare native effect, semantic reading, focus mode, incremental updates and selection on browser/version matrix.
- WEB-02 → AC-AA-WEB-02: Qualification required; Stable reading anchors and async document epoch, partial/failed load. Compare native effect, semantic reading, focus mode, incremental updates and selection on browser/version matrix.
- WEB-03 → AC-AA-WEB-03: Qualification required; Use existing index and lists; eligibility and actual activation. Compare native effect, semantic reading, focus mode, incremental updates and selection on browser/version matrix.
- WEB-04 → AC-AA-WEB-04: Qualification required; Native interaction precedence and semantic states, no hijacking. Compare native effect, semantic reading, focus mode, incremental updates and selection on browser/version matrix.
- WEB-05 → AC-AA-WEB-05: Qualification required; Header/spans/nested identity and native grid editing. Compare native effect, semantic reading, focus mode, incremental updates and selection on browser/version matrix.
- WEB-06 → AC-AA-WEB-06: Qualification required; Frames, details, landmarks and embedded apps, explicit unsupported content. Compare native effect, semantic reading, focus mode, incremental updates and selection on browser/version matrix.
- WEB-07 → AC-AA-WEB-07: Qualification required; Firefox/Chromium/Edge/webviews independently; no blanket compatibility. Compare native effect, semantic reading, focus mode, incremental updates and selection on browser/version matrix.
- WEB-08 → AC-AA-WEB-08: Qualification required; Map virtual selection and copy accurately to native positions where supported. Compare native effect, semantic reading, focus mode, incremental updates and selection on browser/version matrix.
- NV-IN-02 → AC-AA-WEB-01: Qualification required; Command context and deterministic precedence.
- NV-NAV-07 → AC-AA-WEB-03: Qualification required; Find/chooser and boundaries.
- NV-WEB-01 → AC-AA-WEB-01: Qualification required; Browse/focus mode.
- NV-WEB-02 → AC-AA-WEB-03, AC-AA-WEB-06: Qualification required; Structured semantic reading.
- NV-WEB-03 → AC-AA-WEB-03: Qualification required; Quick navigation/list eligibility.
- NV-WEB-04 → AC-AA-WEB-05: Qualification required; Tables/grids.
- NV-WEB-05 → AC-AA-WEB-02: Qualification required; Document lifetime and dynamic changes.
- NV-WEB-07 → AC-AA-WEB-08: Qualification required; Read-all progress and selection.
- NV-WEB-08 → AC-AA-WEB-04, AC-AA-WEB-07: Qualification required; Embedded editor native interaction.
- NV-WEB-21 → AC-AA-WEB-07: Qualification required; Firefox, Chromium, Edge and WebView2 explicitly separate.
- NV-WEB-23 → AC-AA-WEB-03, AC-AA-WEB-06: Qualification required; Visited links, annotations, style categories as exposed.
- NV-WEB-24 → AC-AA-WEB-05: Qualification required; Nested headers/spans and loaded versus total counts.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
