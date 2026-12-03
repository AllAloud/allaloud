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
