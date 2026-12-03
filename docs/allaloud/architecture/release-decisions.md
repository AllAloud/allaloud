# Founder decision register and readiness boundary

The following architecture choices are proposed defaults allowing engineering to proceed without guessing. Founder may revise them before support/release; no decision here authorizes publishing, purchases or platform claims.

| Decision | Proposed default | Gate / re-evaluation |
|---|---|---|
| License | retain Apache-2.0, existing notices, only independently authored behavior/public API and compatible dependencies | reject incompatible code; no GPL reuse without separate founder decision |
| Shared engine | incremental Okur, one reducer, native adapters | replace only after concrete measured impossibility and migration approval |
| Engineering candidate | a7ca1dba Windows integration; e4 evidence preserved; Mac 4a separate pilot | Windows live failures diagnosed, no daily-use promotion; rollback to 778ee20b limited fallback |
| Platform | Windows 11 x64/ARM64 first-class, Mac 14+ Apple Silicon candidate, Intel conditional, Linux X11 preserved | exact build/SDK/hardware support verified before distribution; Wayland compositor-specific |
| Profiles | preserve JAWS default; independently implement familiar NVDA/Mac presets | actual command and user workflows, no branding or full parity claims |
| Voice | installed local voice first with explicit consent and stock fallback; Mac Rust opt-in until same gates | exact voice/license/offline/acoustic evidence, no silent cloud/download |
| Braille | architectural transport and translation now, hardware-specific implementation after feasibility | device availability, compatible library and blind/Braille-user consent |
| Extensions | declarative versioned profile first; no marketplace; optional script/MCP only scoped review | evidence of real integration need, threat/license approval, native broker and rollback |
| Performance | provisional stage budgets in safety-performance.md | matched hardware baseline and approval; never loosen safety to pass |
| First preview | narrow speech-first essential shell/editor/browser workflows; Office and BlindBase task-specific | founder chooses cohort; independent actual hardware and recovery gates |
| External data | no private research in public repo, opt-in local diagnostics structural by default | original transfer archive comparison only if authorized and accessible, no restricted source |

Readiness: architecture and implementation work packages are sufficiently specified to start W0 and subsequent work when explicit predecessor gates pass; no full daily-use, universal native support, acoustic/tactile or original research fidelity certification. No production code changes in architecture assignment, no runtime merge, no push. Founder need not decide future optional features to start critical work. Remaining empirical questions are acceptance/feasibility gates, not permission for agents to invent incompatible contracts. Original transfer archives could not be reopened despite filename search; preserve this limitation until a verified authorized source is available.
