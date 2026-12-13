## 1. Discovery and audition
- [x] 1.1 Verify current upstream release, recent forks, licensing caveats and competitor landscape.
- [x] 1.2 Add exact installed voice selection to lab audition, with fail-closed unknown/ambiguous voice and measured-audio option.
- [ ] 1.3 Validate new audition command on native GitHub Windows runners; use only preinstalled voices in ordinary CI.
- [ ] 1.4 Obtain authorized, user-installed natural voice adapter and models in disposable native x64 and ARM64 environments. Record provider/model/OS versions, provenance and hashes; no proprietary model redistribution.
- [ ] 1.5 Render and measure the selected natural voice offline, compare legacy/OneCore, interruption and longer reading. Distinguish missing endpoint, missing voice, silent output and actual success.

## 2. Product integration
- [ ] 2.1 Audit third-party SAPI failure containment and fallback. No hidden network or installation.
- [ ] 2.2 Add accessible discovery, explicit opt-in, preview, voice profile persistence and recovery UX using validated provider/voice IDs. Provider-aware lazy catalog and exact identity implemented; native UI and recovery acceptance pending.
- [ ] 2.3 Investigate HD on legitimate supported platforms, and a separately licensed local neural provider for Windows/macOS/Linux.
- [ ] 2.4 Native regression, manual listening/JAWS coexistence, documentation and signoff before merge or default changes.

## Chief implementation and acceptance gate
- [ ] Confirm stage prerequisites and exclusive ownership in docs/allaloud/architecture/work-packages.csv.
- [ ] Implement only assigned scope using contract-implementation.md; preserve legacy adapters and corpus.
- [ ] Run every applicable concrete case and distinct source obligation in acceptance.md; record exact result per provider.
- [ ] Verify rollback, performance and privacy gates; no unsupported feature counts as pass.


## Portable startup preference follow-up
- [ ] Qualify saved/fresh/safe startup policy on exact native x64 and ARM64, including actual saved file, restart, scoped overrides and missing voice; preserve existing independent recovery and provisioning consent gates.
