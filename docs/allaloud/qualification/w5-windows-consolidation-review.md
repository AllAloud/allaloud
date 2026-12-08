# W5 — combined Windows and shared settings review candidate

2026-12-08. Proposed review branch, not D0 adoption or release.
Original W1 checkpoint 1721fc80c3f6fac3d1a433d31925d519a8ecc269;
original W2 checkpoint e5f289067eb89815772c374624e9382d1f0c91c6.
Merge ec8497f465e2f9995a3fcde02656ab3eb6772c5f;
independently computed merge tree c23544e59fc3f70752d878a448daed97c55b2bf9.
Lock ca9033786299b4d31c710c396d5dea32a77c1552c962d9751eab87c110e4e97e
unchanged. Original branches and historical workflows are untouched.

## Scope and provenance

- W1 settings-only native owner, exact profile metadata, rate/volume,
  configuration validity, original route proof, stop predicate, original
  profile cut and drain are retained.
- W2 passive selected-settings host and shared transaction retained.
  Apply ba49526c compatibility worker correction to the actual current
  shared host, which still configured the legacy silent worker as SAPI.
  W2 review required; ordinary speech failure remains fail-closed.
- Carry 924c8cad foreground preflight into private document fixture
  and pre-admission host only. No focus policy in ordinary/settings path.
- Carry verified ee4e8d1f serial queue correction and 5be327ae tests.
  Original operation must be absent, selected route proven, configuration
  valid, prior exact queue idle with zero pending events and actual
  completion. New stream number nonzero; reuse after drain supported.
  Retain W1's active purge check and all original stop guards. Preserve
  original stop predicate in extracted probe observation helper.
- New controlled native prepared-owner test verifies unproven/invalid
  route refusal, unchanged actual PCM extent and zero event inventory.
  No fake tags, profile apply, playback or hook.

## Verified historical evidence (not acceptance of this combined source)

The isolated real endpoint diagnostic at 5be327ae, run 48042848790,
verified three serial START/END pairs on founder ARM64, stream numbers
[1,1,1]; independent founder heard all three samples, original exit 0,
no forced termination. Complete reader path not yet exercised with fix.

Historical reader 7b8044dfc78e5139a05fdc1984ba244dd8bf6f1c,
run 48099521094, audit and both Windows jobs PASS. Independently verified
ARM64 artifact 16187181091 and x64 artifact 16186777335, all eleven
members, source/common/lock, exact member hashes, PE, original PS5.1
eight-case receipts, runner/runbook bytes. Each completed 5000 paragraphs,
10001 nodes, 4800045 source bytes, 20002 pages, peak 1235457 cache bytes.
ARM64 elapsed 77684485us, x64 111872223us. Each PCM 361176 bytes,
three segments. Both original artifacts native_execution=not-run.
Earlier x64 lock-contention and lease-expiry failures remain open; one
green run is not proof those reliability issues are resolved.

## Combined review gates

Focused hosted checks only: fresh exact lock RustSec, source/layers,
native CLI check, catalog, selected-profile core/runtime, compatibility,
native exact profile/owner, settings host, foreground, startup, fresh
queue controlled regressions, independent file synthesis. Both native
architectures. Do not execute audible render tests on hosted runners.
No duplication of full baseline CI or package production. D0/W1/W2
review and W1-MAC coordinated packaging after exact candidate accepted.

Remaining: W1 review COM canonical identity lifetime and scoped stop
on uncertain native invocation; W2 review unchanged-context renewal
contention versus actual lease overrun. Do not change safety deadlines,
allow retries after fault, or infer native drain from disposal. No
full document completion, active interruption, actual settings UI
apply/persist/restart, physical input, coexistence, rollback or app
acceptance on combined candidate. Product HOLD. Founder away; no
computer access, no installation, no main merge.
