# R2-D0-01, -02, -03 — interpretation correction and explicit policy evidence

The original R2 files, predictions and timing results remain immutable. R2 reports that 40->35 unsupported distractors were "wrong supported-language routes"; this must be read as **wrong language hypotheses**, not effective native routing. Reaggregation of the stored predictions confirms the independent D0 count.

| Measure, 50 unsupported targets per candidate | Script | Script+orthography |
|---|---:|---:|
| Wrong supported-language hypothesis |40|35|
| Explicit hypothesis abstention (und) |10|15|
| Correctly identified unsupported language |0|0|
| Effective supported voice, total |50|50|
| Effective English |20|25|
| Effective Russian |20|15|
| Effective Hebrew |10|10|
| Abstained but effective English fallback |10|15|

The 12.5% relative decrease in wrong hypotheses is not an improvement in actual voice-language correctness: all 50 unsupported targets per candidate retain a supported effective voice in the synthetic default profile. Neither is audible evidence. Unknown-language fallback is intentional in this fixture, not a successful identification. A French word cannot be claimed as English because its script is Latin; a Ukrainian or Bulgarian word cannot be claimed as Russian merely because its script is Cyrillic; Yiddish cannot be claimed as Hebrew merely because its script is Hebrew. Script-only evidence is a language-family routing heuristic constrained to the alpha target set. The optional orthographic variant remains experimental, not an approved dependency or required P0 component.

## Independent expected controls

negative-controls.jsonl was authored as explicit expected span ranges, evidence, requested route, effective route, resolution and full native run identities/rates before execution. check_review.py imports the unchanged R2 planner; 18/18 pass. The expected run oracle for 300 frozen isolated cases comes from their preexisting authored host/foreign/host labels and the documented trailing-neutral policy (first letter of host suffix determines return boundary, Python category only). It does not use planner predictions or ICU to construct the expected ranges. 300/300 per candidate, exact UTF8/UTF16/scalar boundaries and sequence, not just number of runs. No independent human author/validation. Synthetic IDs only.

Controls distinguish exact known unsupported (French -> requested fr -> local en fallback), unknown script (Arabic -> und -> fallback), same-script ambiguity (Ukrainian shared letters -> Russian heuristic, distinctive letters -> abstention), supported Hebrew missing, installed but offline-disallowed, unavailable fallback, explicit no fallback, coalesced English and Hebrew-missing evidence, exact metadata conflict (Automatic vs Metadata-only), inherited conflict, manual override, Off, semantic code literal and URL. In the unavailable tests R2 retains original span with null effective token/rate and resolution unavailable; this is not a speakable operation. A production caller must handle that typed outcome explicitly, not drop the span or assume plan status means all text speakable. The prototype cannot distinguish missing vs offline-disallowed in the resolution string alone; preserve separate typed availability reason in proposed W2 contract.

## Proposed accessible fallback policy (review required)

Keep source, hypothesis/provenance, uncertainty, requested language, actual voice identity/rate, availability and resolution separate. Known supported language with missing voice is not a detector error. Unknown/unsupported cannot become confidently recognized because the fallback voice speaks. Allow explicit user-configured local fallback, preserve all source text, no silent omission, no cloud, automatic installation or silent selection of a different token. If fallback is absent/disallowed, expose a typed, content-free accessible failure and retain original reading position and recovery path; do not produce false terminal success or replay text with uncertain prior effect. Do not announce warnings for every word; accessible current policy/status/settings and a scoped de-duplicated degradation notice through existing semantic output priority, no new scheduler. Actual comprehensibility of fallback (especially Hebrew through English) must be listener-qualified. Do not use a fallback route as passing required alpha Hebrew/English/Russian local voice qualification. Fresh Israeli Automatic only after each required local route qualifies; existing behavior unchanged until opt-in; preserve Off legacy path.

## Voice evidence denominator

R2 voice-result.json documents 30 PCM renders per language, three distinct sentences per language repeated ten times (nine distinct texts, 90 trials). Nonempty PCM and RMS only, process+render latency, not voice quality, acoustic onset, native switching, actual interruption, or network-disconnected proof. Linux eSpeak installation does not establish Windows x64/ARM64 availability or redistribution rights. No new synthesis performed. D0 independently checked result integrity but did not rerender/listen. Preserve this limitation in all reporting.
