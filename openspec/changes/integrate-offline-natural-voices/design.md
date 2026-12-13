## Decision
Use the existing SAPI5 driver for externally installed voices. Do not fork or vendor an adapter until compatibility, provenance, licensing and fault containment are established. User-managed Windows natural voice installation is the preferred source. Normal installed voice discovery must not silently select a cloud voice.

## Evidence as of 2026-12-03
- Upstream [v0.2.11](https://github.com/gexgd0419/NaturalVoiceSAPIAdapter/releases/tag/v0.2.11), 2026-10-27: author reports system-installed Narrator natural voices restored, HD partial. MIT adapter code; 1043 stars, 90 forks; ARM64 and x86/x64 releases. Issues #47 and #100 closed by maintainer with this release. Not independently rendered by AllAloud yet.
- [dengxibo fork](https://github.com/dengxibo/NaturalVoiceSAPIAdapter/releases/tag/v0.2.9-secv2-hd.3), 2026-11-16: release claims Andrew, Ava and two Chinese HD voices rendered through 32/64-bit SAPI with matching Windows speech extensions. Only x86/x64 release asset; diverges from upstream, 5 ahead/15 behind on inspected master. No native ARM64 evidence. Evaluate only as a lead, not a shipping dependency.
- citsuresh fork: five build/setup/documentation commits ahead of current upstream, not a separate voice breakthrough. CyberSys master identical. thomas114541 fork focuses on online transport, not local voice quality.
- [VoiceGarden-SAPI](https://github.com/AACTools/VoiceGarden-SAPI) fork: MIT, local Sherpa-ONNX with Kokoro/Piper and other models; current release v0.6.0 dated 2026-08-19, x86/x64 assets, native ARM64 unverified. Useful independent alternative, not a Microsoft Narrator voice provider.
- NVDA has SAPI compatibility and offline neural add-ons such as Kokoro-NVDA, Piper-NVDA and Dengjen. JAWS has SAPI/Vocalizer options. Differentiation is first-class reliable voice discovery, preview, profiles and easy configuration, not exclusivity.
- Microsoft's [Embedded Speech](https://learn.microsoft.com/en-us/azure/ai-services/speech-service/embedded-speech) is limited-access/licensed. Do not assume a commercial model may be redistributed. No proprietary model packages, credentials, patches, or undocumented cloud endpoints in the repository.

## Acceptance
Compare specific voice IDs on native x64 and ARM64. Test short focus speech, rapid interruption, continuous reading, rate, settings persistence, and missing/unavailable voice fallback. Verify with an independently isolated offline environment and attributable audio, not just enumerated names. Measure first-audio onset p50/p95/p99 and memory. An unsupported/unavailable voice is BLOCKED, not a pass. Maintain ordinary speech fallback and no new hook-side blocking. Untrusted provider runs in a separate test process; production fault isolation and security review before recommending any installation. Do not disable antivirus or silently register external COM servers.

## Implemented discovery and qualification path

The Windows Voice Adjustment dialog requests the chosen profile provider's
catalog on a separate bounded discovery worker. A pending catalog cannot
be selected, stale provider responses cannot populate another provider's
picker, and duplicate display names are disambiguated by exact ID. Saved
profiles use IDs. Catalogs are cached for the process lifetime: restart
AllAloud after installing or removing external voices. Discovery is lazy,
not an automatic startup probe. External enumerators are still native
third-party code and require provenance and failure isolation review.

The lab supports `render-voice --voice EXACT_ID --text TEXT --output NEW.wav`
using the actual SAPI driver and a dedicated PCM file output. It requires
non-silent PCM16, records the selected identity and render time, and
refuses pre-existing output paths. The native PowerShell wrapper imposes
a 45-second process deadline, asserts exact identity and unknown-voice
rejection, and records a SHA256 sample hash. No actual offline status
is inferred from the PCM result. Run only with synthetic text and a
trusted, user-installed provider. Ordinary CI uses a preinstalled stock
SAPI voice, not an unreviewed external adapter.

## Upstream v0.2.11 source review (2026-12-03)

Annotated tag fdf19d6293f300910952aac2acf4b3f881917d77 resolves to
88e5e72a00ae6f4fb32108173a464bcfea9838cc; GitHub reports a valid tag
signature. That does not certify the compiled release assets or proprietary
dependencies. Official release API reports these SHA-256 digests:
- ARM64 ZIP: 4c924250cbacacb0581cc842ca533c9063666418b2d90fa1f5edaf0113519268
- x86/x64 ZIP: 01a0d38e4b42750af3cbd82a120215c83bea9a5b1ae133805e0f82819c911994

Source files reviewed at that tag:
- TTSEngine.rgs and VoiceTokenEnumerator.rgs register InprocServer32,
  ThreadingModel=Both. A third-party DLL can hang or crash the hosting
  process, including catalog enumeration; a Rust worker is not a sandbox.
- VoiceTokenEnumerator.cpp 152–195 enumerates local Narrator voices and
  Edge/Azure catalogues when enabled. Edge is not disabled by default.
  Local token metadata is NaturalVoiceType=Narrator;Local; online tokens
  are Edge;Cloud or Azure;Cloud. AllAloud labels these provider-reported
  attributes in its provider-specific UI catalog, retaining exact IDs.
- Installer/MainDlg.cpp 63–68, 161–163 supports enabling/disabling each
  source independently. For an offline experiment, the owner explicitly
  enables Narrator only and disables Edge and Azure in that installer.
  No registry changes or automated installation are performed by AllAloud.
- Installer/Install.cpp 77 explicitly chooses the ARM64 directory on ARM64.
- TTSEngine.cpp 136–181 starts asynchronous synthesis and on abort waits
  in a future for the SynthesisStarted callback. If the callback never
  fires, cancellation may stall. Further qualification must exercise
  interruption during cold start, missing models and rapid navigation.
- No external installer, DLL or model was executed, copied into this
  repository, or signed off as secure.

## Playback recovery and preview
Preview uses a separate temporary synthesizer on the guarded speech worker;
the configured engine/profile remains intact. New speech or stop cancels
the sample, and preview lifetime is limited to 30 seconds, subject to the
native call watchdog. Exact selection failure announces unavailable speech
rather than auditioning an unrelated default voice. SAPI purge failures
are propagated; ambiguous names are rejected at the native driver too.
Failed provider initialization/alternate recovery is latched across
voice-context and rate changes; identity changes can request a fresh
provider. Unrecoverable native calls still fail open rather than blocking
keyboard input forever. In-process access violations and native calls that
cannot return remain outside recoverable Rust error handling.

## Follow-up isolation boundary
For an optional external provider to become a recommended default, qualify
a supervised native helper process containing both discovery and synthesis,
bounded authenticated local IPC, startup/cancellation deadlines, explicit
provider identity and synthetic-only diagnostic data. Terminate only our
helper on failure and fall back to a trusted system provider. Do not claim
this process boundary exists yet. A reviewed, user-managed optional SAPI
provider is the current compatibility path, not a packaged neural backend.

## Experimental default (owner-approved 2026-12-03)
The portable beta launcher prefers an installed provider-reported local Narrator
voice only after a separate native process renders a non-silent synthetic
sample. The 2026-12-09 founder ARM64 comparison supersedes the earlier
HD-first experiment: prefer Aria, Jenny, Guy, then another standard local
Narrator token. Exclude provider-reported cloud/unknown and known HD tokens
from automatic selection; explicit installed HD voice selection remains
available. The PCM probe verifies actual selected token readback before
rendering. This is a private-preview preference, not full native qualification.
The probe is killed at 35 seconds; fallback uses OneCore first. Discovery is
performed only for a new absent profile after acquiring the desktop instance;
existing profiles are loaded without discovery or session defaults. If a
profile appears during the probe it is reloaded without fresh defaults.
START-SAFE.cmd skips the probe with a separate settings folder and temporary
OneCore/default voice, full speech, volume 80, rate and pitch 0, including
cleared context voice/rate/pitch overrides. Saved settings remain intact.
SETUP-NATURAL-VOICES.cmd is an explicit, separately consented setup path;
AllAloud does not redistribute native binaries or Microsoft models. This owner-approved experiment is not a change to the
general Auto engine or production defaults. Live external COM crash
isolation and network-disconnected playback are still manual acceptance
limitations; preflight isolation is not a live provider sandbox.

## First-run automatic provisioning (owner request, 2026-12-03)

The earlier automatic-setup experiment is retained as historical design.
For the first closed alpha, setup is invoked only through the explicit
setup command, not as an ordinary launcher side effect. The published
upstream ARM64 or x64 ZIP
is downloaded from a pinned release only, verified against the
published SHA-256, and checked for the native PE architecture.
The archive contains Microsoft Speech SDK dependencies as well as
MIT-licensed adapter code; do not assume redistribution rights for
the entire archive. No upstream binary or model is embedded.
Install in a new protected Program Files directory through ordinary
administrator approval, using upstream's documented regsvr32 path.
Do not run the legacy SpeechSDKPatcher or alter security policy.
For a new provider, configure Narrator local only in the initiating
user's profile before registration; preserve existing registrations
and conflicting preferences. Registration is machine-wide and affects
other SAPI consumers; user-specific settings do not govern other users.
The model step requests Microsoft Jenny Natural via the official
Microsoft Store product ID 9PFS84F4W50P through winget. No blanket
acceptance of Store agreements, unofficial mirrors or model extraction.
Store acquisition is best effort; failures return to standard speech.
Explicit setup attempts remain bounded. Safe start skips setup and preflight;
ordinary startup never triggers registration or model acquisition.
UAC and system Store services may finish after a timeout, so do not
claim cancellation of external service work. A partial registration
leaves the protected payload available rather than dangling COM paths.
No automatic uninstallation or production endorsement yet.
Dedicated disposable native CI verifies actual adapter registration
and idempotence, separately from ordinary no-install package smoke.
Real model acquisition, offline playback and cancellation reliability
remain acceptance items. The user's Windows installation may require
administrator approval or Store interaction; do not circumvent those.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.


## Portable preference correction — review candidate
Initial natural-first selection applies to an absent settings directory
only. Existing directories (even empty, unreadable or recovered) retain
their loaded configuration; recheck after desktop instance acquisition.
Initial defaults seed the editable in-memory global layer rather than a
session override. Ordinary explicit save uses the existing transactional
store; launching alone does not create or rewrite settings. Explicit safe
mode requests OneCore/default voice and full speech using temporary
session overrides, including scoped voice IDs; saved preferences and
separate launcher folders remain intact. Actual native voice readback,
provider recovery and safe-mode audio remain separately unqualified.
No change to the previously approved pinned provisioning implementation,
ordinary runtime activation gates or independent stop.

## Portable alpha startup owner readiness

The explicit portable entry constructs its speech manager on the existing
speech thread before keyboard admission. SAPI reuses complete exact native
token enumeration and COM rate/volume readback and independently checks
the actual audio stream/token and active default render endpoint. OneCore
uses its existing worker before readiness: exact installed token, actual
WinRT option readback, bounded synthetic in-memory WAV and initialized
WASAPI stream, without audible playback. The first PC cursor context is
the effective startup profile. No silent engine, saved-ID cross-provider
fallback, or asynchronous queued configuration is accepted as startup
proof. Auto without an explicit ID requests OneCore; an explicit ID with
Auto is refused rather than guessed. Failure preserves disk preferences
and emits a content-free recovery instruction before ordinary hook
admission. Legacy nonportable entry remains unchanged.

This is a candidate startup prerequisite, not actual audible proof.
Global settings differing from the initial cursor context, later context
and application/site transitions, runtime provider recovery and
independent stop throughout startup still need qualification. Native
compilation, actual both-architecture startup, real audio and recovery
remain open. No production activation or release.

### Portable alpha independent startup/stop boundary

Portable startup shares the desktop ownership mutex but refuses an existing
instance without asking or replacing it. The portable stop event is separate
from the installed reader's event. STOP-ALLALOUD sends only that event, with
no legacy pipe fallback. Establish stop before reading the settings or
discovering a local voice; poll cancellation on the original bounded probe
child and end that child before abandoning startup. Do not expose registry
sign-in controls from portable mode. Unavailable/invalid settings layers
refuse ordinary startup without rewriting them; validated last-good recovery
remains available and reports its outcome. The separate safe profile is the
recovery path, not a destructive reset of the original.

Portable native host requires original helper creation before admitting
input, retains strict helper fault/close behavior and emits a fixed
content-free admission marker only after checking live speech, hook, event
listener, reducer and helper ownership. The marker is not a native acoustic,
dialog or complete shutdown receipt. Hook/event stop errors, engine lock
timeout and missing clean original helper drain fault portable shutdown.
Native original speech drain and complete startup/stop/coexistence remain
independent gates. No production activation or CI dispatch.
