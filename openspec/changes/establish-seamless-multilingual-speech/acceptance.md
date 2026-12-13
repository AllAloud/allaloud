# Multilingual acceptance — initial scope

All below are NOT RUN. Preserve exact input Unicode/codepoints, reference
language spans and expected order. Native provider logs, actual acoustic
observations and human task outcomes are independent evidence tiers.
Synthetic fixtures only in public CI. No personal messages or credentials.
Establish expected labels with independent Hebrew/English/Russian reviewers;
ambiguous inputs may have multiple accepted outcomes if predeclared.

| ID | Priority | Observable oracle |
|---|---|---|
| ML-01 | P0 | Unmarked Hebrew+English, Russian+English and all three; isolated foreign words, adjacent runs, combining marks, Hebrew niqqud; original spans/offsets exact. |
| ML-02 | P0 | Declared/inherited/missing/conflicting lang, manual overrides, unknown scripts; deterministic policy, no fabricated language certainty. |
| ML-03 | P0 | Character/word/line/read-all, mixed RTL/LTR caret and selections, emoji, no text mutation or duplicate/missing speech. |
| ML-04 | P0 | Exact installed language/voice inventory and native readback on offered x64/ARM64; per-language rates, automatic/metadata-only/off; saved settings and unchanged restart. |
| ML-05 | P0 | Actual audio continuous across single-word and multi-run switches; compare cold/warm onset and switch gap, intelligibility, native marks. |
| ML-06 | P0 | Interrupt before/during/after language switch, rapid focus, late callback, voice unavailable, device loss; original owner, no stale audio/marks, bounded drain and independent fallback. |
| ML-07 | P0 | Network disconnected with preinstalled lawful local voices; no remote request, no protected value in recognition/log/history, bounded resource use. |
| ML-08 | P0 | Actual Notepad, Edge, File Explorer/dialogs, BlindBase and a controlled email/document reading/editing task; user can complete and exit independently with incumbent available. |
| ML-09 | P0 | Independent Hebrew-English and Hebrew-English-Russian blind listening/task assessment with consent; comparative VoiceOver/NVDA/JAWS observations labeled by version/settings/provider; explicit limitations. |
| ML-10 | P1 | Contextual numbers, dates, punctuation, acronyms, names, URLs, code and same-script ambiguity; characterize errors and improve pronunciation. |
| ML-11 | P2 | Optional same-speaker multilingual local neural voice, separate license/quality/performance review; not a release prerequisite. |

Research dossier must define concrete latency, accuracy, acoustic and
resource acceptance thresholds with rationale from matched measurements
before implementation; D0 must approve them. Report p50/p95/p99,
denominators, per-language and per-case errors (especially one-word
switches), onset/gap/stop time, CPU/RSS and package footprint.
No averaged score may conceal a broken language or architecture. Include
negative controls for cross-case receipts, stale/duplicate callbacks,
missing voice, unsupported locale, protected fields and unmodified restart.
For each case record exact source, OS/arch, provider/voice versions,
configuration, artifact and independent reviewer. No release on build-only
evidence. The existing startup, ordinary navigation, coexistence, rollback
and packaging gates remain mandatory in addition to ML-01 through ML-09.

## Phase R2 research evidence addendum (2026-12-13)

See research/r2/handoff.md and results-and-policy.md for reconciliation
ML-01..11. No production/native criterion changed to passed. Correct R1
metric: 50 internal lexical single words, only 40 isolated same-host;
R2 300 isolated, 50 per directed pair, independently specified synthetic
labels but not independently human reviewed. Score cross-script accuracy,
same-script distractor wrong-supported routes and abstention separately;
do not credit fallback voice as identification. Include length strata,
exact/inherited/manual modes, EGC/UTF8/UTF16/scalar boundaries, original
logical order, unavailable local route and protected/unknown redaction.
Require production long-input bounded fragmentation, evidence/native
coalescing and mapping, actual charged resources and matched latency;
prototype fails long-input budgets. A native markup exact-selector/token
and mark/rate/stop decisive rejection conditions, B same-owner serial
alternative; no sound claims from callbacks or nonempty PCM. Fresh alpha
Automatic only after local voice qualification; existing users opt in.
All R1 numeric thresholds remain provisional. D0 independent acceptance
and W1-WINDOWS actual native/user qualification remain required.
