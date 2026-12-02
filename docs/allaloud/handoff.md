# Handoff — initial foundation, 2026-12-02

Baseline 19be9d24. See audit.md, validation.md, feasibility.md and roadmap.md.
OpenSpec v1.13.0 initialized using official CLI; conventions inspected from
blind-base, cbvault and gigachess-rs. Historical AGENTS preserved separately.
No corpus or Rust source modifications. The first audit identified the incorrect K link-navigation test (U is correct); see validation.md. Current CI has actual failures (not all
green); use explicit `gh -R AllAloud/allaloud` because the default GH repository
can resolve to upstream. Do not access old-pc, upstream Dropbox or OpenDesk.
Local parity rerun attempted but timed out during compilation (exit 124); no local replay result. No exhaustive code review, live macOS/Office, unsafe audit,
benchmark or corpus redistribution certification completed; continue via P0
proposals. Read the findings register before selecting a task. Owner's successful
ARM64 test is a historical observation. Do not claim release readiness.

## Runtime stabilization — 2026-12-03

Dedicated branch openspec/stabilize-windows-baseline, worktree
/home/debian/worktrees/allaloud-stabilize-windows-baseline. First checkpoint
3e4f8ba2 passed workspace CI; x64 live passed, ARM64 fixture setup failed
before reader interaction. Second checkpoint 38347386 adds independent
emergency shutdown, bounded Windows native queues, page capture epochs,
modifier tracking and native speech stall detection. Follow-up bounds
settings/UI/retirement queues and reduces diagnostic content. Portable
runtime tests: 55 passed. See runtime-stabilization.md for current evidence,
CI run IDs, trade-offs, lab baseline and remaining acceptance. OpenSpec is
intentionally not archived; no production safety or parity regression claim
for the unverified native changes. Reference corpus untouched.

Third runtime batch adds scoped document/text results, independent busy-worker
watchdog, alternate speech provider recovery, OneCore and silent-history
bounds, protected-input defense, and a targeted slider echo correction.
See runtime-stabilization.md for previous revision CI, current local evidence,
limitations and lab handoff 5d1ab2c2. TreeView child identity and stale
window title remain unresolved; keep native assertions intact.
