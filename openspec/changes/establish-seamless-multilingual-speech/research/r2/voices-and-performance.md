# Offline voice evidence and performance stages

## Actual local inventory and render

aiserver Debian packages already installed: eSpeak NG 1.52.0+dfsg-5, libespeak-ng1 and data; Speech Dispatcher 0.12.0-5 and espeak-ng module. No install, playback, remote device, network access or model download. CLI --voices lists en-us (gmw/en-US), he (sem/he), ru (zle/ru). voice_probe.py uses only original synthetic sentences, 30 subprocess invocations per voice, 175 words/minute setting, stdout WAV to memory, no speaker output. Actual nonempty 16-bit mono PCM with nonzero RMS in all 90 trials. No audio retained; measurements include process launch and rendering, NOT time to first audio or native Windows synthesis. Actual per sample durations and PCM sizes in voice-result.json. No network isolation experiment, no intelligibility/listening or Hebrew pronunciation acceptance.

| Local voice | N | process+render p50 ms | p95 ms | p99 ms | PCM bytes range |
|---|---:|---:|---:|---:|---:|
| en-us |30|10.360|13.135|13.266|73868–86760|
| he |30|11.891|15.176|15.566|62446–93246|
| ru |30|17.530|20.595|48.979|61552–101448|

Fresh subprocess, warm OS cache likely, tails descriptive. This is a demonstrable free installed Linux fallback candidate for further study; not a Windows SAPI/OneCore voice or a VoiceOver-quality result. eSpeak Debian copyright lists GPL-3-or-later upstream with separate notices, no approval to bundle/link into Apache-2.0 or redistribute voices; external local service feasibility/rights reviewed separately. Speech Dispatcher installed but actual module routing/playback NOT RUN. Native Windows x64/ARM64 exact inventories still blocked; Microsoft docs list Hebrew Asaf, Russian Pavel/Irina and English voices, lawful user-installed offline options only after actual provider enumeration and sound. Narrator natural voices not assumed SAPI/OneCore accessible. WinRT only Microsoft-signed installed voices, not all OS marketed voices. No paid voice requirement. OneCore tagged adapter separate approval, current legacy queue not qualified.

Neural options deferred: Piper docs list Hebrew/Russian/English, GPL-3 runtime and per-model licensing. Piper explicitly does not grant rights to voice models; some English Lessac corpus restrictions, saspeech in unclear licensing list. Hebrew Noa model card advertises CC-BY-4.0 Hebrew female plus English LJSpeech speaker; exact training-data rights and quality, model size, Windows native CPU/ARM support and single-speaker cross-language behavior unverified. No download/approval; not baseline dependency. Russian individual Piper models require card-specific clearance. MMS Hebrew/Russian NC model weights not unrestricted distribution. sherpa-onnx optional runtime, separately assess specific voice/model/phonemizer rights. No claim neural quality from advertised samples.

## Performance separation

| Stage | R2 actual evidence | Missing |
|---|---|---|
| Character name classification R1 | 9700 calls ~25us p95 (historical) | not real grapheme policy |
| Unicode classification R2 | includes EGC + all offsets + script properties, 3800 warm p50 173.032us p95 245.512us p99 343.275us | Rust release baseline, actual device, cold |
| Full R2 preparation | includes recognition, metadata validation, neutral policy, effective synthetic voice/rate, evidence/native span mapping, 3800 p50 433.787us p95 609.544us p99 760.621us | source-to-pronounced/markup mapping, W2 ledger and native allocation, large-input efficiency |
| eSpeak process+render | actual stdout PCM, above | engine-only time, context initialization separate, network-isolation |
| Native SAPI/OneCore synthesis | NOT RUN | exact provider submit/render/stream evidence |
| Audible onset, transition gap, interruption and recovery | NOT RUN | actual independent waveform + listening |
| CPU/RSS/package | Python process peak RSS 31576KiB, size sweep 30660KiB | incremental release Rust RSS/CPU/size and provider backing |

Size sweep performance_probe.py, warm cache, no CPU isolation, small N descriptive:
| Source bytes | full plan p95 | N | result |
|---|---:|---:|---|
| 41 | 0.266 ms |100|100 planned|
| 257 | 2.004 ms |100|100 planned|
| 1031 | 8.862 ms |50|50 evidence-limit refusals|
| 5000 | 21.916 ms |30|30 evidence-limit refusals|
| 16384 unbroken |144.713 ms|30|30 planned|
| 195 alternating |0.977 ms|50|50 native-span-limit refusals|

This explicitly fails provisional <=1ms p95/<=2ms p99 for long input. Research Python allocations and per-grapheme dictionaries not acceptable production design. Do not raise original 64 entries/256KiB output/16KiB utterance/64 marks or allow unbounded native backing. W2 should stream EGC and script runs, compress neutral evidence, reserve before allocation, use compact source mapping and bounded original continuation without losing any text or introducing spurious switches; qualify actual segmentation across continuation boundaries and retain original revision/mark, preserve neutral context and not split grapheme/word. Research prototype currently rejects over cap, safe fragmentation NOT implemented; this is an unresolved production gate, not acceptable ordinary read-all behavior. No production performance claim.

Retain R1 provisional numerical objectives (added prep p95<=1ms/p99<=2ms, added onset p95<=30ms/p99<=50ms, transition excess p95<=75ms/p99<=150ms, stop p95<=100ms/p99<=150ms subject to stricter existing safety), resource and accuracy goals. D0 calibrates with actual native matched monolingual and comparator measurements. Use R1 qualification protocol and R2 native-experiments; separate all timestamps, CPU, cold context, synthesis and acoustic evidence. Same rate measured in syllables/minute, same fixture/arch/provider/endpoint/build; compare Off vs Automatic monolingual and matched mixed manual baseline. VoiceOver cross-platform confound stated; actual blind listeners score intelligibility/continuity and task recovery. No hardware or full CI authorized in R2.
