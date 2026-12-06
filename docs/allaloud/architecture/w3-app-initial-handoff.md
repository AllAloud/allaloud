# W3-APP initial qualification — 2026-12-06

Base: 88d6ac5845cf0896e40bd6e66e2af26e6cb262f8; assigned branch openspec/qualify-preview-app-fixtures. Sparse worktree; no generated build allocation or runtime changes. Existing OpenSpec qualify-application-workflow-compatibility and establish-blindbase-integration-testing remain active, not accepted or archived.

## Implemented slice

tests/app-workflows/matrix.json defines 16 independently authored scenarios with distinct Windows/macOS/Linux targets and exact outcomes. All matrix tasks remain NOT_RUN until complete workflow evidence. Fixtures: two text files, two synthetic PGNs, offline HTML form, fixed terminal producer with independent emission journal. Python integrity checks run via the existing Windows lab unit-discovery step. Native Notepad and Explorer suites now require actual file save/rename respectively, and unchanged sibling bytes; these are incremental gates, not all EDIT-01/FILE-01 steps. No local build. Native new gates require hosted evidence.

## Exact integrated candidate evidence

Run https://github.com/AllAloud/allaloud/actions/runs/47671617288 (head above, overall failure):
- x64 applications job 146153486330 and ARM64 146153486368 succeeded: Notepad startup/title/second-line; Explorer startup/title/selection. Console input/output journal probes present, console-provenance NOT_RUN (requires C1 provenance instrumentation).
- Chrome/Edge main suite and framework jobs green both architectures; not proof of complete browser tasks.
- x64 controls job 146153486302: both synthetic chess variants passed one move announcement, pane navigation and independent move state. Notification repeat failed on the second independent equal-text announcement; existing LAB-P02 remains open. Do not extrapolate to real BlindBase.
- ARM64 EdgeAddress job 146153486474: address-repeat failed; browser selected text differed from intended h123. x64 counterpart passed. Cause unconfirmed.
- Firefox ARM64 job 146153486500 reader exited code 1 at startup and stop; x64 job 146153486528 firefox-foreground BLOCKED because local page could not independently confirm document focus. Neither establishes a Firefox document semantic defect.
- Both performance and controls jobs and consolidated acceptance failed. macOS/Linux actual task execution NOT_RUN here.

## Coordination

W2/W1-WINDOWS: LAB-P02 equal-text independent output; do not deduplicate on string equality. W3-TEXT: TERM-03 independent review vs input caret; W2: TERM-01/04 output causality and fences; W3-WEB: browser focus/document readiness. A3 ORCA-T008/T009/T010 scenario mapping retains separation of causal emissions, logical/wrapped lines, review anchor, redraw and final prompt. Need accepted A3 full source package for complete source-obligation mapping.

BlindBase is private; no private code or application data in public CI. Actual BB-01..05 require owner-approved exact build, synthetic disposable database, per-reader sessions and existing fallback. Founder initial success is not a completed task qualification. Office apps, macOS/Linux native runs and acoustic output remain unqualified. No main merge, publication, runtime/adapter edits or activation.

## Verification

Local aiserver: python3 -B -m unittest discover -s tests/windows -p 'test_*.py' — 36 passed; git diff --check passed. These are portable harness checks, not native app results. New Windows checks require exact branch hosted run. No claim of native pass until results inspected.
