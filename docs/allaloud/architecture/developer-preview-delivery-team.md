# Consolidated Developer Preview delivery team — 2026-12-07

Owner direction: fewer agents, larger end-to-end assignments.
Binding instructions: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7494700493

This replaces the active staffing plan, not OpenSpec package identities,
historical evidence, technical dependencies or any acceptance gate.

## Five active roles

| Role | Delivery ownership | Completion milestone |
|---|---|---|
| D0 | Product, integration, exact adoption, release acceptance | Independent safe founder-testable preview per platform |
| W1-WINDOWS | All native Windows adapters, native voice and UI, packaging | Actual ARM64 then native x64 preview, DP gates, accessible rollback |
| W1-MAC | All native Mac and Linux adapters, voice and UI, packaging | Mac first, eligible Linux work during Mac external blockers; separate platform acceptance |
| W2 | Shared runtime/host, core/model, output, document/refetch, text/review, settings/localization | Coherent shared product candidate, justified fixes, cross-platform regression and safety |
| W5 | Independent lab, native qualification, application fixtures, BlindBase, package/evidence verification | Complete independently observed product tasks and per-platform acceptance report |

W1-HOST, W1-LINUX, W3-WEB, W3-TEXT and W3-APP (including
W3-BB and fixture lanes) transfer ownership to W2, W1-MAC and W5.
One final concise handoff: exact source, branch/worktree state,
qualified and unqualified scope, remaining material blockers, evidence.
Then pause standalone work. Do not delete branches/worktrees or
close changes merely because staffing changed. No parallel competing
edits. Former owners are consultants only on explicit D0 request.
Braille, extensions and optional natural-voice expansion deferred;
ordinary settings and installed system voice remain required.

## Milestone execution

Windows: preserve exact ARM64 seal 41e4e6bb/artifact16094120583.
Finish actual benign dedicated console stop + independent live handle
preflight, selected native route, completion before interruption,
acoustic witness separately. Remote Ctrl+C failed; actual console
operator remains a concrete prerequisite. Do not rebuild just to
avoid that prerequisite. Complete ordinary preview functionality,
actual BlindBase, privacy, coexistence and rollback. Native x64 separate.
The x64 large-document first-fault diagnostic b01f8a70/47905623683
passed, but did not establish original intermittent failure cause.
Preserve the failure and investigate only justified changes.

Mac: recover reviewed patched local44ed4ac6, ordinary publication
approval still unavailable. Hosted Apple Silicon artifact and actual
AX/input/AVSpeech evidence, functional native preview and safe recovery.
Linux: recover exact reviewed f7584419 six-test source; normal operator
approval remains required. Complete supported X11/AT-SPI/SSIP
qualification, no general X11 assumption or Wayland claim. Mac and
Linux separately accepted; do not serialize otherwise eligible work
behind an external Mac blocker. Reassignment cannot bypass a denial.

Shared: stable runtime06ed1667, harness dca81f36, one owner for
shared host and semantics. Fix demonstrated product blockers, original
authority/ownership, speech and ordinary text/navigation/settings.
No speculative architecture or repinning for test-only changes.
W2 coordinates native adapters with their respective owner; W5 tests
independently, does not edit product logic or weaken oracles.

W5: maintain exact 52-row evidence, actual board and text state,
independent native speech/stop and recovery, full required DP gates.
Fixture/oracle changes separately justified. One independent
verification instead of duplicate reviews by multiple implementers.

## Operating rules

Milestone reports only: implemented user-visible capability, exact
ref, tests actually run, evidence, remaining material blocker and next
deliverable. Continue compatible work without repeated approvals.
Immediate escalation for safety/privacy/access/approval, breaking
shared changes or disk floor. Heavy builds hosted; aiserver minimum
5 GiB free. No personal data in public receipts. Founder Mac and ARM64
VM testing authorized for assigned agents with exclusive coordinated
sessions, no local development/build beyond existing constraints,
installation, elevation, configuration changes or incumbent interference.
No activation, main merge or public release without founder approval.
The coordinator has issued work directions; no claim of terminating
or launching separate agent sessions.


## Dedicated multilingual research lane (2026-12-13)
W0-ML-RESEARCH: one bounded design/evidence agent, reporting to D0 and
coordinating with W2/W1-WINDOWS. Work only on aiserver in
allaloud-multilingual-speech, branch openspec/establish-seamless-multilingual-speech.
Own new change docs, synthetic language fixtures and isolated research
prototypes; no edits to active Windows/shared runtime or their CI.
Read-only exact source inspection allowed. Heavy experiments hosted
after review; no Mac/VM access without new explicit owner permission.
W2 retains shared implementation ownership and W1-WINDOWS native adapter
ownership; D0 assigns implementation after accepted persistence and design.
W5 independent acceptance responsibility is retained by D0's current
allocation, not a new parallel native owner. No release or source merge.
