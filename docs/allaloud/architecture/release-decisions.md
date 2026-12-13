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

## W0 Braille design accepted — D0, 2026-12-04

The design at 00945e32370903736ce97e9abe32aa5ce773222f is accepted as feasibility
input, not dependency, device or release approval. The following founder
decisions remain open:

| Decision | Required evidence before approval |
|---|---|
| Licensing and distribution | Review LGPL helper/shared-library/static-link obligations, exact engine/transitive licenses and table include closure, including unresolved German generated dictionaries and Spanish LGPL-3.0-or-later computer table. No unresolved resource redistribution. |
| Translation selection | W4 comparative validation of pinned louis-rs and Liblouis C; independent linguistic goldens, bidirectional mapping, native target builds, measured latency/RSS and package replacement/rollback. No frozen dependency. |
| Hardware acquisition | Founder-approved access/loan or budget, representative 20/40-cell devices and firmware/transport matrix; no purchase or manufacturer outreach without approval. |
| Physical qualification | Independent Braille users, actual OS/arch/device routing, ownership/handover, recovery, protected lifecycle and tactile observation; separate from virtual fixtures and host write results. |

D0 and shared port owners must additionally review any protocol-specific routing
correlation solution, the distinct preparation and acknowledgement latency
targets, and W4 interface/worker limits. Speech-first release readiness remains
independent of Braille. W4 launch requires accepted shared command, text and
output dependencies, not merely completion of this document.


## Founder-approved multilingual closed-alpha gate — 2026-12-13
English/Hebrew/Russian seamless automatic speech, including mixed and
unmarked single words, RTL and ordinary navigation, per-language voices
and rates, offline continuity and interruption/recovery, are P0 for the
first Israeli closed alpha. VoiceOver is the behavioral quality target;
JAWS remains the primary command/navigation reference. Research begins
now; production integration follows accepted settings persistence and
D0/W2 design approval. Internal engineering preview scope is unchanged.
No native parity or release claim before independent ML-01..09 plus
existing applicable safety/app/packaging acceptance.


## Founder-approved GUI direction — 2026-12-13
Keep native Windows settings through the first usable beta, GTK4 Linux,
the shared Rust model and independent helper; preserve native recovery
even if a future main renderer changes. Improve UX without migration.
macOS renderer was absent at inspected 83ac403f. Deferred
evaluate-accessible-cross-platform-ui-renderer compares native AppKit
and GPUI Kit before substantial Mac renderer investment. Actual incumbent
reader/keyboard, RTL, low-vision, graphics failure and native ARM64 evidence
required. No migration now or new Windows release dependency.
