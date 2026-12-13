# Establish seamless multilingual speech

## Why
Mixed-language reading is a core everyday accessibility requirement, not a
premium add-on. Founder decision, 2026-12-13: Hebrew, English and Russian
automatic mid-sentence switching is a mandatory capability for the first
Israeli speech-first closed alpha. VoiceOver is the observable quality
reference for this capability; JAWS-compatible navigation remains the
primary command-profile goal. Reference quality must be measured rather
than assumed, and no competitor parity claim is authorized.

## What changes
- Extend the existing shared announcement, text and output-owner architecture
  with revision-bound language spans and a local language-to-voice policy.
- Honor available language metadata and recognize unmarked mixed-script
  text, including single foreign words, without requiring a network.
- Qualify continuous speech, source/cursor correspondence, cancellation,
  missing-voice recovery, accessible saved preferences and native audio.
- Research now in an isolated lane; implement only after accepted selected
  settings persistence/restart and D0/W2 approval of the interface.
- Gate the Israeli closed alpha independently of the narrow engineering
  Developer Preview. Do not delay ordinary Windows safety/application work.

## Capabilities
### New Capabilities
- seamless-multilingual-speech: observable mixed-language routing and
  continuity acceptance; not a competing scheduler or native provider.

### Modified Capabilities
- None in this proposal. Coordinate necessary subsequent deltas with
  evolve-semantic-output-policy, harden-accessible-configuration-and-localization,
  unify-text-and-review-semantics, evolve-shared-document-navigation and
  integrate-offline-natural-voices. Existing obligations remain intact.

## Impact
Shared semantic speech, text metadata, configuration and native TTS
adapters; independent qualification in Windows x64 and ARM64 first.
Shared portable contract; later Mac/Linux adapter qualification independent.
No new dependencies, provider installations, cloud services, production
activation or release authorized by this specification.
