# Comparative reader evidence (2026-12-13)

| Reader | Documented evidence | Empirical unknown |
|---|---|---|
| VoiceOver macOS 26 [S1,S2] | Detect Languages selects voice on recognizing text language; multiple language voices, voice-specific adjustments | exact recognition granularity, unmarked single words, metadata precedence, offline behavior for exact configuration, sound/gaps, Hebrew/Russian quality |
| NVDA 2026.2 [S3] | automatic switch for specified text language, dialect option and punctuation/voice language setting, synth-dependent | core unmarked detection not established by that setting; distinguish synth behavior and add-ons |
| JAWS 2025/2026 [S4-S7] | tag-based switching, optional automatic AI prediction introduced 2025, documented on-device; per-language voice/rate settings documented from JAWS 16 | Hebrew/Russian prediction availability, word granularity, errors and latency |
| Narrator [S8,S9] | automatic language voice selection if installed; conventional OS voice list | no proof of metadata-free word switching or SAPI availability |

No source code copied. VoiceOver is behavioral target, not inferred algorithm. Apple NLLanguageRecognizer does not prove VoiceOver uses it. JAWS is not simply metadata-only: local prediction is a relevant baseline.

## Reproducible protocol — all NOT RUN

After separate founder consent, record device, OS/architecture, application/reader/provider/voice versions, installed language catalog, UI/keyboard languages, default/per-language rates, punctuation and switch modes, offline state. Preserve independent escape and incumbent. No private text or account.

Use same goldens: plain editor, local HTML no lang, exact run tags, wrong inherited tag, conflicting exact tag; verify actual provider metadata independently (DOM alone insufficient). HTML escape source; synthetic email-like content local, never send. Compare VoiceOver Utility > Speech > Voices > Detect Languages, NVDA Speech automatic/dialect, JAWS Settings Center > Text Processing > Language Processing > Detect Language (tag and predictions). Confirm exact available modes, no invented comparator setting. Record cold vs warm. Match spoken syllables/minute rather than raw slider, voice identity distinct across platforms. Randomize order with recorded seed.

For each case use current line, word, character/grapheme, forward/backward selection, read-all; interrupt before/during/after switch, pause/resume, repeat on focus change. Cross-script all six directions, same-script French/English, Ukrainian/Russian contrasts, niqqud, emoji, numbers/names/abbreviations/URLs/code, adjacent no whitespace, metadata conflict. Compare actual sound and logical cursor; visual RTL motion distinct from logical order. Record extra language announcements, omitted/repeated words, voice, intelligibility, unintended gaps and recovery. Two independent bilingual/trilingual listeners annotate blindly when possible; third adjudicates; recognizable voices can unblind. See qualification.md for timing/sample protocol. No claims of parity or proprietary implementation access.
