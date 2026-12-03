# D0 engineering integration manifest — 2026-12-03

Decision: engineering substrate for C0, not daily-use qualification. Dedicated local branch integration/reconcile-reader-runtime at /home/debian/worktrees/allaloud-runtime-integration. No main merge, release, or push. Resolve the accepted parent with git rev-parse integration/reconcile-reader-runtime; freeze that full SHA in each agent launch. All existing worktrees clean at inspection. Origin fetched; inspected relevant local/tracking tips agree where published. No restricted source inspection.

## Ancestry

| Source | Exact tip | Merge base with a7 | Unique commits (a7 / source) | Disposition |
|---|---|---|---|---|
| main | 441906e18811c320589a0016503ab18506bfb10a | same | 67 / 0 | already ancestor; never use as runtime parent |
| Windows beta | a7ca1dbacd09e5294b8de74c75a565899a1ef866 | same | 0 / 0 | exact production substrate |
| stabilization | e4de81654fd717329b3e9b474ce0d2e294451e39 | d97102159fbcd6066a98415d389eb572698c642e | 40 / 1 | cherry-picked as 8cf28299; 23 lines historical evidence only |
| Windows lab | 02cce5f8fd860877865e1df8ffbc6c44f284b92b | same | 60 / 0 | already integrated |
| natural voices | 11357c659bb3fbe59c945860fb5d88a85fc0a58f | same | 35 / 0 | already integrated; cd47f705 provisioning, 615368a4 natural-first |
| Mac | 4a70c0b02fa0969a60ecd7400e5f43f237bcd51d | 441906e18811c320589a0016503ab18506bfb10a | 67 / 13 | separate pilot pending C1 |
| architecture | b71dc14609fe3da599b4de3edc24945426021869 | 441906e18811c320589a0016503ab18506bfb10a | 67 / 2 | reviewed docs/spec-only merge |
| B1 / B2 | b4804b88f14c97d319ff351ca42251f78989a202 / 72b2038ab81b57f0c54093f76dfdd6f0b359b356 | see baseline | not merged | canonical register retains authored references |

Other intermediate Windows refs are enumerated in baseline.md; all listed integration tips are historical ancestors, not another merge queue. Shared production paths between Mac and Windows: Cargo.lock, crates/okur/src/cli.rs, crates/okur/src/run.rs. Four C merge conflicts: establish-windows-validation-lab/specs/live-accessibility-testing/spec.md and tasks.md; integrate-offline-natural-voices/design.md and tasks.md. Kept all eight historical checked task lines, appended canonical gates and new spec requirement, preserved automatic provisioning detail. Other spec overlaps reviewed as additive architecture changes; Mac completed tasks remain on its implementation branch until native migration, not marked accepted here. No B1/B2 redundant proposals. Normative CSV and diagram edges verified identical; descriptive reversed dependencies removed.

## Windows exact evidence

Latest beta runs: CI 47094914997 success; native 47094921252 attempt 1 failure, both exact a7 SHA. Native compilation, workspace tests, parity, portable packages, stock synthesis, both framework suites, x64 live suites and ARM64 reader/recovery/applications passed. Five failing jobs from paginated API; individual artifacts fetched by exact ID for four. Raw logs via gh run view returned no useful lines; artifacts are the primary direct diagnosis.

| Job ID / artifact ID | Observed failure | Classification |
|---|---|---|
| 144215719196 / 15711608960 | Performance focus-sample-027 guarded Shift+Tab refused; foreground WindowsTerminal; 37 passed, 1 failed, 2 not reached in Performance; Storm 8 and LargeDocument 23 passed | hosted foreground interference, no evidence of reader regression at refused step |
| 144215719404 / 15713535612 | Advanced native-text-focus and advanced-group-setup refused Home and F2 End; foreground Terminal / wsl.exe; Advanced 16 passed, 2 failed, 4 not reached; Desktop 20, Notification 6 passed | guarded input infrastructure; not proof of native text acceptance |
| 144215719510 / 15713406562 | ChromeLandmarks web-snapshot Ctrl+Home refused, foreground Terminal; 2 passed, 1 failed, 4 not reached | hosted foreground interference |
| 144215719569 / 15713466539 | Chrome snapshot IA2 error: no Chrome_RenderWidgetHostHWND in window; foreground journal ends on Untitled Chrome | fixture activation/readiness or provider acquisition; cause unresolved; 2 passed, 1 failed, 11 not reached |
| 144218458507 / 15712888057 | consolidated acceptance red | downstream failure; exact aggregate artifact not independently reconstructed in D0 |

All red jobs remain red. No assertion weakened. Absence of evidence is not a production pass; no confirmed new production regression from these artifacts alone. Retry exact SHA with guarded foreground and browser readiness; separate actual native action and independent speech checks. Hardware/audio endpoint and real acoustic timing distinct from successful PCM; no current acoustic claim. Diagnostics retained on server /tmp/allaloud-d0.ldVIZB (ephemeral). Earlier fallback 778ee20b7a1336e0af25ca848ffb65a6614094ff, run 47066384355 attempt 2 reconstructed, 46 passed suites / 2 audio-blocked, 510 passed checks / 4 blocked, no missing/failed; aggregate was not green. ARM64 ZIP SHA256 2811b99594e95ded913a93ca79511c11e95de4dd6a1a396bc1f6c722d280c54a; x64 ZIP SHA256 7f4f16c3e0afb72564c6f19649835bc470192b06daa443b9f8540390c8fce226. Historical independently verified hashes retained verbatim, not rehashed in D0. Current candidate package not release-qualified.

## Mac migration

Non-mutating git merge-tree --write-tree --name-only 8cf28299 4a70c0b0 produced tree fb21714ad1e01e495378c6c68f9ccedc3073d37b without textual conflicts. This is a trial tree only, not a compiled or approved merge. Platform fields match current host struct by inspection; Mac uses legacy EventSink::send, its own epoch/fresh flags and sync_channel(8), while current runtime has EventSink::bounded, DocumentEpoch and worker supervision. Additive ApplicationActions defaults preserve source compatibility in principle, not semantic safety. Mac consumes accepted chords via native tap/queue, not C1 reservation. Therefore do not import into D0. After C1 acceptance integrate in disposable coordinator worktree from accepted common SHA: bring Mac native crates, AX, native fixtures/workflow and notices; merge lockfile with pinned resolution (no broad upgrade), check new objc2 dependency provenance. Preserve cfg Mac Doctor distinct from Windows Doctor with pid, Windows natural setup and reset_voice_identity, console guard, Mac first-start NoUi suppression and main-run-loop entry, non-Mac Tokio entry. Inspect all RunConfig constructors and platform cfgs. Map native epoch/fresh to C0 scope, C1 lease/commit/terminal status; keep native tap paired ownership, secure transition and bounded shutdown, owner-thread AX and main-thread speech. Retain ObjC default and opt-in Rust backend. Do not duplicate engine or queue; use additive typed action receipts, not bool as observed effect. Native smoke and physical TCC/IME/coexistence/stop/acoustic gates; preserve native tests; Intel and OS floor only with evidence. If integration fails revert isolated merge, continue pilot. W0-MAC-PILOT can qualify existing branch without shared edits. No Mac compilation in D0.

## Validation and decisions

D0 only docs/spec changes relative to a7. Strict 29/29, original C validator unchanged on C branch passed, integration validator passed all original structural/crosswalk invariants with exact historical checked-line equality replacing architecture-only zero-check rule; added Mermaid/CSV edge equality. Canonical cases 113 not run / 16 deferred, 117 supplementary, 129 capabilities, 331 source IDs, 429 source acceptance references, 18 active proposals, 28 packages. No new completed task checkboxes. No runtime build or same-candidate CI yet; existing exact-a7 CI is historical evidence only. Local disk 12 GB before, 11 GB after checkout; no heavyweight builds. No push without explicit approval of integrated spec branch, then dispatch exact SHA strict and Windows native workflows. W0-CONTRACT can start after candidate approval; W0-LAB, W0-BRL-DESIGN and W0-MAC-PILOT independently after D0. Identity separate packaging only, defer shared CLI edits. W1-ARBITRATION then W1-COMMAND after C0; C2/C3/C4 after C1 (Windows additionally W0-LAB). No BlindBase-specific workaround; compare JAWS/NVDA/AllAloud after app fixes. Natural setup remains consented, pinned, local-first and safe-start bypass; actual offline model/audio/COM isolation remain W2-VOICE. Founder decisions: accept engineering parent, authorize publication/CI, supported OS floor and preview scope, physical Windows/Mac and Braille access, independent user cohort, optional extension policy. Prior natural provisioning approval retained, no new manual-only rule. Apache-2.0 and reference separation retained.

## D0 acceptance — W0-BRL-DESIGN (2026-12-04)

Chief architecture approval accepts the design/research assignment at exact SHA
`00945e32370903736ce97e9abe32aa5ce773222f` on
`openspec/prepare-braille-architecture`. Imported by fast-forward from accepted
C0 parent `cea495c8e0d42f07c09f27cb0b7d9a5c19b53589`, retaining all three
original design commits. Scope is documentation, existing OpenSpec refinement,
synthetic fixture specifications and a documentary audit script/inventory.
Independent review reported strict 29/29, reconciliation pass, clean tree,
34 specified scenarios and 53 inventoried resources; no production implementation,
driver or dependency. Design acceptance is not native/translation qualification.

Binding D0 interpretation: louis-rs and Liblouis C remain competing candidates;
the W0 preference is a research hypothesis, not dependency selection. W4 must
compare actual pinned builds, forward/reverse translation, mapping, latency,
memory, packaging and licensing before recommending a selection. No unresolved
translation resource is approved for redistribution. Preserve Apache-2.0.

Retain conservative routing and conjunctive C0 scope/revision validation.
Generic HID/BrlAPI write success is not frame correlation. Devices without
explicit frame IDs may qualify through a future reviewed protocol-specific
solution with documented and tested device commitment and input-order evidence;
do not weaken current routing requirements or infer correctness from a timeout.
Keep host transport completion, device acknowledgement and independently
observed tactile presentation distinct. F6-33 remains a required negative case.

W0 feasibility design is accepted; production implementation and physical/user
qualification remain NOT RUN. W4-BRL is NOT AUTHORIZED TO START: accepted
W0-CONTRACT plus W1-COMMAND, W2-OUTPUT and W3-TEXT dependency readiness must be
established in the authoritative integration lineage and port-owner review
completed first (W1-ARBITRATION is a transitive dependency). W1 implementation
branch evidence alone is not integration acceptance. W2-CONFIG coordination
required for settings. W5 physical qualification remains independent. No Braille
dependency for G2 speech-first release or other platform speech gates.
No canonical IDs, dependency graph, historical task status or acceptance status
changed. Founder decisions recorded in release-decisions.md. No main merge,
publication or production code changes authorized by this decision.

### Independent D0 integration recheck

Rechecked integration commit e0efd575305ef35ccce43edec84cc3e74bce103f:
accepted design 00945e32370903736ce97e9abe32aa5ce773222f and C0
cea495c8e0d42f07c09f27cb0b7d9a5c19b53589 are both ancestors.
All production code, Cargo manifests/lockfile, tests, corpus, CI and license
files match C0. Strict OpenSpec 29/29, reconciliation, whitespace and
reference-separation checks passed. Independently counted F6-01 through
F6-34 (34 unique scenario definitions, not executed tests) and 53 unique
inventory rows (1,104,340 recorded bytes); all SHA-256 strings have valid
format, all recorded include targets exist, all rows remain REVIEW REQUIRED,
two German dictionaries have unresolved header hints and one Spanish table
has an LGPL-3.0-or-later hint. No upstream content was refetched, no legal
clearance or translator qualification inferred. Clarified earlier engine
preference wording without changing accepted scope or dependency gates.

Current C1 implementation branch openspec/semantic-runtime-admission-impl
at c9ba423f16de0ed0491f42344737f57bd035cfc9 shares exact C0 parent;
no changed-path intersection with the Braille integration at inspection.
Do not merge or alter C1 until its own acceptance; later integrate by
normal reviewed merge, preserving both lineages. No W4 launch.
C0 exact-SHA hosted strict CI 47190205510 and OpenSpec 47190215837 passed;
native Windows 47190221615 failed ARM64 Performance, x64 Applications and
consolidated acceptance. These are historical C0 results, not fresh Braille
tests. No new build or CI dispatch for this docs-only review. Remote
integration remains at C0 pending publication of later accepted changes.

## D0 acceptance — W1-ARBITRATION (2026-12-04)

Chief architecture acceptance: production ac28210b147f4567906691b49921ba8010dccf70;
final evidence 5a537cffa4abddb20ed96dc87ad5631fb5b4afdb. Integrated by two-parent
merge 024491a9894e7f71b59b59b16bd7f16ba72b85fd (first parent
ac4d38948845ff0785cd8fd6c19327d4355a1156, second parent final evidence).
Both C0 and W0-BRL-DESIGN histories retained. Production crates, manifests,
lockfile, tests, workflows, agent gates, license and reference corpus exactly
match qualified production SHA; evidence-only follow-ups touch two Markdown
files. Braille design, its OpenSpec and founder release decisions unchanged.

Verified GitHub CI 47219580284 at exact production SHA: all eight jobs success,
including soak job 144658523346; separate OpenSpec run 47219584793 success.
See define-semantic-event-arbitration/final-acceptance-review.md under
openspec/changes for exact provenance and limitations. Corrected 1800-second
compatibility ingress soak: 26,986,560 mouse offers (18,890,592 delivered,
8,095,968 intentionally shed), 1,349,328 essential focus observations ordered,
84,333 stale pages discarded, 84,333 current pages delivered, 242/256 queue
high-water, 542,710 charged bytes peak, zero retained ingress charges after
each completed round, zero faults/order failures. This is synthetic ingress,
not physical keyboard, native workload or acoustic evidence. IA2/AT-SPI
historical parity unchanged; no new accepted divergences.
Fresh merged-tree checks: strict OpenSpec 29/29, reconciliation, formatting,
whitespace, reference separation and exact production-tree comparison passed.
No additional heavyweight local build; new integrated hosted CI requested
separately from historical qualified evidence.

W1-COMMAND is authorized to start from the published D0 integration commit
containing this record, not from the isolated C1 branch. Use
docs/allaloud/architecture/w1-command-runtime-handoff.md as binding handoff;
canonical change unify-semantic-command-profiles. Own command admission and
native-neutral input pairing interfaces, not native adapters or W2 output.
Require nonblocking reservation and atomic command publication/owned-down
decision, independent stop, repeat/up pairing, fresh original leases and
one terminal outcome. Implement controlled disarm/resync/rearm; evaluate
ordinary foreground-transition frequency and availability under conservative
retirement, using deterministic stress fixtures and subsequent physical
qualification. Never relax ownership fences solely to improve availability.
Do not activate mixed legacy-key/typed-observation operation as qualified
production. W2-OUTPUT must fence final publication with output epochs,
independent stop, tagged callbacks and native-dispatch revalidation; logical
reduction entry cannot retract submitted speech. Native adapters must prove
provider authority, original lifecycle tickets, permissions, key pairing and
independently observed effects. C1 arbitration acceptance is not completion
of W1-COMMAND, native activation, physical safety or W2 output qualification.

Separate lanes: Mac pilot 252eb385489e84b4362fda20e24b338dd0dd16f5 clean,
native hosted run 47190383585 success; merge-tree probe against C1 merge
found three conflicts in implement-macos-native-foundation design, spec and
tasks. Resolve only in separately reviewed Mac integration after native
adapter boundaries and owner review, preserving canonical historical
checkboxes; no physical or C1-native migration claim from existing pilot.
Windows lab 5e8f4d2468fc25cb062d930c7267dccc25ff11f9 has owner work in
progress; run 47229377000 ongoing at inspection, earlier two runs failed.
Do not change either worktree. C0 native failure remains historical, not
evidence against this merged candidate. No W4 Braille start; no main merge
or archive.

Rollback: preserve pre-C1 integration ac4d38948845ff0785cd8fd6c19327d4355a1156
(includes Braille). For investigation use separate detached worktree; for
published rollback, first disarm typed operation and revert dependent
W1/W2/native commits, then revert D0 acceptance record and
git revert -m 1 024491a9894e7f71b59b59b16bd7f16ba72b85fd, after checking
first-parent ancestry. Rebuild/requalify and restart from a known safe
artifact; no force push, in-process resurrection or other worktree reset.
