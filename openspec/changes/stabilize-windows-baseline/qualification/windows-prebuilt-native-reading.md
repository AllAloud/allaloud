# Private prebuilt Windows qualification — no local build

D0 approval and a single coordinated test slot are mandatory. This artifact is an opt-in synthetic executable, not a release or installer. Founder ARM64 Parallels guest is permitted for testing only. Native x64 Windows requires separate native x64. Never disable incumbent screen reader, change defaults, install drivers, elevate, intercept physical keys, access unrelated content or run concurrent agents.

Prerequisites: native Windows PowerShell 5.1 or PowerShell 7 (use only the exact independently qualified wrapper for the selected shell), installed native Microsoft Edge at the explicit standard installation path, installed SAPI5 voice and active supported default render endpoint, existing Windows/MSVC runtime according to actual PE import inventory, private temporary evidence directory, independent emergency stop and listener. D0 confirms connectivity, audio, authorization, foreground and coexistence before use. No installation to resolve missing dependency. The synthetic fixture is compiled into okur.exe.

Download exact private Actions artifact via approved authenticated channel. D0 verifies artifact archive digest and hosted manifest (source/common SHA, target, PE machine, lock and fixture source hashes, exe and runner SHA256, actual imports). Extract in new private workspace. Independently verify hashes BEFORE executing the runner. Run one case per authorized slot in a dedicated native interactive Windows PowerShell 5.1 console:

    & .\run-prebuilt-native-reading.ps1 -ExpectedSource '<approved source SHA>' -ExpectedExeSha256 '<verified exe SHA256>' -ExpectedRunnerSha256 '<verified runner SHA256>' -ExpectedObserverSha256 '<verified observer SHA256>' -Architecture arm64 -Case completion -Browser edge -EvidenceDirectory '<new private temporary directory>' -AuthorizedTestSlot

After D0 reviews completion, use -Case interruption with a separate directory. Ctrl+C is cooperative console stop after host attachment. D0 must be ready to terminate ONLY original owned test process if cooperative stop fails; forced termination is explicit failure/unestablished drain. Outer 90s guard does not relax 10s startup, 2s stop or shared host drain deadline. Do not retry to get a pass. On crash or residual profile, inspect only owned fixture resources and coordinate cleanup; do not terminate unrelated Chromium or delete user data.

Preserve genuine original START/END and stream identities, independently active stream before purge, C1 attachment/refetch, original anchors and native backing/ingress/document charges, verified End and cooperative stop/drain. Virtual audio, process exit and logs do not establish physical acoustic speech. Independent witness records actual expected audible speech and interruption, no speech after retirement; coexistence/rollback/physical input separate. Send D0/W5 sanitized private evidence only. No device IDs, private paths or personal content in public logs.


## PowerShell 5.1 reseal provenance and independent stop

This Edge candidate derives from the earlier qualified 8490956f source and corrected bb77d146 wrapper. Original runs remain immutable. The exact new source and wrapper receipts must both be approved. The original Start-Process wrapper returned a null ExitCode on both native PowerShell 5.1 hosts (47784081941 and diagnostic 47784395525), despite a successful benign child and both logs. The replacement owns the native process from creation and drains both redirected streams concurrently. The new artifact records exact source, browser-only original acquisition/refetch tests, executable/fixture hashes and the exact wrapper test receipt. No actual audio reader execution on hosted runners. Use only a bundle whose exact browser and wrapper gates passed. A wrapper pass is not native reader acceptance.

The dedicated console must be interactive; a remote stdout pipe is not proof Ctrl+C reaches the reader. D0 must independently verify the exact emergency mechanism on a benign owned process in the guest. The private launch-receipt.json contains original PID, creation time, launching session, private full image path and verified executable digest. A separate current-user observer must match the live process to that unique path and original creation/session, retain its actual Process handle and independently reverify identity. Only terminate that retained owned process if cooperative stop fails, with bounded 2-second wait. No name-wide stop, stale PID or elevation. Forced termination remains unestablished native drain. If independent stop cannot be established, refuse the slot. Do not publish private launch receipts.

## Explicit Edge fixture

The bundle requires explicit -Browser edge; it invokes the opt-in --edge flag. The prior Chrome CLI route remains unchanged. No fallback to default browser, Chrome install, browser path supplied by the operator, existing profile, or settings modification. A separate private profile is created under the unique test scratch directory. The original owned process is checked against the installed image identity, native architecture and session before provider acquisition, and retained through native document/refetch/cleanup. If the installed Edge is incompatible, exits or delegates to an unverified process, the test fails closed. D0 first completion-only slot remains required.


## Readiness-bound successor (2026-12-09)

The new sealed build requires the separately hashed observer script and
an exact live-handle acknowledgement before releasing the child's inherited
stdin. The gate precedes native initialization. The observer verifies the
actual child and launch parent, exact creation time, image, session, SHA256
and retained process handle; the launcher independently matches its receipt
and checks liveness. Readiness expires 15 seconds after original launch;
the original 90-second outer deadline and two-second emergency wait are
unchanged. If acknowledgement is missing/mismatched, the child is never
released. If the observer exits early, retire only the retained original
child. Forced termination cannot establish native drain. Ordinary Ctrl+C,
foreground and existing host authority/retirement gates remain mandatory.
Both child scratch directories remain private, parent TEMP/TMP unchanged.
New wrapper and observer require separate native PS5.1 benign tests before
any actual interactive reader execution; the earlier seal is immutable.
For the founder's explicit standard natural voice test, append
`-NaturalVoiceId 'HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices\\TokenEnums\\NaturalVoiceEnumerator\\MicrosoftWindows.Voice.en-US.Aria.2'`
to the new verified command. This selects the exact profile, not the system
default. No change to system audio settings, user profile or installation.

### Independent exact speech and run-receipt review

The new fixture emits its generated immutable title separately from native
speech receipts. The independent verifier binds its PID to the original
launch and derives the exact expected spoken title and three paragraphs,
including combining characters, emoji names and exact UTF-8 terminal
anchors. Completion requires all four original utterances; interruption
requires the first original started/ended/cancelled stream with no terminal
anchor. The verifier additionally checks the selected token/rate/volume,
original observer ready/exit identity, log closure and empty private scratch
roots. From the independently approved bundle and captured evidence, run:

    python verify_native_speech_transcript.py --run-directory <private-evidence> --expected-source <approved-sha> --expected-exe <approved-sha256> --expected-voice <exact-token>

Omit expected voice only for an unselected fixture. The receipt checker does
not establish physical sound, input, coexistence or rollback by itself.
The reader registers its console stop before native preflight and carries
that receiver into the existing host stop path; the 35/10/2 second deadlines
and original scope remain unchanged.

The Windows PS5.1 pipe sends fixed ASCII readiness bytes through the original
redirected stream, not the console encoding or text overload. The child accepts
only that exact marker with EOF, optionally preceded by a single UTF-8 preamble
emitted by the framework StreamWriter. No other encoding, suffix or partial
marker releases native initialization. The transcript mutation tests explicitly
use UTF-8 on every platform.

## Explicit reader-to-settings native composition (build/controlled tests only)

The feature-gated --private-preview-settings CLI path requires the original
supervisor barrier, explicit render endpoint, selected exact profile, native
Edge, completion rather than interruption, and an existing explicitly
marked private global-only settings folder matching the requested profile.
The ordinary reader and ordinary settings paths remain unchanged.

The same original worker and selected SAPI manager first complete all four
synthetic document operations. The same modeled input owner requests
Settings Center once using the existing C1 command. After its shared
one-way input/output cut, the host waits for original reading drain.
The native owner checks empty charged output, exact SAPI queue completion,
retires the synthetic transcript recorder, releases the original document
transaction and cache/ingress resources, closes/reaps the original browser
and retains the exact selected manager by non-cloneable custody.
Only then can the same MTA service the existing profile transaction and
the existing real Settings Center. Actual DialogShown, paired releases,
modal owner drain and no input rearm are required for successful exit.

The new hosted bundle contains native okur-ui.exe, its hash, PE and import
checks, and separate controlled native PCM manager custody evidence.
The supervised wrapper now has an explicit preview case, guarded by the
independently approved UI SHA256 and exact natural voice token. It creates
a fresh marked private settings directory inside the original evidence slot.
The original helper receives no UI commands until the existing independent
observer retains its native handle and verifies its creation time, parent,
session and image. Clean helper exit and original output pipe closure are
mandatory; a forced termination cannot qualify. The hosted benign-parent
case exercises the real idle UI helper without opening a dialog or running
the reader. Do not launch the interactive variant before both native
architectures' new wrapper and custody tests qualify. The real UI, audio,
physical gestures, setting apply/persistence/restart and coexistence
remain manual acceptance gates; no production activation is authorized.

The preceding x64 native PS5.1 wrapper passed all eleven cases. ARM64
refused cold observer startup at the original 15-second readiness limit
before releasing any child work. This successor performs cold
observer/launcher identity and CIM preflight before creating the reader;
the separate child live-handle check retains its original 15-second
limit. The outer 90-second slot includes observer preflight, rather than
extending the native deadline. Both prelaunch and postlaunch observer
refusal are benign controls. No child readiness follows preflight alone.

For a qualified preview bundle, use the same sealed native PS5.1 runner
with Case preview, the independently approved ExpectedUiSha256, and the
exact NaturalVoiceId. The original evidence directory must not exist.
No production profile is copied or modified. The original total 90s slot
is unchanged; choose short manual checks and close the private dialog
before that bound. Verify the resulting evidence with the exact approved
reader and UI hashes and independent selected voice. The modal receipt
checks actual DialogShown and clean drain; settings persistence, restart,
physical input and acoustic acceptance remain separately witnessed.

### Hosted playback-event limitation (2026-12-09)

The 50e9c84a x64 and ARM64 preview jobs compiled both executables and
passed the idle UI EOF test, source gates, golden pronunciation and
14 transcript controls. Both stopped at the new selected custody PCM
test: the original file position grew to 136536 bytes, but no START/END
events or notification signals arrived, and active running status was
unavailable. This is the known SAPI file-destination limitation, not an
actual render-route failure or a positive native drain receipt.

Separate the native unprobed custody refusal controls from the retained
explicit real-render custody diagnostic. The former exercises actual
private native token/rate/volume, foreign custody refusal, matching
custody without route authority, unchanged PCM position and disposal.
The latter requires actual native START/END and fresh queue proof and
remains an explicit supervised test, never an automatic hosted success.
The existing three-segment PCM synthesis diagnostic is still required.
No production route gate is altered.

The strict shared UI host now distinguishes a joined reader thread that
encountered an I/O or decoding failure from a genuine clean EOF on each
original redirected pipe. Joined threads alone are not proof. The hosted
bundle also requires a separate real native helper dialog test, sending
only a fixed synthetic choice/slider/button specification, observing the
actual foreground-dependent DialogShown for the exact dialog, closing it
over its original pipe, and observing clean exit without forced stop.
This is a UI renderer/protocol test, not a selected voice or full-reader
qualification. No physical keys, external apps or production settings are
involved.

### Cold native observer preparation

577f29fb passed full CI and the entire x64 preview matrix, including
all 14 PS5.1 cases and the actual synthetic native dialog. ARM64 passed
the builds and preceding native tests but the first benign observer
preflight expired before a child was created. Its exact cold-stage cause
is not established because no observer receipt had been published.
Allow cold observer preparation up to 30 seconds *within* the original
90-second total slot (previously 15 seconds of that slot); retain the
15-second live-child readiness limit and 2-second emergency deadlines.
Record fixed phase diagnostics before child creation so a future
preflight refusal distinguishes script startup, artifact verification,
launcher handle and parent verification. No process is released on
elapsed time alone. The independent receipt verifier distinguishes the
two preparation limits, with positive boundary and negative controls.

### Native dialog activation receipt

fe331be9 qualified all 14 PS5.1 cases on both architectures; x64 passed
the entire matrix, while ARM64 did not deliver DialogShown in the final
native synthetic dialog test. The original dialog code checked foreground
only immediately after showing. The actual cause of the ARM64 failure is
not established by the old receipt. The successor observes only the
same requested dialog for up to the existing two-second held-key bound,
without further foreground requests or input, consumes the receipt once,
and cancels observation on close/destruction or expiry. An unconfirmed
dialog still cannot produce a successful terminal. The hosted failure
receipt preserves the original helper's fixed synthetic diagnostics and
attempts ordinary EOF closure before emergency retirement. No synthetic
foreground witness, no change to the native reader readiness deadline.

### Independent portable package review before staging

Run tests/windows/verify_preview_bundle.py on the original downloaded ZIP
on the review machine, with the expected source, architecture, run ID and
archive SHA256 independently obtained from the approved completed Actions
run. Use --source-repository pointing to the reviewed local Git repository.
The checker does not execute or extract any member. It verifies the exact
archive inventory, all bound file digests, both native PE machines, all
14 distinct PowerShell case outcomes, actual native dialog receipt, new
dialog observation test when applicable, and manifest-bound Git source
files. A refusal stops staging. Successful review is a hosted-package
receipt only, not a physical or native-reader acceptance receipt.

Review sequence: completion with explicit Aria token; then interruption
with a distinct new evidence directory; then preview with the separately
approved UI helper hash and a fresh marked private profile. Independently
verify each case with verify_native_speech_transcript.py before beginning
the next one. Do not rerun a failed case merely to obtain a pass. A clean
modal transition does not establish actual applied settings or persistence;
inspect the resulting private settings file and the next original selected
route readback separately. Do not copy that file to the real user's profile.
Ordinary physical keyboard use, acoustic quality and coexistence are separate
human gates. No personal desktop or incumbent screen reader is modified.

### Native foreground isolation (2026-12-09)

The c89aa811 full CI passed and x64 complete native matrix passed.
ARM64 passed all 14 PS5.1 cases and the native foreground observation
unit test. The actual helper created a window but did not obtain
foreground within the existing two-second bound, then exited normally
on EOF. The evidence does not establish whether the hosted desktop or
native activation is responsible. Run the actual fixed synthetic helper
test before the Edge fixture; its failure is still a mandatory final
qualification failure, never a success or a reader launch permission.

When the other native controls and wrapper tests have passed, retain a
separate helper-only diagnostic archive containing only the original
okur-ui.exe, exact fixed test script, hosted dialog/foreground receipts
and diagnostic manifest. It contains no reader, observer, user profile
or production settings. On the authorized interactive ARM64 guest,
verify the archive, native PE, exact source and script/exe hashes before
executing that fixed diagnostic with native PS5.1, explicit expected
digests and AuthorizedDiagnostic. Test sends only a fixed synthetic
choice/slider/button request, verifies original live helper identity
and actual DialogShown, and closes only that original owned helper.
No installer, driver, input injection, further foreground request or
ordinary reader launch. No missing hosted gate is reclassified as pass.
If the helper does not obtain foreground in the guest, record the
failure and require direct user observation of the native dialog before
further actual reader testing.

### Native guest helper and persisted private restart successor

The 28995668 hosted pre-browser synthetic dialog step was initially
displayed as successful because its failure was retained for diagnosis.
Both final native jobs correctly failed: the original PowerShell 5.1
input writer selected a UTF-8 preamble, the fixed protocol guard refused
before sending any dialog request, and the helper retired normally.
This is a test-harness encoding refusal, not native foreground evidence.
The hosted synthetic dialog uses PowerShell 7's explicit per-child
BOM-free UTF-8 input encoding; the reader's separate supervised wrapper
and its benign tests remain native PowerShell 5.1.

The independently verified current 28995668 ARM64 helper-only artifact
was executed in the founder's actual Parallels guest, native PS5.1,
with an input encoding without a preamble. Actual DialogShown, clean
original exit, both pipe closures, no forced termination and no remaining
Okur processes were observed. This is exact helper lifecycle evidence,
not actual reader qualification. No ordinary settings or audio changed.

The successor adds explicit ProfileRate and ProfileVolume arguments
for a selected natural token, and PreviousPreviewEvidence plus
ExpectedSavedProfileSha256 for a second private preview. A restart
requires a completed earlier private preview from the same exact
executable/source, its original marker and primary saved file, a new
evidence directory and the separately approved saved-byte digest.
The runner retains those exact bytes in the new marked private folder
and preserves the initial bytes for independent review; the existing
native private-config loader verifies the requested exact profile before
native initialization. No ordinary user settings are loaded or modified.

The original 14 supervised wrapper cases remain mandatory. Six new
benign controls check explicit signed rate/volume, exact private restart
copy, incorrect saved hash, profile parameters without an exact voice,
and out-of-range rate/volume. These do not claim native apply or
persistence. The independent bundle verifier distinguishes the new
20-case seal from historical 14-case seals.

For the real persistence test, choose the before and after token/rate/
volume independently, apply the change in the actual private Settings
Center, acknowledge status and close it. The read-only
tests/windows/verify_native_profile_restart.py compares the original
native transcript and primary saved file against those independent
values; it returns the reviewed saved-file SHA256. For the second
supervised preview use the same exact source and executable, the saved
file's digest, the previous evidence directory and the independently
expected changed token/rate/volume. Close that second modal without
further edits. The independent restart verifier requires distinct
original process identities, exact saved bytes at initial and final
restart, and the actual selected native profile readback from the second
reader. It never launches the reader or modifies settings. Human
acoustic/physical input, coexistence and the actual settings edits still
require acceptance. No ordinary activation.

### Target-guest foreground prerequisite for an otherwise qualified ARM64 build

38e07e1a x64 complete qualification passed, 20 supervisor cases and
22 bound members independently checked against the exact Git tree.
ARM64 passed all 20 supervisor cases and preceding native controls,
but the exact hosted synthetic window was created without confirmed
foreground. The helper then exited normally without forced termination.
The same exact ARM64 helper-only artifact passed the actual founder
Parallels guest test: DialogShown, clean exit and both original pipes
closed, no forced termination, no residual Okur processes. Earlier
native helper baseline successes are not substitutes for the exact build.

The normal hosted qualification gate is retained, and a failed hosted
job still cannot upload the normal qualified reader bundle. Only if all
other native controls pass and the sole remaining ARM64 failure is the
exact original window present, no foreground, no forced stop, exit zero
and exact foreground-expiry diagnostic, a separate BUILD ONLY archive
may be staged with the original hosted failure and exact diagnostic
script. No other failure permits this staging. The independently
approved source, archive, executable, runner, observer, UI and diagnostic
hashes must be checked; verify_preview_bundle.py --pending-guest requires
the original source tree and returns staging_only, not hosted success.

For each such pending candidate test slot, the runner requires explicit
AuthorizeGuestForegroundCheck and independently approved ExpectedUiSha256
and ExpectedForegroundTestSha256, the exact hosted failure receipt and
all 22 hosted supervisor controls. It invokes the sealed diagnostic in
the same actual interactive native guest session, creates a new receipt
and requires genuine DialogShown, clean original exit and both pipes
closed, no forced termination. No previously generated or user-supplied
receipt is accepted in place of the fresh test. The original reader
and observer are not created unless that prerequisite passes; their
90-second total, readiness and emergency deadlines remain unchanged.
The subsequent run verifier requires --expected-foreground-test and
--expected-ui for all cases from the staged build. It checks the actual
fresh receipt digest and session, source, helper identity and successful
lifecycle. The private persistence/restart verifier has the same
independent foreground parameter. Two new native PS5.1 negative controls
require refusal without explicit authorization or with an incorrect
diagnostic hash, before creating a reader. No foreground witness is
synthesized, no native test is declared passed from staging, no ordinary
input or production activation is authorized.

### Private reader stack exhaustion (2026-12-09)

The exact 3b8cceaf guest completion slot reached native Edge acquisition,
selected Aria SAPI route probe and foreground readiness, then the main thread
reported stack overflow (0xC00000FD). The independent observer saw the original
exit without forced termination. Redirected logs and private fixture cleanup
were unestablished; no document completion. Preserve that evidence and do not
retry the same seal. The private feature-enabled console binary now requests
an explicit 8 MiB PE stack reserve instead of the previous 1 MiB. Ordinary
feature-disabled and installed binaries are unchanged. Hosted packaging and
independent verification check the actual PE32+ reserve against the source-bound
build script and manifest. This is a bounded mitigation, not a measured call-frame
root cause or proof of a fixed runtime. Requalify both architectures and perform
a new authorized guest completion slot only after original residual ownership
and cleanup are established. No timeout, observer or drain gate is relaxed.

### Crash-contained private process tree

The failed 3b8cceaf test left eight matching Edge processes in the exact
private fixture. The original window was subsequently closed normally and
all eight matching processes disappeared; no unrelated browser was stopped.
Original logs and residual files were preserved. The successor supervisor
creates a new unnamed, non-inheritable Windows job with kill-on-close,
assigns only the gated original reader before releasing its stdin, and
requires one active process at admission and zero at normal completion.
Any remaining descendant causes a failure, even if emergency retirement
subsequently empties the job. The original observer and process exit receipt
remain independent. No normal browser or existing process enters the job.
The additional benign abrupt-exit control intentionally leaves one owned
sleeper with inherited streams; native PS5.1 must retain exit 23, observe
residual job membership, retire the job, observe zero active processes and
close both original pipes. This changes the seal to 23 supervisor cases.
Nested job compatibility on both Windows architectures is an actual gate;
assignment failure must refuse release. No native reader or acoustic pass
is inferred from this synthetic control.

### Exact original lifecycle renewal contention

The e7993d17 guest run submitted and started the original title, then failed
on live lifecycle write contention during periodic renewal. Original observer
exit 1, empty private job, and closed logs were observed; semantic drain and
private scratch cleanup were not established. The feature-only renewal path
checks the exact already-published group, generation, original document epoch
and unexpired lease under the lifecycle write fence. Busy changes nothing,
does not fault the legacy host, and retries only after independent original
foreground/identity observation; it does not arm new input or extend the old
deadline on Busy. Normal publication and negative invalidation retain their
fail-closed policy. No lease or shutdown deadline is increased. Native
completion and acoustic proof remain pending.

### Private auxiliary SQLite scratch retirement

The cc3dfe0f founder ARM64 completion read the title and three paragraphs
and recorded all 16 speech receipts, four exact terminal anchors, zero
output/backing charges, original exit 0 and zero active job processes,
with closed logs and no force. The founder heard all content. The strict
private cleanup gate still refused because the fresh child TEMP contained
one flat 32-hex SQLite database with WAL, SHM and session sidecars. All four
were exclusively openable, no matching Edge processes remained. The exact
native producer was not independently attributed. Preserve the original
failed seal; do not change its classification. Successor only: after clean
original exit, observed empty private job and original EOFs, retire the
exact bounded four-file shape after checking names, creation times, file
types, exclusive access, database/WAL headers and sidecar sizes. No recursive
cleanup, no unknown file removal, no user TEMP changes. Require empty final
private inventory and an explicit cleanup receipt. Add positive shape-only
and invalid-header negative supervisor cases; existing unknown residual
negative remains mandatory. Native PS5.1 qualification now requires 25 cases.

### Separate original post-drain cleanup budget

The f706e7d7 founder ARM64 completion again produced all 16 exact native
speech receipts and zero output charges. The founder heard the entire fixture.
Original process exit 1, empty job and closed logs were independently observed;
the owner stop deadline failed and browser scratch remained. The SQLite
retirement stage was not entered. The precise blocked native call is not yet
established. The browser cleanup itself has a two-second retry budget that
previously competed with the entire two-second source join. Successor: the
ordinary two-second stop remains unchanged; only exact original document and
speech release, completed voice finalization and a nonfaulted stop permit a
single additional three-second post-drain allowance, within five seconds total.
No rearm, no deadline renewal, no delayed entry after expiration, and successful
original worker join is still mandatory. Browser filesystem close retains its
original result, including failure, so Drop cannot run a second two-second
cleanup or delete a replacement directory. Explicit content-free phase diagnostics
distinguish voice finalization, browser finalization and worker join. The
original evidence remains classified as failed; no human retry before successor
hosted qualification and exact fresh guest package review.

### Isolated Chromium component transfer prevention

The ad457cfb founder ARM64 run on December 12 again produced all four native
START/END/drain operations and zero output charges. The founder heard all
content. Exact original voice finalization completed and the single post-drain
allowance was admitted. Browser finalization returned Windows sharing violation
32; original worker returned the exact error rather than timing out. Original
reader exit 1, empty private job, closed logs and no forced reader termination
were independently observed. The only surviving browser file was a private
TEMP msedgeedge_BITS directory containing a 2,772,537-byte BIT temporary file.
Subsequent read-only current-user BITS inventory matched exactly one Edge
Component Updater job to this fixture directory: Transferred, all 2,772,537
bytes transferred. No matching private Edge processes remained. This directly
attributes the residual transfer to the component updater, not an unresolved
voice or document owner. The original failed evidence and transfer remain
untouched.

The synthetic Chromium command now explicitly requests no component updates
and no background component downloads for its own temporary profile only.
No Windows services, registry, ordinary Edge settings, user profiles or
security policies change. The existing exact browser cleanup, empty private
job and scratch retirement gates remain mandatory, with all deadlines unchanged.
The existing native private browser TEMP regression also asserts the exact
component switches, disposable profile and accessibility switch. Both hosted
architectures must requalify actual native Edge acquisition/refetch and all
existing controls; switch effectiveness against proprietary Edge is not
established until the real target guest completes.

Public behavior references (not implementation dependencies):
- https://chromium.googlesource.com/chromium/src/+/refs/heads/main/components/update_client/background_downloader_win.cc
- https://chromium.googlesource.com/chromium/src/+/refs/heads/main/chrome/common/chrome_switches.h
- https://chromium.googlesource.com/chromium/src/+/refs/tags/145.0.7597.0/components/component_updater/component_updater_command_line_config_policy.cc

### Original active interruption failure, 2026-12-12

Exact 7ce03381 ARM64 completion passed all sixteen native receipts,
original exit zero, empty job and both scratch roots; D0 independently
accepted the private review copy. The separate founder interruption
slot produced route probe START/END and first original document START,
then original context loss and OutcomeUnknown. The founder heard only
the route probe. Browser finalization succeeded, original exit was 1,
no forced process termination, job empty and logs closed; four SQLite
scratch files remained (wrapper correctly did not retire after failure).
No native cancellation terminal, no acoustic interruption claim.

The loop may observe a closed sink after its initial retirement check.
Reclassify intentional interruption/closed sink after the actual context
observation as retirement, not new context loss, and disallow further
health renewal/preparation on that path. Preserve genuine context loss
when neither retirement condition is present. The truth-table regression
checks all eight combinations. This is a real race in the source, not
proof of the exact cause of OutcomeUnknown. The native stop adapter now
records content-free original status/active evidence, purge stream number
and backend stop errors before the shared fence maps them to OutcomeUnknown.
Do not relax the exact original/purge stream ordering, active oracle,
resource bounds or shutdown deadlines based on this failed run.
Requalify both architectures and review exact new package before a
separate supervised interruption attempt. Prior failure remains binding.


### Exact cancellation root cause and purge-only correction, 2026-12-12

The distinct supervised ARM64 interruption on 99589325 confirmed original
START, current=queued=1, running=2, completion_signalled=false,
active_proven=true, then previous=1 purge=1. The backend rejected its
own assumption of a strictly increasing purge stream number. No context
loss was reported. Original browser finalization succeeded, original
exit1, observer no force, job empty, log EOFs, zero reader/helper processes.
Four private SQLite files retained following failed exit. Founder heard
only the probe. Preserve both failed interruption runs.

Microsoft ISpVoice::Speak documentation explicitly permits NULL text
with SPF_PURGEBEFORESPEAK and describes stream numbers as normally 1:
https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ms719820(v=vs.85)

Use the documented asynchronous NULL-text purge-only call once on the
same owned voice, with no returned stream number and no second utterance.
Retain original operation identity, original START/END, exact selected
route, independent active status before purge, completion handle, idle
status, original last queued stream, and empty native event queue.
Reject duplicate/foreign events; never infer terminal from purge return.
Do not release original backing without the exact native terminal.
New deterministic event-identity and drain-refusal regressions are
mandatory in both native architectures. No changed stop deadline, lease,
or resource limit; no acoustic claim from automatic tests. Actual
native purge-only END/idle behavior and acoustic interruption still
require the distinct supervised guest slot.


### Large traversal renewal contention, 2026-12-12

Exact ad29004c native run 49025836211 passed both new purge-only
deterministic regressions on both architectures. ARM64 Edge 2/2 passed;
the sole hosted ARM64 failure remains the isolated dialog foreground gate.
x64 small Edge passed but large traversal failed at pages14850, nodes7426,
fields3713: renew-context Busy, sink_closed=true, epoch_matches=false,
last_observed_lease_expired=false, since_renew_us=11464. Browser cleanup
succeeded. This path still used general fail-closed publication for its
unchanged fixture heartbeat; the already qualified exact original renewal
API avoids faulting on contention and refuses stale, expired or changed
authority. Replace only this fixture heartbeat, retaining initial
publication and all native projection, cache, coverage, refetch and
retirement assertions. Retry Busy only before the original observed
expiry, with fresh original fixture/ticket/epoch checks before each
attempt; no new page acquisition or lease extension on Busy. Non-Busy
errors remain terminal. Add deterministic caller-side retry, expiry,
negative reobservation and fatal-error controls to the existing sealed
Edge receipt on both architectures. No extension of the 250ms lease,
no change to ordinary production publication, no weakened native gate.
Both original job failures remain recorded.


### Original END observed after purge-only; drain still unestablished, 2026-12-13

Exact f131a4ce native run49030479348: x64 all gates passed; ARM64
all pre-foreground gates passed, including both actual Edge fixtures and
the added renewal controls; isolated hosted foreground refusal only.
Independent bundle verification of all three archives succeeded; fresh
guest foreground passed and exact ARM64 build was staged. Distinct
guest interruption: actual active original START, purge-only submitted
successfully, genuine original END received, but no native drain receipt.
Original worker stopped before exact drain, exit1, independent observer
no force, empty job, both pipes closed, browser cleanup success, zero
reader/helper processes. Four SQLite files retained. No acoustic claim.
Preserve prior failed runs; previous stream-number rejection is resolved.

A NULL-text purge does not create another utterance. Separate the last
original nonzero stream identity from the last independently verified
native queue status. Permit zero as absence of a queue/current number
only after a successful scoped purge and the original genuine END,
completed event, idle state, no foreign stream number, empty native
event queue and exact selected route. Keep that verified queue status
for final retirement and later fresh-queue checks; unprobed zero is
never authority. No normal completion or deadline relaxation.
This addresses a possible cleared queue status, not an established
explanation of the failed drain; previous logs did not expose these
status fields. Record the first and last actual bounded post-purge
status and remaining owner inventory on failure, without another
native call at deadline. Extend existing deterministic refusal cases
to cover both original and cleared queue status and all independent
drain prerequisites. Native qualification and actual guest evidence
remain mandatory. No retry of the failed executable.


### Actual interruption and recovery accepted by independent receipt review; preview transition refused, 2026-12-13

Exact 5777232f run 49034478901: x64 all gates passed; ARM64 only
isolated hosted foreground refusal, independently verified staging and
helper archives. Actual guest interruption 270ecf82: original active
START, successful NULL purge, genuine END, current=queued=0, idle,
completion signalled, pending events=0, HRESULT=0, original Cancelled
receipt, interrupted=1, completed=failed=unknown=0, all charges zero.
Original voice/browser finalization, independent original exit0, empty
job/pipes/scratch, no residual processes. Independent verifier passed
one operation/four receipts/zero completed anchors. Exact same binary
recovery 414de13c: four completed operations, sixteen verified receipts,
four terminal anchors, zero residual charges/processes/scratch, actual
founder confirms complete uninterrupted speech. This is fresh-process
recovery, not an in-process resume or physical keyboard qualification.

Distinct preview 02a355ef: all four speech operations completed,
original helper launched and retained by observer, no actual modal,
reader exit1/helper exit0 without force, browser cleanup passed, four
scratch files retained. Original owner Stale and modeled settings
command readiness failure. Source inspection finds concrete second
preparation defect: fixture witness() returned epoch 1 for BOTH
preparations; CommandAdmission::publish explicitly refuses a new
preparation with input_epoch <= last_input_epoch. Correct private
fixture's two one-shot modeled input phases, epoch1 reading and epoch2
settings, same scope/layout; only offer second input after successful
second publication and original pair release. Ordinary native owner
and C1 rules unchanged. Add phase-specific failure diagnostics and
C1 regression for reused epoch rejection, fresh publication, exact
paired settings command and one-way cut. Require all three existing/new
preview C1 controls in native custody receipt on both architectures.
Actual dialog/persistence still require guest test. The logged Stale
is consistent with this concrete defect, not proof that no other
handoff failure remains. No deadline increase or bypass.

The synthetic fixture deliberately includes the document title as its
first reading operation. Ordinary browser Say All should be separately
qualified for starting at the actual reading cursor and not injecting
a redundant tab announcement. Do not revise the historical golden
transcript or claim ordinary browser behavior from the synthetic case.


### ADR-13 owner clarification, 2026-12-13

Superseding interpretation of the preceding title observation: preserve
the HTML title at the top of Say All in the JAWS-compatible profile.
The committed JAWS Chrome corpus establishes 56/56 reviewed top starts
with title and 9/9 interior starts without an injected title prefix.
The golden fixture is unchanged. See
[ADR-13](../../../../docs/allaloud/architecture/adr-13-jaws-compatible-defaults.md)
for the reference cases, limitations and ordinary browser acceptance
requirements. Do not infer Edge or physical-keyboard parity from Chrome
reference captures. Optional concise behavior is not the default.


### Actual second input phase succeeded; last-provider retirement faults modal host, 2026-12-13

Exact executable 3ca7807e, native run 49041315435, x64 full pass,
ARM64 isolated clean hosted foreground refusal; both architectures
passed all three preview C1 controls, Edge and wrapper controls. All
three archives independently verified; actual guest foreground passed.
Distinct guest preview b28111a2: four completed speech operations and
anchors, no output charges, fresh second preparation input_epoch=2,
original reading owner released, selected manager retained, browser
finalization successful. No actual Settings Center window. Exact fault
boundary "provider retired", then "original selected profile startup
retired". Reader exit1, helper exit0, original handles not forced, empty
job, log EOF, zero residual reader/helper processes, four fixture
scratch files retained. The earlier input epoch rejection is resolved.

NativeOwner::Drop ordinarily retires its provider and faults the sink
when the last provider disappears. The preview intentionally leaves
the last document provider, but still needs the same non-live modal
host and selected output owner. Introduce an explicit qualification-only
original-owner retirement receipt: after the committed one-way typed
preview input cut, exact original document/output drainage, sole fresh
matching provider/generation/epoch, no native request inventory and no
active reducer, retire the provider, advance generation and document
epoch and remove source/lease/request owner authority. Permanently
refuse new live publication even with a fresh provider incarnation.
Keep the existing non-live UI host and selected route, not a new
scheduler. Ordinary NativeOwner::Drop, including unexpected drop after
the cut without the explicit receipt, remains fatal when no provider
survives. Busy retries only while the original lease and independent
browser observation remain valid; no lease/deadline enlargement.
Require the new C1 regression plus the preceding three on both native
architectures. Actual modal readiness/apply/restart remain unqualified.


### Intermittent pre-dialog helper identity refusal, 2026-12-13

Exact 9fd09121 guest preview 16c6066e failed before creating the
reader or observer: the synthetic helper's combined identity condition
refused, with no DialogShown, no original window at failure, exit0
observed after stdin closure, no forced stop, no diagnostic text and
no residual reader/helper processes. The previous c0002981 complete
modal opening/closing acceptance remains valid. This new refusal is
not the previous provider-retirement fault, nor the earlier foreground
confirmation expiry. The old combined condition cannot identify which
predicate failed.

Eight isolated idle starts of the exact ARM64 helper on the same guest
verified both MainModule and QueryFullProcessImageNameW on the original
retained process handle, same session, live process, exit0 and both
empty pipes after stdin closure. No dialog request was released. The
intermittent refusal did not reproduce in these eight samples. Replace
the early loader-module enumeration with direct retained-handle native
image verification, add explicit failure-phase diagnostics and recheck
the original live creation identity immediately before protocol release.
No relaxation of source/executable/script digest, session, foreground,
handle, dialog or cleanup requirements. No retries of failed dialog
qualification, no new process lookup by PID, no deadline extension.
The cause of the historical refusal is not proven; the revised identity
path must qualify on both native architectures before use.

Settings persistence is still open. The 4ba0e1aa modal interaction
timed out at 90s after real DialogShown; profile unchanged and no
clean drain claim. The selected-profile-only fixture deliberately
refuses unrelated subdialogs; the full ordinary JAWS-compatible
settings surface is not qualified. Next human edit remains exact
Synthesizer > Rate 0 to 2, OK and acknowledge all status dialogs.


### Supervised settings-only entry preparation

The integrated document-to-settings transition was accepted on 9fd09121
with exact original clean shutdown. Subsequent aa4b89e1 preview timed
out at the unchanged 90-second outer slot during human navigation,
before any profile edit. The forced result is not a clean drain or
persistence receipt. The accepted integrated transition is unchanged.

The settings-only CLI now requires the same original inherited closed
stdin supervisor barrier before initialization, an independently fixed
exact token/rate/volume matching the marked private settings file, and
the original independently retained private UI spawner. Successful
settings-only completion requires Command and actual original owner
drain, not Interrupted. Separate actual initial native profile, actual
DialogShown, applied profile, save result and owner drain markers
support a later independent settings-only verifier. Hosted negative
controls exercise invalid and omitted supervisor readiness before
native work.

This is the first implementation increment, NOT a usable settings-only
test slot. The existing runner still accepts only completion,
interruption and integrated preview. Separate supervised settings-only
case, bounded post-dialog human interaction allowance, receipt
verification and positive/negative wrapper controls are still required
before founder execution. Do not invoke the CLI directly.


### Dedicated supervised human settings slot (successor)

The same sealed runner now has an explicit settings-only case. It uses
the private marked folder and exact independently expected token/rate/
volume, no browser or document acquisition and no global keyboard hook.
The bundle still carries the independently qualified Edge build receipts;
the -Browser edge flag identifies the sealed bundle, not a browser launch
in this case. The 90-second reading/integrated-preview bounds are unchanged.

The independent observer retains the original child and UI, then sees
the exact original redirected DialogShown line before the original 90s
slot expires. It publishes one identity-bound modal receipt. The launcher
and observer enforce one nonrenewable 300s interaction allowance, at most
390s total from original slot start. No extension for a missing, foreign,
late or duplicate opening receipt. The observer records the original
exit inside the approved modal window. Only normal Command completion,
exact native owner drain, original UI exit, both EOFs, empty job and
scratch roots qualify. Forced/timeout/interrupt results remain failures.

The settings-only independent verifier requires explicit expected case;
it rejects document or integrated preview receipts. For a changed
profile, verify exact original native initial readback, actual modal,
exact native Applied receipt, successful save result, changed exact
private bytes and clean exit. Restart requires a fresh original process
of the same source/executable/UI, exact saved digest and byte-identical
initial/final settings, native readback of the expected changed profile,
and no new apply/save. Use verify_native_profile_restart.py
--settings-only, with independently fixed before/after profiles.
Do not treat a successful modal-only exit as persistence.

Hosted wrapper controls now exercise the benign modal past the old
90s limit, exact restart copy, cross-case refusal, missing voice,
wrong UI, absent opening, actual premodal and extended modal deadlines.
The benign controls never establish native settings application.
No founder slot until both hosted custody/supervisor qualifications
and independent package review pass (ARM64 hosted foreground refusal
remains separately classified, requires fresh actual guest helper).


### Private presentation follow-up (separate review branch)

The qualified b2c396ce candidate is preserved on
review/windows-integrated-selected-settings-14. This follow-up is
review/private-settings-controls-15, not an approved native package.

The private selected-settings tree presents only Voice, Rate and Volume,
with Synthesizer expanded and Rate selected. Unsupported settings and
subdialogs are omitted from tree, search and pane. Application selection
and history/context actions are unavailable in this private lane; direct
out-of-scope pane events do not change the draft. Normal Settings Center,
Quick Settings, and the selected profile's native apply/save authority
remain unchanged. This does not establish actual native keyboard focus,
and requires targeted model tests, independent review and new native
qualification before replacing the accepted artifact.


### Consolidated private controls candidate

After actual original main DialogShown, send one local dialog-focus
request to the already-selected Rate tree item. This is an accessible
presentation request, not a physical-focus qualification or a second
input owner. A foreign/duplicate opening does not grant another request.
An unchanged OK does not save, and unsupported edits remain rejected.

The successor build binds the profile persistence verifier and changed
core control source files in its exact archive manifest
(settings_controls_contract=private-profile-controls-v1). The independent
review checks both verifier files against the pinned Git tree. Existing
33 supervision cases and actual foreground checks are unchanged.
Use this candidate only after exact native and independent review.

Founder task (only in an authorized fresh slot): open the private
settings-only case at independently fixed Aria rate 0 / volume 100.
Rate is initially selected in the expanded Synthesizer tree. Once the
actual dialog is ready, Tab to the tree if necessary; confirm Rate 0,
press Space once to select Rate 2, then choose OK or Apply. Acknowledge
the native applied and save status dialogs. If unable to confirm the
control, cancel; do not guess or change other settings. Verify the exact
native applied/save receipt and bytes on aiserver before authorizing a
fresh restart at rate 2 / volume 100, close unchanged using OK.
Never assume the initial focus request succeeded without native/user
evidence. Preserve the incumbent reader and independent recovery plan.

### Founder-visible settings application and distinct restart (2026-12-13)

Exact 01bd15d6 private settings-only source: actual ARM64 founder-visible
apply succeeded (Aria.2 rate 0 -> 2, volume 100), one native applied
receipt, one successful save, zero save failures, clean original Command
drain, UI and reader exit zero, empty job and scratch. The separate
original restart loaded exact saved bytes and native rate 2/volume 100;
the founder confirmed the displayed rate and audible speed increase.
The restart ended with `original selected profile health lost: Stale`,
RuntimeFault and exit 1; no forced termination, no subsequent save, exact
saved bytes unchanged. Preserve the failed restart and prior timed slot.
Functional persistence demonstrated; clean restart acceptance remains HOLD.

The successor distinguishes stale shared ledger renewal during already
observed retirement from actual native health loss. Publish the selected
modal retirement cut before revoking its output epoch, discard a stale
renewal without rearming, retain native errors and live stale failures,
and still require original native drain. Regression controls must run
in the final consolidated native qualification. No native proof yet.
