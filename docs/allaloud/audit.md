# Initial independent technical audit — 2026-12-02

Scope: clean main at 19be9d246e6b228d19589708d7114291027788c4; 2,275 commits,
18 workspace members, 227,085 Rust lines including tests and vendored code.
Server: 10 GB free, target 1.1 GB, corpus 1.4 GB. No runtime or corpus changes in
this audit. This is a targeted initial review, not an exhaustive line-by-line or
security certification. The findings register tracks remaining investigation.

## Evidence tiers
L = independently inspected live CI outcome (synthetic desktop); R = independently
inspected recorded replay run; S = source/manifest evidence, not live behavior;
H = historical upstream or owner observation; U = unverified. A pass in R cannot
prove native driver coverage. A green compile cannot prove functional access.

## Architecture and boundaries
Manifest-derived dependency map (arrows mean depends on; platform cfg and test
dependencies differ):
- okur -> core, runtime, windows-model, windows/Linux drivers. Entry main.rs:5-8
  dispatches only Windows and Linux; run.rs:142ff is shared setup.
- runtime -> core, ui-model. Ports for hook/events/synthesizer/UI; host.rs:393ff
  creates engine and event channels. Speech on a worker; UI out of process.
- core -> ui-model: AOM, cursor, linearization, engine, commands and settings.
- windows -> core/runtime/model/windows-model/ui-model/xa11y[-windows]: UIA,
  IA2, keyboard, speech and OS actions. windows-model -> model/core/xa11y-windows.
- Linux -> core/runtime/model/linux-model/xa11y-core/xa11y-linux.
  linux-model -> core/model/xa11y-core. The shared web pivot exists:
  linux-model/src/page.rs:4-16 uses okur_model::web::web_to_aom, not a direct
  windows-model dependency. Do not repeat the older AGENTS.md coupling claim.
- model -> core/xa11y-core: element, event_model, snapshot, web.
- ui -> ui-model: platform native controls/IPC data. setup -> windows; speech-recorder
  is separate reference tool. corpus -> core/model/windows-model/linux-model/xa11y-core;
  lab -> corpus/core/runtime/windows-model, Windows lab dependencies. Lab is not
  the shipped screen reader.
- xa11y facade -> xa11y-core and OS backends; each backend -> xa11y-core. Vendored
  from 0.15.2 MIT; keep provenance. macOS ax.rs, input.rs, screenshot.rs and
  exception_safe.m exist, but no okur-macos crate or runnable port.

Strengths: separate replayable models from native driver; canonical recorded parity
ratchet; native accessibility rather than DOM scraping; isolated speech worker/UI;
shared web representation; native ARM64. Keep these. The core depends on UI
message types and carries historically Windows/JAWS-oriented policy; assess
semantic separation rather than introduce abstraction solely for aesthetics.

## Functionality inventory (conservative, seven categories)
1 live independently verified; 2 recorded replay verified for represented cases;
3 implementation with insufficient live tests; 4 partial; 5 planned; 6 missing;
7 unknown/manual. R is suite-level evidence, not per-feature completeness.

| Feature | Category | Evidence / qualification |
|---|---:|---|
| Window title, focused button, Tab, dialog, edit focus, browser heading | 1 | x64 synthetic live CI, not ARM64 |
| Browser link quick key | 4 | live x64 timeout; test sent wrong key, corrected in follow-up; live rerun pending |
| Virtual cursor, browse/forms modes, character/word/line/paragraph, tables, headings/link lists | 2 | replay engine and upstream what-works-today; per-scenario mapping still required |
| Word, Excel, Explorer, Settings | 3 | upstream handoffs, app-specific source; no independent live Office/OS matrix |
| Other Office apps, Outlook | 7 | upstream README says Outlook unverified, app shortcuts missing |
| SAPI native speech | 1 | smoke both architectures; not a speech quality/latency test |
| Voice profiles, punctuation, typing echo, dictionary, application settings | 3 | upstream inventory and core settings; native UI acceptance pending |
| Multiple languages and voice switching | 7 | catalog/voice support does not establish language completeness |
| OCR, mouse/review cursor | 3 | upstream Windows OCR/review claims; live tests required |
| Braille | 5 | upstream README future work |
| Picture Smart, PDF/scanner OCR | 5 | upstream README gaps |
| Linux executable/AT-SPI/X11 | 3 | Linux check and prior CLI observation; live lab incomplete |
| Native macOS reader | 5 | no runtime dispatch; AX backend source exists |
| Settings UI accessibility, install/uninstall, secure desktop | 4 | upstream UI/installer; unsigned portable build, secure desktop not qualified |
| Stable external extension SDK | 5 | upstream proposal; no verified public contract |
| BlindBase | 7 | owner's positive ARM64 observation H; no repeatable synthetic integration suite |

## Verification methodology
corpus/parity-baseline.json at audited SHA: matched_steps 12818, total_steps 13414,
accepted_divergences 392, errors empty. parity.rs:7-8,102-144,827-890 describes
ratchet and generated baseline; regression and staleness checks. Recorded JAWS
multi-trial speech and platform traces are converted to engine events, then
compared against observed variants. The spoken-recorder measure is separate from
history text; divergence handling changes denominator. No coverage denominator
for all JAWS features exists. Recorded scenarios can contain JAWS's own dialog
events even if equivalent Okur UI is absent (upstream 2026-11-10 handoff explicitly
documents Run Okur Manager). Live tests must assert actual input/OS events, UI
and output, not just parity. Audit corpus provenance and redistribution before
expanding; preserve inherited files and hashes; do not contact upstream lab.
Reference sampling bias (Chrome, Windows, English, tested fixtures, missing Office
versions and real apps) requires quantified scenario inventory, not a percentage
of product functionality.

## Reliability, safety and performance
host.rs:393-401,549-558 uses unbounded channels; generation-based rejection of stale
buffers and off-engine construction are valuable but do not bound producer pressure.
host.rs:531-533 logs event listener startup failure; inspect degraded-state recovery
and user notification. host.rs:559-569 guards engine panics; catch is not proof
state remains coherent. Windows event_capture.rs:562,593,1509 documents timeout
calls; 2371 notes thread blocking on UIA. Upstream Linux review 2026-11-08 records
synchronous whole-page reads, parent reads, fixed depth caps, and keyboard risks:
reproduce against current code, not assume all remain. Historical 25k-node
buffer rebuild estimates in host.rs:543-553 are not fresh measurements.
No new latency, CPU, RSS or soak benchmarks executed. Proposed instrumentation:
monotonic timestamps at key capture, queue, engine, speech dispatch and audio
onset; p50/p95/p99, queue high-water, dropped/coalesced events, RSS, idle CPU;
1000 transitions and 30-minute synthetic event soak, native release builds,
document size and OS/CPU/voice recorded. Measure baseline before setting budgets.
Check hot lock duration, FFI lifetimes, COM apartment and AX thread confinement,
cancellation, cross-process UI failure, modifier release and hook fail-open with
explicit crash injection. No exhaustive unsafe/dependency audit done; record in
findings. User should retain another reader. Do not qualify elevated/secure screens
from unsigned portable package.

## Findings register
| ID | Severity | Evidence | Consequence / next action |
|---|---|---|---|
| F01 | High | tests/windows/live-smoke.ps1:71-74; CI 46975283846 | x64 timeout: test sent K, which command.rs:571,1309 maps to PlaceMarker; U maps to unvisited link at :556,1311. Correct harness; rerun and capture focus/mode if still failing |
| F02 | High | live-smoke.ps1:47-50; desktop-fixture.ps1:28-33 | ARM64 MainWindowHandle readiness not equivalent to visible title; capture fixture stdout/stderr, wait for expected visible titled window/process, verify architecture; root cause not proven |
| F03 | High | live-smoke.ps1:75-88 | any earlier exception skips graceful-stop check; separate shutdown acceptance from navigation, keep forced cleanup and failure visible |
| F04 | High | host.rs:393,398,549,554,558 | unbounded queues can grow under storms; measure high-water and introduce bounded/coalesced policy preserving focus/control events |
| F05 | High | host.rs:531-533 | listener failure warning may leave silent navigation; test loss/reconnect, announce degraded mode without swallowing keyboard input |
| F06 | High | .github/workflows/ci.yml portable continue-on-error | portable regression can be hidden; split mandatory portable tests and OS build, keep experimental live checks explicitly reported |
| F07 | Medium | ci.yml integrity interpolates event fields into shell; checkout credentials default | reduce injection/credential exposure; use env variables and persist-credentials false, audit action pinning |
| F08 | Medium | baseline-build.yml single Windows job builds then tests | harness-only rerun recompiles release; separate same-SHA artifacts and live stages, validate machine/hash and retain diagnostics |
| F09 | Medium | main.rs:5-8; no macOS reader crate | AX backend alone does not provide an operational reader; stage native driver |
| F10 | Medium | engine.rs 4614 lines, cursor.rs 4163, native_focus.rs 2988 | large stateful modules increase review risk; map responsibilities, extract only under parity/live tests |
| F11 | High (audit gap) | PRIVACY.md; speech log in live-smoke.ps1:45; corpus and reference tooling | diagnostic logs can contain UI text and key text (host.rs:509-523); synthetic-only public logs; audit redaction, provenance and dependencies before distribution |
| F12 | High (audit gap) | Windows/Linux hooks and FFI, setup, control paths | verify fail-open on crash, secure desktop/elevation limitations, stuck modifiers, single-instance shutdown; do not claim certification |
| F13 | Medium | historical Linux review; native tests absent | synchronous tree reads/Wayland support and reconnect need current-source and native verification |
| F14 | Medium | check-pre-commit.ps1:50-137 and ci.yml | layer/structure ratchets not visibly mandatory CI steps; independently verify invocation and add explicit gates if missing |
| F15 | Medium | parity.rs baseline and upstream 2026-11-10 handoff | replay may hide missing own UI and native driver defects; establish feature-to-scenario matrix |
| F16 | Medium (audit gap) | Cargo.lock, vendored xa11y, native FFI | perform advisory/license scan and focused unsafe review with line-level register; no conclusion of vulnerability yet |

## Decision
Continue on this foundation, not a rewrite. Windows engineering maturity is promising
but experimental operational readiness. A safe daily-driver claim requires live
recovery and real application matrix. See validation.md, feasibility.md and roadmap.md.

## Stabilization follow-up — 2026-12-03

F04, F05, F12 and F13 have partial source-level fixes on the dedicated
stabilization branch; F11 and F16 remain open. See
[runtime stabilization checkpoint](runtime-stabilization.md) for the updated
findings, queue inventory, synthetic measurements, and explicit acceptance gaps.
