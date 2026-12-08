# D0 Developer Preview engineering qualification — 2026-12-06

Exact isolated source: 88d6ac5845cf0896e40bd6e66e2af26e6cb262f8.
Neither activation nor promotion is approved. Authoritative production source
is unchanged. The 86d57c5e baseline remains in ancestry.

- [Common CI 47671491316](https://github.com/AllAloud/allaloud/actions/runs/47671491316):
  eight of nine jobs passed at checkpoint; controlled synthetic ingress soak
  still running. OpenSpec 47671500293 passed.
- [Windows native lab 47671617288](https://github.com/AllAloud/allaloud/actions/runs/47671617288):
  failed overall, both native product gates remain unaccepted.
- Both native builds, workspace tests, package smoke, recorded parity, SAPI,
  desktop recovery, reader/application jobs and synthetic chess passed.
  Electron/Tauri and general Chrome/Edge navigation passed.
- Independent equal-text notifications failed on both architectures (LAB-P02).
  LargeDocument failed on both: legacy DocumentLoaded budget exhausted
  (retained_before 4194121; requested 416), runtime fault and exit. Do not
  enlarge the budget or weaken the oracle.
- ARM64 EdgeAddress expected h123 but observed a different result. ARM64
  Firefox startup failed; registration exceeded the ten-second startup
  watchdog. x64 Firefox foreground prerequisite was blocked; downstream
  provider assertions not reached. This is not proof of a Firefox provider
  implementation defect. Retain all original assertions.
- Actual audible/offline speech, actual BlindBase tasks, incumbent coexistence,
  full settings acceptance and rollback are not established. macOS and Linux
  workspace compilation is not native product qualification.

## Engineering archives (not releases)

| Platform | Actions artifact | Inner ZIP SHA-256 |
|---|---|---|
| x64 | [15997495938](https://github.com/AllAloud/allaloud/actions/runs/47671617288/artifacts/15997495938) | 47ca02b36b8ef702cf734f7056ad3b8baa6d83118dbdbd7c9353b5ac1b71ede1 |
| ARM64 | [15997441756](https://github.com/AllAloud/allaloud/actions/runs/47671617288/artifacts/15997441756) | 1e24f990e3435ae5bfe5753c87d5c112fe67559f292dcfcdb562968b2599cd9a |

Independently downloaded both archives; verified ZIP integrity, 12 internal
file hashes, PE machine fields, BUILD.json source and compiled revision,
Rust 1.99.0 and input fingerprint. Four hosted launcher smoke cases passed
per architecture. These archives are unsigned engineering outputs. Do not
replace an incumbent installation or promote before required gates pass.

## Owner checkpoint

W1-HOST staged the Mac committed-reading fixture under cfg(test) at 8be82828;
CI 47672347242 passed six standard jobs but Windows strict Clippy rejected
the large ReadingStart enum. A narrow test-only inline-descriptor lint
annotation was added while the lane was concurrently developing: b23e7acd
also includes the lane's in-progress host changes. This is not accepted;
the owner must reconcile its companion test edits, format and requalify
the complete checkpoint. D0 will not overwrite or reset the lane.

W3-TEXT 3a03e819 is isolated, not integrated. W2 successors 322e7140 and
581a91ba remain under independent qualification, not adopted. W1 native
owners need not repin solely for this coordination record. W5 and the
application fixture lane have sparse allocations; no fabricated agent
execution or native results.

Release decision: HOLD; exact native failures and outstanding owner
qualification remain prerequisites. No main merge, activation or release.

## Current delivery checkpoint — 2026-12-07

This section supersedes the earlier status summary, not its source-specific
historical results. Accepted isolated runtime: 06ed16672df4b7aa38647104d86d76d5b82e5968
(CI47842244996 eight enabled, OpenSpec47842260678, corrected RustSec lock).
Accepted exact test-only successor dca81f36 on integration/review-developer-preview-12:
CI47880389477, OpenSpec47880396492, native47880382300 both66/66.
No changed runtime or lock. W5 independent 52-row evidence:
[33d5a9af](https://github.com/AllAloud/allaloud/tree/33d5a9af/docs/allaloud/qualification).
Prior failures remain binding, including native notification repeats and
legacy LargeDocument, and the separate earlier ARM64 text checkpoint failure.

Final native candidate 1e693f86 / 47884188638 audit PASS, ARM64 startup5/5
and small Edge document PASS, large Edge document FAIL after full root5000
with EventSource("Stale"). Failure artifact16086684983 retained and independently
hash-verified. x64 pending at inspection; no final ARM64 archive.
Do not execute superseded artifacts, including security-patched edb71404.
D0 requires original authority/lease diagnosis and exact corrected evidence.
[Binding failed-gate update](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7491322351).

Founder has expressly authorized coordinated macOS and Windows ARM64 guest
testing only, not development, compilation or installation. Current guest
native Edge aa64, native PS5.1, installed SAPI voices/output, PnP audio device
present/OK and prior benign owned stop verified; actual selected ISpAudio,
independent console stop, actual speech/acoustics and coexistence unqualified.
No AllAloud execution. One D0 slot, completion before interruption.

Linux exact patched six-case source proposal accepted for isolated qualification;
normal execution approval and actual native proof pending. macOS exact patched
source-only; normal publication approval, native artifact and testing pending.
Product HOLD. All required complete gates open; DP-13 deferred.

### Fourteenth coordination update

The final x64 archive16088623167 at 1e693f86 passed exact startup,
Edge and wrapper gates; independently verified bytes and PE. ARM64
failed and has no final seal. Diagnostic f1201726 / 47887685972 passed
both architectures; original failure did not recur and cause remains
unknown. Full large-document reliability gate stays open. Separate
bounded private completion-only speech experiment may be considered
after new exact audited artifact and independent stop/route review;
not a waiver or product package. Mac and Linux source-only external
approval prerequisites persist. [Binding directions](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7491967712).

### Fifteenth coordination update

Exact41e4e6bb/47892240555 ARM64 build, audit, startup5/5,
Edge2/2 and PS5.1 wrapper7/7 passed, sealed artifact16094120583
independently verified and staged privately on Mac (not executed).
x64 same workflow failed large document after 1415 pages, original
ticket invalid, sink closed, epoch changed, ~460ms since renewal.
Initiating closure cause unknown. Separate 381c0d81 and fd8baf66
controlled refusal tests all9 pass; no historical causal equivalence.
D0 actual remote benign console Ctrl+C preflight did not interrupt
finite command. Actual reader execution HOLD until genuine dedicated
console stop and independent live handle readiness, final artifact
review and actual route. No smaller substitute or product gate waiver.
[Binding directions](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7492897356).

### Consolidated team first delivery review (2026-12-08)

Native SAPI profile e5c81156 / 47928558666 passed six native metadata
tests, actual selected installed ID/default and rate/volume readback;
not actual tagged route/audio. Shared19e9003a configuration/recovery
source reviewed, OpenSpec passed, Windows quality gate failed;
integration withheld. No change to accepted common or ARM speech
experiment. Joint integrated configuration/native product milestone
and W5 actual acceptance assigned. [Review](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7497855394).

### Consolidated second milestone (2026-12-08)

Exact a4290402 / 47936499139 all8 enabled PASS, OpenSpec PASS.
Published integration/review-developer-preview-13. One existing
tempfile dependency edge accepted; no version change. Shared
settings persistence/recovery receipts qualified in portable scope.
Windows26c0f4ef / 47935526674 native prepared owner2/2 each
independently verified; no actual active speech or product apply.
Integrated voice/settings transaction and native UI/restart/rollback
acceptance assigned. Existing ARM seal remains separate; genuine
dedicated console stop and observer needed. Mac owner-reported
advisory scan passed, Mac/Linux native approval blockers persist.
[Review](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7499615398).

### Consolidated third milestone (2026-12-08)

Shared df435ef3 selected-profile transaction implemented but
CI47949130982 failed three platform catalog gates after 834 core
unit tests passed per platform; later runtime transaction tests
not reached. OpenSpec passed. Accepted a4290402 unchanged.
Windows9db9f3e3 reconciliation only, lock preserved, no combined
qualification. W1 native implementation proceeds concurrently
with W2 catalog/receipt fixes; one exact integrated product
candidate and W5 independent workflow evidence required.
Existing ARM private completion seal and console-stop requirement
unchanged; macOS/Linux external approval blockers persist.
[Review](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7500520515).

### Consolidated fourth milestone (2026-12-08)

D0 independently verified exact f75296a8 targeted47954322510:
catalog7/core3/runtime4 all PASS; full CI48007541980 and
OpenSpec48007711075 initiated, not complete. Previous common
a4290402 unchanged. Windows b2a13c15 native draft source reviewed,
not compiled; shared settings-only entry is critical dependency.
W2 owns that entry, W1-WINDOWS native integration, W1-MAC temporarily
owns reproducible hosted build/package workflow, W5 independent
workflow acceptance. No competing native code or prior denial bypass.
[Review](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7509110770).
