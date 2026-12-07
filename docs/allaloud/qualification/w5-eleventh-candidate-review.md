# W5 eleventh integration — exact security fix and native evidence

D0 ec9441ae524bcc19e63fa11f4a22b555bd1b9d40.
Exact common 06ed16672df4b7aa38647104d86d76d5b82e5968,
CI47842244996 all8 enabled PASS, stress included, soak skipped;
OpenSpec47842260678 PASS. Native text47842275225 FAIL ARM64.
No complete product gate promoted.

## Security remediation independently verified

Direct child of tenth; only Cargo.lock differs. Parsed both
complete TOML structures and compared after replacing the
serde_json package version/checksum only. All other package
entries and dependency edges identical. serde_json1.0.154 ->
1.0.157. Exact patched lock SHA256
cba6a445eacd366e3a7139f7c1479c89168398c51a985ab66f7b205e11ae5dc0.
Actual RustSec log146708668002 independently retained, successful
audit against advisory database3fb8d8a3cefedbe6f98a6ecea0b2af55080e800b.
Five allowed warnings remain. Prior actual RUSTSEC-2026-0649
failure retained; no changed ignore policy. This closes the
reported common-lock audit failure, not all security qualification.
All prior vulnerable-lock artifacts are historical evidence only.

## Exact patched native text

Both manifests, exact plan IDs, source/build fingerprint, architecture,
run and attempt verified; 88 diagnostic files hashed, 45 original
native RichEdit snapshots compared independently. x64 all64 pass
(TextReview39, Protected9, Notepad7, Chrome9). ARM64 50 pass
(TextReview25, Protected9, Notepad7, Chrome9), one failure and
13 not-reached dependent phases. Across both: 114 pass,1 fail,
13 not reached. Not a full native pass.
ARM64 text-review-readonly timed out after delivered readonly
focus in independent fixture journal (last event27). Only 18
snapshots, versus x64 27. No expected readonly snapshot arrived.
Foreground log records dismiss-known-start-or-search / SearchHost
then explorer Program Manager; reader history includes unrelated
wsl.exe announcement. Preserve actual foreground displacement
and original failure; not proof of cause or dependency regression.
Do not retry same input or treat missing observation as unchanged
state. dca81f36 is a test-only successor (native focus before input,
fresh fixture event/publication/speech, original foreground
guard, no replay); CI47880389477, OpenSpec47880396492,
native47880382300 pending at inspection. Exact source and runtime
unchanged; new oracles must be independently checked against
actual results. No typed C0/IME promotion.

## Historical Edge evidence

45cd7957 / 47805412741 both architecture jobs PASS. Verified both
six-member original archives, API digests/sizes/CRC, exact PE32+
machines and normal imports, source/common/lock/fixture/runner/doc
hashes, actual browser receipt and benign wrapper receipt equality
with separate proof artifacts. 7/7 wrapper cases each, ten raw
process manifests and both redirected streams. Actual native
document test2/2 each: small complete root3; large pre-pin
first1086 -> last/max5000, 6 ARM64/7 x64 samples; 10001 nodes,
5001 fields, 5000 windows, 20002 pages; bytes4800046/4800045,
peak cache1235457 each. Actual total traversal 214.354s ARM64,
179.618s x64; not first useful nav latency or total memory.
773ac94f / 47806137505 separate original small handoff1/1 each:
one native acquisition/four writer Busy, exact full text, original
End, cache and ingress baseline. Separate test executable, not
actual release reader execution. Prior59506104 / 47804005951
both actual failures preserved: unsupported owned rich role
children1086, 1 pass/1 fail each. All eight historical archives
retained, validated and hashed. No native speech or acoustics.
Historical lock vulnerable: DO NOT transfer/run old executable.

## Patched Edge successor and pending independent proof

edb71404 exact parent06ed1667, fixed lock hash identical. Core,
common host and original contention test, per-action oracle
files match new common. Windows native fixture/runner unchanged
from old Edge artifact; exact platform audit146841277772 PASS,
both native jobs pending at inspection (47879841560). No new
sealed archive available for acceptance. Main workflow has two
native document tests, not separate small original-handoff
refetch. Gap addressed by separately dispatched bf48f698
(47880159829), exact parent edb71404, identical acknowledged.rs
to historical773ac94f, same patched lock. Separate case results
pending; do not transfer prior passes.
D0 completion-only founder slot remains HOLD pending new exact
archive/lock/receipt review, both actual native qualifications,
active selected render endpoint/ISpAudio, original console Ctrl+C
and independent live owner stop readiness. No local install,
compile, automatic browser fallback, native x64 emulation credit,
production activation or simultaneous founder access. No W5
access to founder devices. No independent acoustic proof.

## Other platform/owner gates

Mac3051a7c6/local70893054 original unused selected-owner native
startup cleanup source-only; actual Apple SDK/native test absent.
Normal publication approval still required; eventual exact fixed
platform lock and sealed artifact, independent input/AVSpeech
health/terminal and backing drain. No old vulnerable execution.
Linux0fa11c37/ed55e84b source-only six-case correction; final
expect/operator receipt correction and independently reviewed
patched overlay/source/lock/supervisor approval required.
No incomplete or vulnerable execution; no historical allowlist
change. General X11/Wayland unsupported as before.
Stock notification repeat and actual BlindBase gates open.
All prior failure evidence retained. Release HOLD.
