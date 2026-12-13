# Design and research boundaries

## Decisions
- Free offline baseline; Hebrew (he), English (en), Russian (ru) are
  required first. BCP 47 language tags distinguish language from
  dialect/voice identity. Support RTL logical text and bidirectional editing
  without changing user text, keyboard layout or interface locale.
- VoiceOver is the quality target for single-word and mid-sentence switches.
  Observe actual JAWS and NVDA behavior too. Public documentation is
  hypothesis input, not empirical evidence or permission to copy code.
- Native installed voices first; voice availability, actual provider
  enumeration, licensing, offline sound and quality must be demonstrated.
  Do not assume Narrator-only voices are accessible through OneCore/SAPI.
  Optional local neural or cloud providers are separate later decisions.

## Shared architecture
1. Acquire bounded original logical text and language metadata with native
   source/revision and explicit offset units. Preserve original text,
   grapheme boundaries, provider marks, document/cursor anchors and
   redaction. Never export protected values into detection/history.
2. Determine language spans using available trusted explicit run metadata,
   local Unicode script classification and bounded contextual recognition.
   Research precedence for inaccurate or coarse metadata, inherited
   paragraph tags, mixed runs, ambiguous short words, names, acronyms,
   punctuation, numbers, emoji, URLs, code, transliteration and combining
   marks. Script is evidence, not proof of a language; honor manual
   overrides and expose unknown/low-confidence behavior.
3. Resolve immutable per-utterance profile snapshot (language/voice IDs,
   rate, volume and locale pronunciation). User-facing preferences:
   automatic/metadata-only/off, ordered preferred languages, per-language
   voice/rate, explicit local fallback and default behavior. Keep
   interface locale, semantic command IDs and input language independent.
   Store preferences transactionally and recover exact prior valid bytes.
4. Extend current tagged output port/owner protocol, not global voice
   reconfiguration per word. Compare documented native language/voice
   markup within one utterance against serial owner-managed span rendering,
   prewarmed bounded voice contexts and genuinely multilingual local voices.
   Do not assume that any markup works or that multiple voice engines can
   share ownership safely. Choose only after evidence and design review.
5. Preserve one logical speech sequence with exact original offset mapping;
   no spoken language announcements by default, lost/repeated words or
   unintended pauses. Cancellation revokes all spans and late callbacks
   cannot resume old audio or move the cursor. Bound allocation, preparation,
   queue/accounting and provider lifecycle, never work in keyboard callback.
6. Native Windows x64/ARM64 first. Portable segmentation/policy tests do
   not qualify native playback, native callback identity or actual audio.
   Mac and Linux reuse shared semantics only after their own adapter gates.

## Tradeoffs to measure
- Deterministic script-run baseline versus lightweight offline language
  identification (e.g. evaluate maintained Rust options and model licenses).
  Prefer simple reproducible logic if equal quality. No heavy model or
  dependency before evidence. Audit exact version, model/training-data
  provenance, binary size, architecture support, CPU/RSS and cold/warm cost.
- In-band provider markup may improve continuity but native events/offsets
  can differ from original text. Serial voices can incur gaps and repeated
  initialization. Measure actual sound, not just submission callbacks.
- Preserve native selected owner and current speech settings persistence;
  no bypass of existing security, readiness or emergency stop gates.
- Establish matched monolingual baseline and competitor distributions;
  propose explicit numerical onset, switch-gap, cancellation, detection
  and resource thresholds before implementation acceptance. Do not invent
  parity measurements. User listening assessment complements metrics.

## Scope boundaries
P0 for Israeli closed alpha: mixed English/Hebrew/Russian, single words,
unmarked text, RTL logical/navigation correctness, per-language voice/rate,
offline and interruption/recovery. Contextual number/date/punctuation
quality beyond safe correct baseline is P1; advanced same-script language
recognition P1; same-speaker multilingual neural quality P2. No broad
language count, UI translation completeness, mandatory AI or cloud, new
operating system activation, extension marketplace or braille prerequisite.
A bounded internal engineering preview can continue before this feature.
