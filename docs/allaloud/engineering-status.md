# Engineering status and source disposition — 2026-12-27

This snapshot describes exact evidence, not release qualification. No runtime source was changed in this documentation consolidation. See the [roadmap](roadmap.md) for the sole implementation sequence and [handoff](handoff.md) for starting work.

> **Current checkpoint (2026-12-31):** The table below is the December 27 historical disposition. For current integration and the precise correction to prior Linux browser qualification, see the [current streaming/native Linux checkpoint](streamed-say-all-linux-productivity-evidence-20261231.md) and [active roadmap](roadmap.md).

## Historical evidence at the December 27 snapshot

| Source or evidence | Exact identity | Disposition |
|---|---|---|
| Public default branch | [f99dd88b](https://github.com/AllAloud/allaloud/commit/f99dd88ba0f64801c062a39f5580f0f17ad124a2), Dec 23 branding | Baseline for current repository presentation and governance; [CI 51445069672](https://github.com/AllAloud/allaloud/actions/runs/51445069672) passes basic tests, not a qualified native reader. Keep. |
| Common coordinated runtime | [dbfad15a](https://github.com/AllAloud/allaloud/commit/dbfad15a1d676dddba7c00a5998261127709cc3e), integration/reconcile-reader-runtime | Read contract and acceptance ledger; selectively reuse typed runtime, settings, lifecycle, event publication and output policies. Divergent history, no blind merge. |
| Common preview review chain | [06ed1667](https://github.com/AllAloud/allaloud/commit/06ed16672df4b7aa38647104d86d76d5b82e5968), [dca81f36](https://github.com/AllAloud/allaloud/commit/dca81f36002b7579de9a2e971b8c6e2541f76125), [a4290402](https://github.com/AllAloud/allaloud/commit/a4290402b45b3da9c6ad1370c218c0db5163b730), [f75296a8](https://github.com/AllAloud/allaloud/commit/f75296a8a659353b1a9ee44b47e40bbc5853d405) | Historical reviewed increments 11–14, not a blanket Mac integration receipt. Keep until selected contracts and evidence are recoverable. |
| Latest reviewed Windows native candidate | [415ba944](https://github.com/AllAloud/allaloud/commit/415ba94475413d12d17c333644590265afd1d63a), review/alpha-supervised-portable-prerequisites-25 | Keep as primary native Windows admission input. [49419077201](https://github.com/AllAloud/allaloud/actions/runs/49419077201) built ARM64 binaries/sealed supervisor bundle; six benign cases passed; actual ordinary-reader gate intentionally not run. Artifacts unavailable at snapshot; narrow rebuild required if not durably recoverable. |
| Preceding Windows CI | [870b7758](https://github.com/AllAloud/allaloud/commit/870b7758896a59e912923c70e771699c2951eec1), [49388664218](https://github.com/AllAloud/allaloud/actions/runs/49388664218), [49400779270](https://github.com/AllAloud/allaloud/actions/runs/49400779270) | Executed core CI jobs and native guest-only x64/ARM64 static builds passed; stress/soak and native coverage families skipped. Not authorized functional packages, not current activation input. Keep receipts. |
| macOS native migration remote | [df2e6f5b](https://github.com/AllAloud/allaloud/commit/df2e6f5b83a7e90f4fb64c40fffe46d7d819a6c5), openspec/migrate-macos-native-safety | Keep as durable remote reference. |
| macOS native migration local only | 83ac403f06406ce37513e832a98d1f29dad71b78 (172 commits ahead of remote df2e6f5b); platform-only review point 44ed4ac629fcac655a92afb0296dc7fbad6db68a | Preserve local refs and source; do not infer remote availability or qualification. Local platform-only review and lock audit passed, native Apple SDK compile and actual input/events/audio/VoiceOver remain unrun. Selectively reconcile with reviewed common source; do not publish local-only material without provenance and owner review. |
| Older macOS pilot | [252eb385](https://github.com/AllAloud/allaloud/commit/252eb385489e84b4362fda20e24b338dd0dd16f5), [47190383585](https://github.com/AllAloud/allaloud/actions/runs/47190383585) | Native classifier tests and provider restart observations; not actual ordinary reader. Preserve as historical evidence. |
| Multilingual proposal | [103997bd](https://github.com/AllAloud/allaloud/commit/103997bdaf921480df1a450b833e3c9080471a8b), openspec/establish-seamless-multilingual-speech | Evidence/specification input for beta; ML-01–09 are first-beta gates, native criteria not yet executed. ML-10–11 later. |
| Linux and other specialized review branches | experimental native and research history | Preserve; not an initial beta target. |

### Native evidence vs remaining gaps

- Windows: [standalone audible founder tests](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7691907050) reported OneCore onset 89 ms and Microsoft Aria Natural SAPI5 444 ms; not an ordinary-reader run. [No-hook helper](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7711031491) cleanly exited with output EOF. Settings save/restored audible rate was observed, but restart exit 1 and complete retirement remain unresolved. Real Settings Center rendered in hosted x64; ARM64 foreground admission failed in historical runs. Correctness and live speech from a real app, native independent stop/hook release, equal-text notification identity, ordinary browser, private app workflows and complete restart remain open.
- macOS: native adapter source includes AX lifecycle/actions, keyboard policy/tap, event refetch, speech providers and callback work; platform-only source/lock review is not native qualification. Must build on Apple Silicon; demonstrate actual permissions, secure-input refusal, event and keyboard restoration, real speech/acoustics, app tasks and incumbent coexistence. No additional screen-recording permission by default.
- Shared: retained inherited functionality plus progress on typed safety and bounded work does not establish daily usability. [Common preview acceptance ledger](https://github.com/AllAloud/allaloud/blob/dbfad15a1d676dddba7c00a5998261127709cc3e/docs/allaloud/architecture/developer-preview-acceptance.csv) lists partial/HOLD Windows and blocked native Mac/Linux rows. No supported release.
- Linux (separately authorized milestone, 2026-12-29): [Linux capability map](linux-xa11y-capability-map-20261229.md) and [Linux Xvfb qualification ledger](linux-native-qualification-20261229.md) qualify an X11 + AT-SPI2 + Speech Dispatcher/SSIP + GTK 4 Control Center vertical slice on hosted Ubuntu 24.04 x64 & ARM64 (`CI 52630050652`, 7/7 green) on unmodified crates.io `xa11y* = 0.17.2` with portable `.tar.gz` archives. Physical Linux X11 desktop/audible/IME/Orca acceptance remains open, and Wayland remains explicitly on **HOLD** (fail-closed reader capture, fail-open ordinary input).

## Consolidated branch structure and source admission

As of 2026-12-27, only `main` and `integration/xa11y-upstream` are active remote branches. [archive/branches-20261227](https://github.com/AllAloud/allaloud/tree/archive/branches-20261227) is a **non-release archive pointer tag**, not a source merge: its manifest records all 153 prior public branch heads (151 unique tips). Each old SHA was independently verified reachable from the tag and a separately restored private git bundle. Recover individual refs from `branch-heads.tsv` or inspect the immutable commits above; never merge the archive pointer tree. Main's recent branding and governance are preserved. The integration branch begins from the new documentation baseline and intentionally contains no unreviewed native merge.

The coordinated runtime, reviewed Windows candidate and Mac source, common increments 11–14, multilingual proposal, older pilot and fixture receipts are still important as source/evidence references, not active competing implementation branches. The one integration implementer produces a file/commit-level admission ledger (reuse, reimplement, defer, reject with reason), preserving provenance and independent tests. The previous private local-only refs and uncommitted/untracked worktree evidence have been separately backed up with exact identities and working-file checks; they must not be pushed as part of cleanup. Consult the authorized private archive on aiserver where required. Maintain the same privacy boundary in any future restoration. Do not mechanically merge diverged branches or infer native readiness from green historical CI.

### Issue disposition

| Issue | Treatment |
|---|---|
| [#1](https://github.com/AllAloud/allaloud/issues/1) | Closed as superseded by #3; the underlying problem is not claimed fixed. |
| [#2](https://github.com/AllAloud/allaloud/issues/2) | Open: genuine equal-text UIA notification defect; foundation and Windows beta tests. |
| [#3](https://github.com/AllAloud/allaloud/issues/3) | Open: bounded native document publication; foundation and native application acceptance. |
| [#4](https://github.com/AllAloud/allaloud/issues/4) | Open: unresolved native text/focus checkpoint, to be verified during convergence. |
| [#5](https://github.com/AllAloud/allaloud/issues/5) | Open: actual Edge/Firefox native regressions; qualify in Windows phase. |
| [#6](https://github.com/AllAloud/allaloud/issues/6) | Closed as historical agent coordination superseded by canonical roadmap; technical gates retained. |

No open pull requests at consolidation. The roadmap and active phase OpenSpecs, not historical issue-comment chains, govern the new work. Genuine issues remain open until exact native reproduction and regression evidence support closure.

## Historical documents

The initial audit, feasibility, validation and Windows evaluation notes, upstream guide, all earlier handoffs, evidence, benchmark results and existing OpenSpec changes remain historical inputs. They do not authorize recovery of private upstream infrastructure, live execution, or automatic archival. Preserve their bytes; use the current roadmap/ADR and independently requalify relevant requirements. Evidence tiers and privacy guidance continue to apply.
