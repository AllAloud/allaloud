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

Fifth batch: combined branch 8f619a58 validates actual native compilation,
recovery, speech synthesis and TreeView on both architectures. Slider
speech, Tauri and several ARM64 cases remain failing. Hermetic replay
caught password navigation regression; fix restores single-line vertical
navigation without acquiring protected text. Runtime panics now signal
fail-open shutdown; stale page builds are logically canceled. See
runtime-stabilization.md for explicit CI evidence and outstanding gates.
Typing-echo lab should adapt its observation to privacy-safe logging
without restoring sensitive content. Main and corpus remain unchanged.

Sixth batch: 2f290420 full hermetic CI is green on all three platforms.
020dd9f3 addresses nested WebView2 IA2 capture and missing foreground
focus transitions; 8b5068cf adds OneCore nested worker supervision.
Combined lab 0bd7b777 corrects slider fixture units, replaces raw
typing-echo logging dependency, and gates navigation on page readiness.
See runtime-stabilization.md for run IDs, artifact diagnosis and
limitations. Do not claim native acceptance before fresh runs finish.

Seventh batch: native combined run 47004629774 (0bd7b777) fully green,
38/38 jobs. Both Tauri and prior slider/ARM64 issues resolved in that
checkpoint. New core source-epoch invalidation and audio-progress checks
need validation together with the targeted RustSec lockfile upgrades
(tokio and rustix). Advisory report now has no vulnerability or
soundness entries, three unmaintained D-Bus dependency warnings.
CI 47006528845 includes the 30-minute synthetic ingress soak. See
runtime-stabilization.md for measured latencies and limitations;
manual acceptance and latest native validation remain open.

Eighth batch: latest full platform quality gates and advisory scan green
in 47006528845; soak pending. Combined native 47006712507 36/38, only
ARM64 paced-performance setup failed (independent Beta delivery followed
by WSL foreground takeover), which also failed aggregate acceptance.
Both Tauri architectures and other native suites passed. e5236e5d adds
buffer-source-bound page actions, guarded native caret work, IA2
protected-boundary checks and SAFEARRAY validation. Keep exact failure
evidence and retest the latest source. No claim of atomic side-effect
binding or completed manual privacy/coexistence acceptance.

Ninth batch: completed stress test 47006528845 (all six jobs green).
84,716 rounds, 1,355,456 ordered focus events, 242/256 max depth,
127 us histogram upper p99. Combined CI 47008464615 green; native
47008468646 36/38, x64 delayed Home/Right edit-read race plus aggregate
failure. Both performance architectures passed. acd95212 introduces
correlated edit results and protection checks; fresh CI 47058391269.
See runtime-stabilization.md for exact evidence and limitations.
