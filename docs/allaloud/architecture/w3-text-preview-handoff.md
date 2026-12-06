# W3-TEXT — text and review qualification handoff

Owner lane: openspec/implement-preview-text-review. Aiserver sparse worktree,
zero generated local build budget, hosted CI. No activation or release.

## Authoritative pins

- D0 fourth: 4a326aa67ef4c3ee65fbed9b04ca7060a760d330. Exact CI
  47692731057, OpenSpec 47692738864 and focused native 47692748195
  passed on both Windows architectures. W5 9620bb10 is scoped receipt.
- D0 fifth: ce3c240ea7d4f4b3494a9b78779221b465006f75. CI
  47697901736 and OpenSpec 47697911726 passed. Fifth does not contain
  unqualified typed UIA candidates.
- W3-TEXT accepted fourth delta 298845b9af323e299d0add56d1d47c77d4ce3406.
  CI 47688096477, OpenSpec 47688099581, focused native 47688096047
  all passed. Clipboard feedback at that pin remains scoped legacy
  observation, not a C0 typed edit receipt.

## Implemented contracts

Existing C0 explicit coordinates, original C1 request ledger, engine review
state, command registry and W2/W3 authorities are reused. No new native
provider registration or production input interception is added.

- 3a03e819: selected deletion requires exact unchanged prefix/suffix and
  original native scalar endpoints. CI 47672382294 and OpenSpec 47672385631.
- dad5520b: logical grapheme review/echo and independent review reconciliation.
  CI 47678765527, OpenSpec 47678768518 passed.
- a603f92c: exact observed replacement proof, original dispatch/effect/revision
  and protected/cancel gates. CI 47679818638, OpenSpec 47679822394 passed.
- ad056f76: exact selection proof with explicit direction when available,
  native element structural review. CI 47682128899, OpenSpec 47682131943 passed.
- bd22d45a: independent RichEdit fixture; exact native run 47682462974 passed
  both architectures; actual key effects, not typed action receipts or acoustics.
- d0eee05f: explicit retired review anchor, separate native object and flat
  review, conservative rebase; incorporated in the qualified common pin.
- b6baaaa6/298845b9: original native-owner text action receipt and observed
  clipboard success; fourth qualification above.
- 21952b1592222b3b02e04163398d7c14db7265c2: fifth-compatible development
  candidate. Independent composition witness required in addition to provider
  observation; direction-constrained UIA Select refused through original
  ledger; exact original native HWND/focus/process/thread/document epoch
  clipboard comparison on existing single-flight worker. The clipboard
  comparison returns a boolean only; unrelated text is not allocated or
  retained. Original selected range, text, caret and sequence must agree.
  This is a concrete native edit-control witness, NOT authority for
  browser/virtual child objects sharing one HWND. Such ambiguous feedback
  is intentionally silent; keyboard copy/cut still passes through.
  Requires D0/W1 review before adoption. No native IME inference.

## Exact preserved failures and successor evidence

- 3952a779: native 47686932985 ARM64 clipboard effect failed with false
  reader copy announcement, artifact 16003801764. Not erased by later green.
- b6baaaa6: native 47687395843 ARM64 protected-ordinary-after failed
  independent fixture process-identity guard. TextReview passed; this is not
  a protected-content leak result.
- df262029: 47696162514 strict Windows cmp_owned failure; 47696148162
  both architectures failed scalar URI conversion before native effects.
- 8783b071d6652aacf27f72cb57a988f6a613bad9: fifth reconciled, MTA guard,
  joined worker witness, qualification plan and scalar target fixed.
  OpenSpec 47700948507 passed; CI 47700945796 failed Windows
  unnecessary_lazy_evaluations. Native run 47700946741: both builds
  and exact binary seals passed; TextReview, Protected, Notepad and
  ChromeModes passed both architectures. Actual independent DOM fixture
  setup passed. Typed selection and replacement FAILED both: actual UIA
  TextPattern2 active-caret capability unavailable. Active composition
  FAILED both: provider returned Idle despite actual DOM compositionstart
  and independently observed Japanese composing text. All three cases'
  exact before/after DOM values and selection remained unchanged. These
  are provider capability/observability failures, not proof of real IME
  idle, actual positive typed effects or physical IME qualification.
  Exact artifact IDs 16008519647 (ARM64), 16009457566 (x64). Both have
  successful scoped legacy copy/cut announcements in speech history and
  actual clipboard oracle passes.
- 21952b15: exact OpenSpec 47702130122 and CI 47702127320 passed. Native
  47702127793 completed failure on both architectures. Both actual-host
  unknown-composition refusal cases PASSED, exact C1 terminal consumed once,
  original owner joined, actual DOM composition and text unchanged.
  Positive selection/replacement and active-provider composition gates
  still FAILED both, with same exact provider limitations. Artifacts
  16010021315 ARM64 and 16009519707 x64. x64 TextReview 24/24 passed;
  actual copy/cut effects and both feedback records present. ARM64 actual
  copy/cut/paste and forward deletion passed, but copy feedback absent
  (cut announcement present); subsequent native input was refused after
  runner foreground changed to wsl.exe. Retain original failed and seven
  downstream not-reached cases; no action retry or bypass. Protected,
  Notepad and ChromeModes still passed on ARM64. Python lab 33/33 and
  fmt/diff pass. Do not transfer prior native passes to another revision.
- Next clipboard correction adds content-free rejection reasons, bounded
  read-only lock acquisition on unchanged original target/owner/sequence,
  original 150ms expiry before any payload comparison, and independent
  positive speech-history cases for actual copy and cut. No clipboard write
  or native action retry. New oracle waits for fresh reader feedback before
  opening the independent clipboard read to avoid lock contention, and still
  requires exact native contents even when reader feedback is missing.

## Sixth common extraction — 2026-12-07

D0 binding checkpoint: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7465400664.
Sixth common 1c65c13a81dd530ca816d6e35138496d31877893 passed exact
CI 47704822784 (including command stress) and OpenSpec 47704832940.

- Full W3-TEXT candidate 94670c87d0da75c766f7f2af4a10e42d3f477ad8:
  CI 47702996014 and OpenSpec 47702999218 passed. Native 47702996489
  FAILED overall both architectures; exact artifacts 16010606045 ARM64,
  16010760452 x64. Independently inspected case results: TextReview
  26/26 (including native clipboard effect and fresh feedback), Protected
  9/9, Notepad 5/5, ChromeModes 6/6 on each architecture. Typed ready and
  unknown-composition refusal passed; positive selection/replacement and
  active-provider composition failed. Retain full candidate and failed
  cases unchanged; no production typed route activation.
- D0 requested separate narrow source extraction. Published
  af9f555f12c4621f5a6a1c6b0a06c14f7f123c58 on
  review/w3-text-common-6, direct child of exact sixth common.
  Six source/harness files byte-identical to the 94670c87 blobs:
  engine.rs, engine/tests.rs, engine/text_feedback.rs,
  actions.rs, clipboard_observation.rs and live-smoke.ps1. Remaining
  two edits only register the clipboard module and two new feedback
  assertion IDs. No typed UIA provider, lab, workflow, native runtime,
  dependency or lockfile changes. Existing sixth C1 composition refusal
  unchanged. Fmt/diff/locked metadata and Python harness 33/33 passed.
- Exact native run 47709846507 SUCCESS on x64 and ARM64. Independently
  inspected artifacts 16011874507 (x64, SHA256
  fc2da6fdb197fc97a7a20844c133719f4ed4dddacd6d3c9c8008d5fb170438f5)
  and 16013475045 (ARM64, SHA256
  38c81fde58a18126109b2902321ecb254c6776061c247aea5b2e5c8b9cbf8d1c).
  Each: TextReview 26, Protected 9, Notepad 5, ChromeModes 6; total
  92 passed assertions, no failed, blocked or not-reached cases. Copy
  and cut exact native application effects and corresponding fresh reader
  feedback separately passed. Not acoustic or typed C0 evidence. Exact
  OpenSpec 47709843721 passed; standard CI 47709840757 qualification
  separately tracked. D0/W5 review required before integration.

### Original native owner prerequisite

Existing xa11y-windows IA2 ChromiumTextField::position() normalizes a
negative caret offset to zero, and selection() ignores the selection
count HRESULT and retrieves only the first range. focused() rejects
explicit protected state but does not independently prove ordinary state
on a failed native state query. These legacy acquisition projections
cannot serve as C0 typed-effect observations without stricter provider
acquisition. Do not alter the legacy reader or treat unavailable as none.

The documented IA2 contract distinguishes S_FALSE/-1 inactive caret from
an observed active offset. The original native owner must bind the
actual ordinary object and revision; require exact supported native
caret and zero/one selection observations, valid UTF-16 boundaries and
bounded same-object before/after snapshots. IA2 addSelection and
setSelection have different existing-selection prerequisites; neither
their success nor setCaretOffset alone proves the intended effect.

Microsoft documents input-context ownership constraints for IMM:
cross-thread context access is not a reliable composition witness.
UIA TextEdit composition events also originate with that provider.
Do not grant Idle from a missing pattern, null range or event absence.
An independently witnessed original native input composition state
remains required; lack of that state keeps new typed operations disabled.

References:
- https://accessibility.linuxfoundation.org/a11yspecs/ia2/docs/html/interface_i_accessible_text.html
- https://learn.microsoft.com/en-us/windows/win32/intl/developing-ime-aware-multiple-thread-applications
- https://learn.microsoft.com/en-us/windows/win32/winauto/textedit-control-pattern

Coordination: https://github.com/AllAloud/allaloud/issues/4#issuecomment-7466116785
and https://github.com/AllAloud/allaloud/issues/4#issuecomment-7466183323.

## Remaining acceptance and ownership

W1-WINDOWS / W1-HOST: attach the actual existing registered provider owner
and independently verified native input composition witness. UIA's null
composition alone is not enough; the exact private Chrome fixture
demonstrates contradiction. Existing IA2 caretOffset and selection APIs
may be evaluated by the native owner; no guessed direction, no parallel
authority, no partial rich-edit value rewrite. Unsupported or unavailable
capabilities remain explicit. Native typed effect positive, genuine
physical IME, macOS/GTK/Qt/terminal acceptance, broad native structural
navigation, all application/layout/source obligations, and integrated
DP-03 are not complete. W2/W3-WEB own original global-anchor commitment
and refetch/drain; W3-TEXT does not synthesize their coordinates or receipts.

W5: verify exact evidence per revision, architecture and case, including
original failed runs. Speech-history evidence is not acoustic evidence;
keyboard-driven edits are not typed C0 receipts. Review-only legacy
anchors use unique unchanged line matching, not persistent native identity.
Keep OpenSpec open until every applicable requirement and D0 approval.

Rollback: retain accepted D0 fourth/fifth common source, do not merge the
unqualified candidate, keep opt-in qualification separate from production.
No corpus edits, release publication, physical interception activation,
budget enlargement or oracle relaxation.
