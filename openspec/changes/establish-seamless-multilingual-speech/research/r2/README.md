# W0-ML-RESEARCH Phase R2 — 2026-12-13

**Disposition: ready for independent R2 research review; production integration remains HOLD.** The approved architecture remains script-first, one existing W2 owner, immutable scoped preferences, native markup as a bounded falsification candidate, same-owner serialized native contexts as the principal alternative. No new scheduler, heavyweight AI, cloud, dependency or runtime edit. Fresh Israeli alpha default Automatic ONLY after qualifying local routes; existing installations retain previous behavior until opt-in (Off migration, no implicit rewrite); Automatic/Metadata-only/Off accessible.

Read CORPUS.md, results-and-policy.md, contextual.md, native-experiments.md, voices-and-performance.md, handoff.md and sources.md. R1 d567a309fa9847d95fd4bfb7dcf75c0a3483b519 is preserved unchanged; corpus frozen in separate commit d0ba023dfd8808b1e9aff2008b0ac1a98896a759 before planner authoring. 430 synthetic fixtures; 300 isolated foreign words across six directions (50 each), 50 unsupported targets, 30 edges, 48 policy variants, two redaction controls. Independently specified labels, not independent human review; template families/repeated vocabulary limit generalization. No independent language reviewer engaged. Freeze manifest unchanged. Goldens explicitly record scalar/UTF8/UTF16 coordinates. Python/ICU 76.1 research prototype uses actual UAX24 properties and character-break iterator (Unicode 16), no project dependency.

Actual results: R1 50 internal single words, of which 40 same-host isolated and 10 three-language transitions. R2 both candidates 300/300 isolated, 48/48 one-two letters, all 30 edge partitions and 83/83 lexical edge parts; 144 metadata mode comparisons pass; eight independently specified EGC oracles pass. Script-only 40 wrong supported routes/10 abstentions on unsupported 50; orthographic rule 35 wrong/15 abstentions, no supported accuracy change. This is not general recognition accuracy; unsupported ambiguity remains open. Exact 3 synthetic effective native runs for each isolated case (no actual sound). First evaluator result retained; three punctuation-only parts were mistakenly included in lexical denominator, corrected in evaluator only, no corpus/planner changes after first scoring. First-result and prediction files retained.

Warm short input classification p95 245.512us, full plan p95 609.544us (Python, 3800 each); long input fails resource/latency objectives: 1KiB and 5KiB ordinary repeated words exceed evidence cap, 16KiB unbroken text p95 144.713ms full plan. No safe fragmentation implementation; production requires streaming compact representation and bounded original continuation. eSpeak NG 1.52.0 already installed, en-us/he/ru each 30 subprocess renders to memory, nonzero PCM. No audible quality, Windows API, network-disconnection or license/distribution acceptance. Native A/B experiments, model binaries, VoiceOver/NVDA/JAWS and user tests NOT RUN. Settings persistence/restart prerequisite still open. D0 is independent reviewer (W5 retired), W1-WINDOWS sole founder-facing Windows delivery, W2 shared implementation.

Reproduce from this directory (already installed Python 3.13.5 / ICU 76 / eSpeak NG 1.52):
```sh
sha256sum -c FREEZE.sha256
sha256sum -c R2.sha256
PYTHONDONTWRITEBYTECODE=1 python3 evaluate_r2.py
PYTHONDONTWRITEBYTECODE=1 python3 performance_probe.py
PYTHONDONTWRITEBYTECODE=1 python3 voice_probe.py
```
Predictions compared deterministically; timings vary. Do not regenerate frozen corpus or overwrite captured evidence. No audio output. See validation.txt. No new CI or hardware access. All files are synthetic engineering research, not private strategy.

Generate frozen plain text or local HTML on stdout: python3 make_fixture_r2.py he-en-01 --mode text (or plain, exact, inherited, conflict). Explicit metadata variants are synthetic, not evidence of actual accessibility API metadata. Protected fixtures rejected.
