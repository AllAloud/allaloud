# W3-APP expanded fixture checkpoint — 2026-12-06

Preserves the initial 679ed81d fixture checkpoint and its qualified native file effects. No runtime, native adapters, private application code, production activation, or main merge.

## Exact prior results

Hosted run 47673659891 at 679ed81d8b0b7626f09e50152c39269cf9c25c8b:
- ARM64 applications job 146159694321 and x64 applications job 146159694322 independently passed Notepad save, Explorer rename, unchanged sibling checks, both console input lines and two independently emitted equal output lines.
- Console provenance remains NOT_RUN; no speech-causality pass.
- Overall native run failed. OpenSpec run 47673662992 passed.
- D0 newer isolated f5276bf2 combined CI 47678222935 and OpenSpec 47678231448 passed. No independent production repin claimed.

## Expanded executable cases

Both synthetic chess suites: first action and rewind plus second distinct action with same move text; two source notifications when notation visible and one when hidden; exactly one matching speech-history entry per action. This is not BlindBase.
Console: actual cooked-input caret editing, ordered 32-emission journal, final prompt emission. Portable producer modes cover repeated lines, wrapped logical line, progress overwrite and alternate screen, with independent records and bounded delay.
Notepad: actual Save As modal cancellation, foreground restoration, file inventory and exact byte preservation. Modal unavailable or not independently identified is blocked.
Chromium browser modes: local link action, checkbox state and local submission observed through fixture-owned DOM title changes; no network.
Office: dependency-free ODF fixtures for text heading, annotation and revision, spreadsheet formula/validation/protection, slide titles and notes. Package/XML tests only; native import and editing not run. Microsoft-native formats not claimed.
A3 terminal cases ORCA-T008/T009/T010 mapped in matrix. Duplicate provider event, independent Say All review, background flood isolation and final prompt accessibility still need actual provider/runtime evidence with W2/W3-TEXT.

## Gates and ownership

Portable unit discovery 38 passed on aiserver; git diff --check passed. New native tests require hosted run; status not yet established.
Actual BlindBase requires owner-approved exact build in an isolated test profile and a native session with incumbent fallback. Existing source-level tests are not cross-application acceptance. No private source or records copied into public repo. No local desktop/browser or Office package installed solely for this work. Mac/Linux execution remains separate native-owner gate. Office and Firefox prerequisites are not interchangeable with reader failures.
D0 should review and integrate fixture changes alongside accepted runtime candidates, retain both historical and current evidence, and coordinate W2/W3-TEXT for unresolved terminal provenance/review cases. Full workflow rows remain NOT_RUN pending complete evidence; passing subsets do not mark full rows accepted.
