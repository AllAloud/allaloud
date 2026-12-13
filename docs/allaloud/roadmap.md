# Development roadmap

Proposals are pending approval. Do not implement speculative runtime changes in
the foundation task. OpenSpec is the authoritative active task list.

| Order | Change | Dependency / acceptance |
|---|---|---|
| P0 | establish-windows-validation-lab | None; diagnose both live failures, independent test stages, preserve gates |
| P0 | stabilize-windows-baseline | validation lab diagnostic contract; fail-open, shutdown, stress and real app acceptance |
| P0 (Israeli closed alpha) | establish-seamless-multilingual-speech | research now; implementation after selected settings persistence/restart and W2/D0 interface approval; offline English/Hebrew/Russian and actual user evidence |
| P1 | implement-macos-native-foundation | approved design, stable runtime ports and safety contract; real Mac vertical slice |
| P1 | establish-blindbase-integration-testing | validation lab; synthetic fixtures in public CI, real app only authorized local |
| P2 | establish-allaloud-identity | Windows packaging and recovery gates; systematic name/settings/manifest migration |
| P2 | prepare-cross-platform-extension-architecture | native runtime boundaries, provenance and threat model; declarative pilot only |

Parallel: CI agent and safety/source-review agent can work on separate files
with agreed diagnostics. macOS design/permission research can proceed independently,
but no large implementation before approval. BlindBase synthetic fixture design
can run in parallel; actual private integration manual only. Identity inventory
can proceed now; renaming after packaging baseline. Extension design after port
contract; no network dependency. Use separate branches/worktrees, no shared target
copy or corpus duplication, no private runner for untrusted PRs.
Human checks: ARM64 Parallels with fallback reader, Windows x64 real Office/Explorer/
browser, shutdown/coexistence/elevation; macOS accessibility permission, VoiceOver
coexistence, secure input and speech; accessible installer and recovery.


Founder decision 2026-12-13: VoiceOver-quality automatic mid-sentence
language switching is a first-cohort product requirement. The narrow internal
engineering preview remains independently deliverable. Israeli closed alpha
requires ML-01..09 in establish-seamless-multilingual-speech plus existing
ordinary task, recovery and packaging gates. Research runs in parallel;
do not redirect the current Windows stabilization owner or block safety work.


Deferred GUI research: evaluate-accessible-cross-platform-ui-renderer
after native Windows UX/initial feedback and before substantial macOS
renderer investment, subject to D0 scheduling. Keep native recovery and
shared settings semantics. Not a prerequisite for current preview.
