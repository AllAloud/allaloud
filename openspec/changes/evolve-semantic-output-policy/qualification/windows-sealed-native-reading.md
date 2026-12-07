# Sealed Windows native reading: testing-only handoff

This is an operator-reviewed procedure for the existing feature-gated
synthetic qualification executable. It is NOT an installer, build,
production startup command or a grant of an audio endpoint. D0 alone
coordinates the single founder guest test slot. No test has been run
by this procedure yet.

## Obtain the exact artifact

W1-WINDOWS supplies the normal authorized hosted build artifact of the
reviewed platform-only candidate, including its exact common reference,
source commit, run/job identity, target, compiler, lockfile SHA-256 and
executable SHA-256. List and hash any accompanying runtime dependency
or fixture, and distinguish embedded synthetic fixture from external
files. No unapproved substitute, local rebuild, installer, normal product
binary or x64 emulation is acceptable. Retain the artifact receipt
outside the guest. Do not transfer before D0 approves the exact bytes.

The previously successful 46f4c38e hosted run 47714396035 is build-only:
its artifact inventory is empty. The older interactive script requires
a source checkout and cargo build. Do NOT use that script on the
founder guest. A fresh authorized hosted artifact is necessary.

Before transfer, independently compare the hosted run and source,
common/lock hashes and native architecture with the D0 receipt. Verify
the actual executable in the approved staging area with the read-only
W2 verifier:

    python3 verify_windows_native_artifact.py /approved/staging/okur.exe --architecture arm64 --expected-sha256 APPROVED_EXE_SHA256

For independent native x64 qualification use x64 on that separate
native host. The tool checks the exact bytes in one bounded sequential
read, DOS/PE header, target machine (AA64 or 8664), PE32+ and executable
rather than DLL characteristics. It does not extract, authenticate a
source revision, validate every PE structure, attest OS loader
behavior, or execute code. The expected digest must come independently
from the approved hosted receipt. A nearby manifest supplied with an
untrusted file is not an independent approval.

## Guest preflight

D0 verifies the authorized interactive ARM64 guest and existing
supported active default render endpoint, installed SAPI voice, and
existing supported Chrome installation (the current linked-rich
fixture launches a new owned synthetic Chromium profile). Verify no
test is already running and the incumbent screen reader remains in
service. No changes to defaults, drivers, accessibility settings,
startup configuration, installations or elevation. No access to a
real browser profile or document.

Only use a new dedicated private test directory containing the
approved sealed executable and declared dependencies, plus a new
empty synthetic scratch directory. Verify hashes again after transfer
and immediately before each run; do not execute mutable or substituted
files. The following read-only preflight uses native PowerShell 7 in
the approved interactive guest. Operator supplies the exact path and
expected digest from the independently approved hosted receipt:

    $ErrorActionPreference = "Stop"
    $exe = (Get-Item -LiteralPath $ApprovedExecutable).FullName
    if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) {
        throw "Interactive qualification session required"
    }
    if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() -ne "Arm64" -or
        [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString() -ne "Arm64") {
        throw "Native ARM64 operating system and PowerShell required"
    }
    $actualHash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    if ($ApprovedExeSha256 -notmatch "^[0-9a-fA-F]{64}$" -or $actualHash -ne $ApprovedExeSha256) {
        throw "Unapproved executable digest"
    }

Also compare all declared additional file hashes. This check alone
does not establish the actual selected route, acoustic output, or
readiness for running the fixture. If native prerequisites fail, stop.

## Run one case at a time

D0 and the independent witness must establish the actual console
cooperative stop and independent emergency-stop procedure before
launch. No unattended or concurrent runs. Use a fresh private evidence
directory and an empty scratch directory for each case. The existing
fixture uses std::env::temp_dir; if needed, set TEMP and TMP only in
the dedicated launching process to the approved synthetic scratch
directory (restore/discard that process environment afterward). Never
alter persistent environment or existing browser profiles.

Use the same hash-verified executable from preflight and the same
independently approved exact arguments. The only two reading cases:

    & $exe qualify-native-reading --render-endpoint
    & $exe qualify-native-reading --render-endpoint --interrupt-after-start

These are alternative individual launches, not a script to run both
unconditionally. The first must finish and its original owners must
drain before D0 permits the second. Capture full private stdout/stderr,
exit status, UTC start/end, exact source/build receipt and hash for
each; arrange log capture so the verified console stop remains
available. The current CLI uses the actual shared host with modeled
input and synthetic browser fixture. The second flag requests
cooperative interruption after actual original native START; it is
not a physical keyboard test or proof of independent emergency stop.

Maintain existing 10-second startup, 2-second stop, native-loop
deadline and 90-second outer process guard. An external operator must
monitor the guard without granting more time to obtain a pass.
Request the verified cooperative stop on any abort; if independent
emergency stop or forced termination is needed, preserve the
failed/uncertain result and original evidence. A dead process, a
closed window or a quiet log is not native drainage. Do not kill
unrelated processes or resume a failed case automatically.

## Evidence and disposition

Completion must show actual original C1 acquisition/command exactly
once, original closed-document refetch, exact advancing native
terminal anchors and verified End, original manager/stream START and
END, actual adapter backing release and balanced native/document/
ingress charges. Active interruption must show actual original active
stream before stop, scoped native cancellation and real terminal/drain,
no completed/advanced anchor after cancellation, zero remaining
charges. A health-loss run is a failed qualification even when
cooperative drainage succeeds; uncertain or lost native effect stays
unestablished. Preserve original Busy receipts and no new dispatch
after negative health. No fallback file route, synthetic terminal,
renewed authority or widened deadline.

W5 separately evaluates actual virtual-device acoustic observation
and independent physical listening, physical input/coexistence and
rollback. Keep distinct from modeled input or native event logs.
This ARM64 guest is not native x64 acceptance. The linked-rich
fixture is not actual plain-field native reading acceptance. Keep
private logs/fixture files in the authorized evidence location,
publish only approved content-free receipts. Verify only the
owned synthetic profile and temporary directory were created and
removed; if cleanup or drain cannot be verified, report that fact
and stop. No broad process kill or deletion. D0 retains final product
acceptance, preview activation and release HOLD.

## Superseding tenth checkpoint — HOLD Chrome-only artifacts

The earlier PowerShell 7 prerequisite is superseded for the
independently qualified Windows PowerShell 5.1 wrapper only.
Exact bb77d146 workflow47785008823 passed seven benign process
cases on each native architecture. Both reseals independently
verified by W2; the reader8490956f bytes are unchanged and have
never executed. The original null-exit failure is preserved.
Do not use the original wrappers or assume benign process exit
establishes native speech drainage.

D0 actual guest preflight confirms interactive native ARM64,
PS5.1.26100.9974, three SAPI voices, default SAPI output token
and existing VCRUNTIME140. Chrome is absent; Edge is installed.
All existing Chrome-only reader artifacts are HOLD, including
the verified PS5.1 reseals. No guest transfer or execution.
W1-WINDOWS and W3 must provide explicit supported Edge fixture
selection and actual native acquisition/refetch/cleanup evidence,
then newly sealed exact artifact and compatible wrapper receipt.
No automatic fallback, installation, existing profile reuse, or
arbitrary external executable path. Native selected audio endpoint
and genuine original ISpAudio/stream observations remain required.
SAPI token availability is not an independent Core Audio endpoint
or acoustic receipt. Benign exact owned-child stop is not actual
reader stop/drain. D0 must establish independent live original
handle observation and actual console cooperative stop before the
first completion-only slot. Interruption requires separate approval
after reviewed completion. Do not run the commands above against
the superseded binaries.

## Eleventh checkpoint — fixed dependency required

All earlier reader artifacts, including the Edge-qualified
45cd7957 bundles, are historical evidence only because they
use serde_json1.0.154. Do not transfer or execute them.
The new reviewed common is 06ed16672df4b7aa38647104d86d76d5b82e5968,
fixed serde_json1.0.157, lock SHA256
cba6a445eacd366e3a7139f7c1479c89168398c51a985ab66f7b205e11ae5dc0.
Secure candidate edb71404 build workflow47879841560 requires
exact lock audit before native compilation, explicit Edge
selection and unchanged actual native browser and wrapper gates.
Both parent/lock checks and audit passed at review; build and
native fixture qualification pending. Verify the NEW artifact
source/common/lock/audit, executable and runner SHA256, native
PE32+ architecture and exact actual browser/PS5.1 receipts
before any D0-approved completion slot. No reuse of old hashes
as a launch authorization. Actual selected endpoint and genuine
native terminal/drain and independent stop/acoustic proof remain
separate. The earlier Chrome-only instructions are superseded.

## Twelfth checkpoint — startup-finalization successor mandatory

Secure Edge edb71404 archives are independently verified but
superseded for founder testing. D0 requires the final startup
safety correction (6295b663, five controlled original-worker
tests per architecture passed). Final exact1e693f86, common
06ed1667, same fixed lock, workflow47884188638 must pass audit,
startup, native Edge and wrapper gates and produce new sealed
artifacts with the startup receipt. No previous executable or
hash grants launch authority. The actual worker join regression
does not certify native speech drainage; an already invoked OS
operation can outlive its stop deadline. D0 must independently
verify the original console/handle stop and selected actual
endpoint before the completion-only slot. No guest access until
the final exact receipt is approved.

## Thirteenth checkpoint — final ARM64 gate failed

Exact final1e693f86 workflow47884188638 produced a verified x64
artifact, but ARM64 failed original document traversal after
complete 5000-paragraph root readiness. No final ARM64 executable.
Do not launch x64 in the ARM64 guest or use earlier superseded
ARM64 artifacts. The failure is before final accepted coverage,
not a native audio result. Preserve failure, diagnose original
authority/credit/identity at the actual failed phase, no retry
or relaxed oracle. D0 requires exact corrected final native
artifact and independent receipt review before the exclusive
completion-only slot. No founder transfer or execution yet.

## Fourteenth checkpoint — diagnostic seal and separate experiment

Diagnostic f1201726 passed both native large and small cases without
reproducing the ARM64 Stale. This does not establish a fix or root
cause. Exact seal41e4e6bb workflow47892240555 retains original full
gate. Audit passed; native gates pending at review. New exact artifact
and independent verification mandatory.

If the full gate fails, D0 may consider a separate private fixed
three-paragraph completion-only experiment. Explicit separate scope,
manifest and runner must refuse interruption before launch, preserve
actual native small refetch/End/baseline, original authority and stop,
startup5, security audit and actual wrapper qualification. It must
not be represented as successful large-document or product acceptance.
The existing unrestricted completion/interruption wrapper does not
enforce this narrower authorization by itself. No previous artifact
or successful diagnostic run authorizes execution. Actual selected
endpoint, independent original live handle and console stop,
incumbent coexistence/recovery and D0 exclusive slot remain required.

## Fifteenth checkpoint — exact ARM64 seal accepted, console gate HOLD

Exact41e4e6bb ARM64 artifact16094120583 passed the full large
document, startup, fixed-lock audit and wrapper gates. Independent
W2 verification matches the D0 receipt. Actual x64 failed and full
cross-platform reliability remains HOLD. No narrower separate
artifact needed for ARM. Founder amendment permits coordinated
platform-agent testing, not uncoordinated access. W1-WINDOWS has
claimed the first slot. Earlier remote console Ctrl+C failed;
no actual reader until an operator confirms cooperative stop on
the dedicated Windows console and remains available, independent
owned live handle/endpoint readiness and D0-arranged completion
slot. Completion only with exact reviewed ARM64 bytes and runner,
interruption after separate review. Physical acoustic, actual native
speech and drain evidence remain unestablished.
