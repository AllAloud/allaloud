## Why
Make high-quality on-device speech a first-class optional capability. Use the existing native speech abstraction instead of replacing the screen reader runtime.

## What Changes
- Qualify installed natural SAPI voices, starting with NaturalVoiceSAPIAdapter v0.2.11, through normal public SAPI interfaces.
- Add exact-voice audition and acceptance diagnostics.
- Investigate HD and open-model alternatives without bundling proprietary models or relying on network synthesis.
- Keep ordinary OneCore/SAPI speech and independent emergency shutdown available.

## Capabilities

### Modified Capabilities
- `speech-output`: Optional offline natural voices and evidence of selected-voice playback.

## Impact
Windows speech lab, configuration UX, and follow-up portable voice provider research. No mandatory third-party installation, cloud service, model redistribution, or change of general production default provider in this phase. Preserve the owner-approved portable beta natural-first launch and consented, pinned explicit setup when no compatible local voice passes preflight (ordinary alpha startup does not provision).
