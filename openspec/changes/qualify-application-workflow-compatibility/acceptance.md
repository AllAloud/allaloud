# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W3-APP-FIXTURES: reusable application fixture and task plan; prerequisites W0-LAB;W0-CONTRACT; owner Application evidence owner; exclusive scope app fixtures/task schemas only; no runtime changes; gate G0 fixture integrity; can begin before all native providers.
- W3-APP-WIN: WIN task execution; prerequisites W3-APP-FIXTURES;W3-WEB;W2-CONFIG;W1-WINDOWS; owner Application evidence owner; exclusive scope WIN app fixtures/evidence; native adaptation only after owner handoff; gate G2 essential tasks on WIN; G3 expanded scope.
- W3-APP-MAC: MAC task execution; prerequisites W3-APP-FIXTURES;W3-WEB;W2-CONFIG;W1-MAC; owner Application evidence owner; exclusive scope MAC app fixtures/evidence; native adaptation only after owner handoff; gate G2 essential tasks on MAC; G3 expanded scope.
- W3-APP-LINUX: LINUX task execution; prerequisites W3-APP-FIXTURES;W3-WEB;W2-CONFIG;W1-LINUX; owner Application evidence owner; exclusive scope LINUX app fixtures/evidence; native adaptation only after owner handoff; gate G2 essential tasks on LINUX; G3 expanded scope.

## Capability cases

### AC-AA-APP-01 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Synthetic directory with alpha.txt and beta.txt, file manager/window switch.
- When: Find alpha, open/rename to gamma, select and cancel delete.
- Then: Actual gamma exists, beta untouched, correct focus/window, no unintended delete.

### AC-AA-APP-02 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Word/Pages document with heading, comment, revision and misspelling.
- When: Read heading, edit paragraph, review annotations, save copy.
- Then: Actual saved content correct and scoped; annotations only supported provider; no original document overwritten.

### AC-AA-APP-03 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Spreadsheet with header, merged cell, validation and protected cell.
- When: Navigate cell/header, read formula, edit allowed cell, reject protected edit.
- Then: Correct coordinates and observed values, protected cell unchanged, no false success.

### AC-AA-APP-04 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: PowerPoint/Keynote deck with two titled slides and notes.
- When: Navigate slide list, edit second title and reorder in copy.
- Then: Actual order/title correct, no wrong slide modification.

### AC-AA-APP-05 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Tagged PDF with headings/text and image-only PDF; Preview/Acrobat/browser separately.
- When: Navigate page/structure, select text, request annotation where supported.
- Then: Correct page and text, image-only marked unsupported without approved OCR, no broad PDF claim.

### AC-AA-APP-06 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: VS Code/Electron fixture with two files, diagnostics and terminal.
- When: Open file, move line, read diagnostic, switch tabs and save copy.
- Then: Exact file edited, ordinary shortcuts pass, no wrong-document save.

### AC-AA-APP-07 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Terminal with echo alpha, alternate-screen fixture and history.
- When: Run harmless echo, review output, navigate history and interrupt.
- Then: Exact prompt/output and interruption, no injected unintended command, alternate buffer distinct.

### AC-AA-APP-08 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Synthetic email/thread, meeting control state; no real account sends.
- When: Draft recipient/subject, read thread, toggle simulated mute and cancel send.
- Then: Recipient and actual control state correct, no real message/call, sensitive actions require consent.

### AC-AA-APP-09 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Custom control exposing missing role/state in one provider and fixed version in another.
- When: Run task with/without scoped adaptation, update app.
- Then: Fallback explicit, correct supported task, adaptation disabled when upstream fixed/incompatible.

### AC-AA-APP-10 — P1
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Legacy MSAA/Java/native fixture with explicit provider version.
- When: Read and activate supported control separately.
- Then: Actual effect on correct provider, no invented equivalence, unsupported fixture blocked for claim.

### AC-AA-APP-PIM — P2
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Synthetic calendar/contact/reminder in native app.
- When: Create draft event, navigate date and recipient, cancel.
- Then: Correct draft fields, no invite sent, supported task evidence by app/version.

### AC-AA-APP-MEDIA — P2
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Media player with known track title and play/pause state.
- When: Navigate list, play/pause synthetic media and read state.
- Then: Actual player state and title correct, no unrelated audio route takeover.

### AC-AA-APP-NOTES — P2
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Notes app with list, editor and detail pane.
- When: Select note, edit text, switch pane and save copy.
- Then: Correct selected note and actual edit, no duplicate or stale pane report.

### AC-AA-APP-VISUAL — P3
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Visual workflow collection with accessible list/grid and image-only items.
- When: Select supported item and move between panes.
- Then: Correct item identity; inaccessible image-only controls reported unsupported, no speculative OCR.

### AC-AA-APP-AI — P2
**Scope/evidence:** Each claimed OS/app/version/provider; see compatibility.md; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Synthetic streamed reply with partial chunks, repeated text and completed message.
- When: Emit chunks while user reads another pane then return.
- Then: Configured live update without duplicate flood, no stale focus or cloud requirement for reader.

### AC-AA-VAL-APP — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Evidence/CI verification.
- Given: Same task app version A and B with changed control identity.
- When: Run versioned fixture and real app task, compare results.
- Then: Regression visible per app/provider version, no outdated adaptation forced.


## Deferred scope (not implementation tasks)

- AC-AA-APP-BOOK: Future licensed test book with chapter and page marker; Correct source anchor and no unsupported DRM bypass; reader core unchanged
- AC-AA-APP-STORE: Future synthetic store/transaction fixture, no real purchase; No purchase or unintended account action; clear scope and explicit consent
- AC-AA-APP-HOST: Future mirrored/hosted content, local permission boundary; No remote control or data capture beyond consent; unsupported surface explicit

## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-NAV-06 → AC-AA-APP-01: Qualification required; Two windows same title; choose intended one
- TO-NAV-21 → AC-AA-APP-01: Qualification required; Open accessible system alert; report unsupported protected surface
- TO-APP-01 → AC-AA-APP-01: Qualification required; Create, select, rename, open synthetic file independently
- TO-APP-02 → AC-AA-APP-07: Qualification required; Read synthetic command output, history and edit without raw capture
- TO-APP-03 → AC-AA-APP-02: Qualification required; Navigate heading, edit, review comment/revision/table in synthetic Word document: actual edit destination and format confirmed
- TO-APP-04 → AC-AA-APP-02, AC-AA-APP-04: Qualification required; Read heading and table, explicitly edit selected cell if supported: body unchanged; otherwise clear read-only state
- TO-APP-05 → AC-AA-APP-03: Qualification required; Navigate cells, edit synthetic formula, verify header
- TO-APP-06 → AC-AA-APP-04: Qualification required; Select slide and edit text box without unintended move
- TO-APP-07 → AC-AA-APP-08: Qualification required; Draft to synthetic recipient without sending; report recipient tokens
- TO-APP-08 → AC-AA-APP-PIM: Qualification required; Create/delete local synthetic reminder with explicit user action
- TO-APP-09 → AC-AA-APP-01: Qualification required; Change reader rate keyboard-only; permission denied path accessible
- TO-APP-10 → AC-AA-APP-05: Qualification required; Read searchable PDF, report image-only unsupported
- TO-APP-13 → AC-AA-APP-MEDIA: Qualification required; Browse sample playlist, pause/resume via explicit action
- TO-APP-14 → AC-AA-APP-NOTES: Qualification required; Create and edit local synthetic note, switch panes
- TO-APP-15 → AC-AA-APP-08: Deferred source-specific expansion; Synthetic call fixture announces mute state; no recording
- TO-APP-16 → AC-AA-APP-VISUAL: Qualification required; Navigate synthetic icon grid with accurate selection
- TO-APP-17 → AC-AA-APP-06: Qualification required; Navigate editor, completion, caret, terminal and BlindBase synthetic board; app shortcuts and actual target remain correct
- TO-APP-18 → AC-AA-APP-09: Qualification required; App version regression disables incompatible profile and reports limitation; credential data excluded and per-app evidence retained
- TO-APP-19 → AC-AA-APP-AI: Qualification required; Synthetic streamed reply: actual conversation and composer preserved; unread/arriving/complete distinguished, queued output not marked read
- TO-AI-03 → AC-AA-VAL-APP: Deferred source-specific expansion; Canary private text rejected from exported fixture
- TO-VAL-04 → AC-AA-VAL-APP, AC-AA-APP-09: Qualification required; App update triggers regression; unknown not marked pass
- APP-01 → AC-AA-APP-01: Qualification required; File/dialog/menu state and correct actual operation. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-02 → AC-AA-APP-02: Qualification required; Native edits, structural ranges, format and revision feedback. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-03 → AC-AA-APP-03: Qualification required; Correct sheet/cell/header, merged range and dropdown outcome. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-04 → AC-AA-APP-04: Qualification required; Slide, object, notes and reading order task matrix. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-05 → AC-AA-APP-05: Qualification required; Native accessible reading order, page and links, distinguish OCR. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-06 → AC-AA-APP-06: Qualification required; Editor shortcuts, completion, diagnostics and integrated terminal. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-07 → AC-AA-APP-07: Qualification required; Input/output separation, streaming and protected prompt handling. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-08 → AC-AA-APP-08: Qualification required; Mailbox/message/meeting controls, exact action authorization. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-09 → AC-AA-APP-09: Qualification required; Scoped compatibility profiles and semantic regression cases. Validate actual native outcomes per app/version; disable adaptation without core regression.
- APP-10 → AC-AA-APP-10: Qualification required; Java/legacy provider applicability and graceful unsupported behavior. Validate actual native outcomes per app/version; disable adaptation without core regression.
- NV-AX-07 → AC-AA-APP-09: Qualification required; Fallback and compatibility corrections scoped.
- NV-AX-23 → AC-AA-APP-10: Qualification required; Java/native legacy coverage separate.
- NV-NAV-03 → AC-AA-APP-01: Qualification required; Virtualized list/tree loaded versus total distinction.
- NV-NAV-04 → AC-AA-APP-01: Qualification required; Modal dialogs, sheets and prompts; focus restoration.
- NV-NAV-05 → AC-AA-APP-01: Qualification required; Menus/context actions without intercepting native shortcuts.
- NV-NAV-06 → AC-AA-APP-01: Qualification required; Window/app/system shell navigation.
- NV-NAV-22 → AC-AA-APP-01: Qualification required; Window and desktop navigation explicitly tested.
- NV-WEB-22 → AC-AA-APP-05, AC-AA-APP-02: Qualification required; Native PDF and non-browser document semantics.
- NV-APP-01 → AC-AA-APP-01: Qualification required; Explorer/file dialogs, exact intended file affected.
- NV-APP-02 → AC-AA-APP-07: Qualification required; Console/PuTTY, alternate screen and history.
- NV-APP-03 → AC-AA-APP-02: Qualification required; Word fields, comments, revisions, spelling.
- NV-APP-04 → AC-AA-APP-03: Qualification required; Excel merged cells, data validation and protected cells.
- NV-APP-05 → AC-AA-APP-08: Qualification required; Outlook mail/calendar, attachment and exact recipient/action.
- NV-APP-06 → AC-AA-APP-06: Qualification required; VS Code, completion, diagnostics and ordinary shortcuts.
- NV-APP-07 → AC-AA-APP-01: Qualification required; Notepad multi-tab, Go To Line and wrong-document save prevention.
- NV-APP-08 → AC-AA-APP-08: Qualification required; Teams/Zoom, actual mic/camera state, explicit send/call.
- NV-APP-09 → AC-AA-APP-09, AC-AA-APP-10: Qualification required; Per-task regression and compatibility scope.
- NV-VAL-04 → AC-AA-APP-09: Qualification required; Task coverage by app/version/provider/locale/output.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
