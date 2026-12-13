# Speech providers and higher-quality voices

AllAloud already separates accessible content/commands from speech output.
The runtime's TtsEngine and SynthesizerFactory interfaces provide voice
enumeration, selection, rate, volume, cancellation, marked reading, health
and recovery. Windows implements OneCore (WinRT SpeechSynthesizer with
WASAPI output) and SAPI 5; Auto tries OneCore first, then SAPI 5. A live
session without a usable provider is rejected before the keyboard hook.

## Existing user workflow

From the portable executable's directory, with any running instance stopped:

    .\okur.exe voices --engine onecore
    .\okur.exe voices --engine sapi5
    .\okur.exe run --engine onecore --voice "EXACT VOICE NAME"

Use a name or ID actually enumerated on the user's Windows installation.
CLI options apply for that run only; the voice adjustment/profile dialog
supports saved settings and sample playback. The system's default voice
is not necessarily the best available voice. Do not assume which voice
was used in a particular previous portable test without its diagnostics.

## Higher-quality options

- Windows 11 Narrator natural voices (Aria, Jenny, Guy, and other locales)
  are on-device after download. Install through Windows Settings,
  Accessibility, Narrator, Add natural voices. Check whether either
  existing provider enumerates the voice; do not claim Narrator-exclusive
  packages are supported by the documented OneCore/SAPI APIs.
- Microsoft's documented WinRT AllVoices lists supported installed
  Microsoft-signed voices:
  https://learn.microsoft.com/en-us/uwp/api/windows.media.speechsynthesis.speechsynthesizer.allvoices
- NaturalVoiceSAPIAdapter is an independent SAPI integration, not an
  official Microsoft API. Its upstream reports newer voice packages no
  longer work, and its online backend can break. Do not redistribute,
  extract keys, depend on undocumented endpoints, or make it a baseline
  requirement. Treat externally installed SAPI engines as user choices.
  https://github.com/gexgd0419/NaturalVoiceSAPIAdapter
- Azure Speech is the documented Microsoft cloud neural TTS route. It
  requires explicit user opt-in, credentials, network, quota/cost and
  privacy controls. No screen content is sent by default.
  https://learn.microsoft.com/en-us/azure/ai-services/speech-service/text-to-speech
- Evaluate a separate optional, openly licensed local neural provider,
  e.g. sherpa-onnx with compact models (Kokoro, Piper-family or similar).
  Runtime and model licenses must be checked separately, and native
  Windows ARM64/x64, macOS and Linux support validated. No model
  downloads or inference dependency added to the stabilization branch.
  https://github.com/k2-fsa/sherpa-onnx

## Candidate follow-up acceptance (not implemented)

Compare short focus utterances, repeated character navigation, long
reading, interruption, voice switching and failure recovery on both
Windows architectures. Measure first audio submission and loopback
onset where available; report p50/p95/p99, CPU and memory, cold/warm
startup and cancellation. Keep the dependable local provider available
at all times, with a bounded worker and no network calls in the keyboard
hook. A new engine must earn acceptance for navigation; quality alone
is insufficient. Consider separate reading and navigation profiles.


## Founder-approved multilingual priority (2026-12-13)
The first Israeli closed alpha must support offline English, Hebrew and
Russian within one sentence, including unmarked single foreign words,
per-language voice/rate and safe interruption. VoiceOver is the empirical
quality reference, not a claim of current equivalence. See
[change proposal](../../openspec/changes/establish-seamless-multilingual-speech/proposal.md)
and its design/acceptance. Research native installed voices first; exact
availability and provider support are unverified. Optional neural providers
remain separate; recognition and rendering must not depend on cloud or
subscription. Do not use the global profile-switch path for each word.
