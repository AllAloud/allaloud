# Recognition results and exact scope

## Corrected R1 metric

Independent D0 review issue #6 comment 7672315370 agrees with our recount. 50 internal single-word lexical spans correct in R1, only 40 isolated with same distinct supported surrounding language; 10 three-language internal spans. Isolated direction counts he->en 11, en->he 9, he->ru 3, ru->he 3, en->ru 7, ru->en 7. 263 supported lexical spans still correct. R1 immutable evidence not rewritten. No statistical generalization.

## Frozen R2 corpus

Separate commit d0ba023dfd8808b1e9aff2008b0ac1a98896a759 before algorithm; original labels and template source in holdout.jsonl and CORPUS.md, freeze hash verified. 430 records. 300 isolated foreign words (50 per pair; each target surrounded by same other language, some Hebrew attached prefixes); 50 distractors (four same-script languages 10 each, Arabic/Japanese five each), 30 edge cases, 48 metadata variants derived from six examples, 2 synthetic sensitivity controls. 48 one-two-letter,142 three-five,110 six-plus isolated targets. Independent from predictions, but no independent native speaker author/reviewer, repeated template families and vocabulary. Some gold boundaries include neutral punctuation or inside EGC; they are lexical labels, not permission to split a grapheme. Derived goldens.jsonl calculated separately by Python prefix lengths; evaluator validates exact source coordinates. No tuning on frozen R2; a separate independent set remains necessary.

| Direction | R1 isolated | R2 script | R2 script+orthography |
|---|---:|---:|---:|
| he->en | 11 | 50/50 | 50/50 |
| en->he | 9 | 50/50 | 50/50 |
| he->ru | 3 | 50/50 | 50/50 |
| ru->he | 3 | 50/50 | 50/50 |
| en->ru | 7 | 50/50 | 50/50 |
| ru->en | 7 | 50/50 | 50/50 |

300/300 in both; all 300 have exactly three effective native runs using synthetic catalog (host, foreign, host). No speech engine called. All 30 edge cases reconstruct original text in exact logical order with EGC-safe evidence and effective-native boundaries; 83/83 scored lexical parts (including predeclared ambiguous alternatives). First evaluator mistakenly included three labeled punctuation-only "." parts (83/86). Corrected scoring to exclude zero-letter/mark parts; first-results.json and first-predictions.jsonl preserve initial result; planner and corpus unchanged. Gold labels and scoring do not prove number/punctuation pronunciation.

| Distractor | Script wrong / abstained | Orthographic wrong / abstained |
|---|---:|---:|
| fr | 10 / 0 | 10 / 0 |
| uk | 10 / 0 | 5 / 5 |
| bg | 10 / 0 | 10 / 0 |
| yi | 10 / 0 | 10 / 0 |
| ar | 0 / 5 | 0 / 5 |
| ja | 0 / 5 | 0 / 5 |
| Total | 40 / 10 | 35 / 15 |

Neither candidate correctly identifies unsupported language in unmarked samples; abstention is not identification. Explicit unknown/unsupported route may still use approved fallback for access, not a recognition pass. predictions.jsonl includes hypothesis, requested route, effective language and native run count, so fallback cannot mask incorrect hypothesis. Orthographic abstention uses distinctive Cyrillic letters and Yiddish ligatures as cautious cues; five Ukrainian false routes removed, no gain for Yiddish in this corpus and no safe discrimination for shared words. Do not add more heuristics tuned to this set. Script-derived route is low-confidence evidence, not claimed certainty. Same-script advanced recognition P1; explicit known unsupported tags remain unsupported and local fallback explicit.

## Prototype scope

planner.py calls the already-installed ICU C interfaces via Python ctypes, exact libicu*.so.76; ICU 76.1 Unicode 16.0, unlike R1 Unicode name approximation. UBRK_CHARACTER root gives UTF16 EGC boundaries; convert only scalar boundaries, independent coordinate arrays; uscript_getScript and uscript_getScriptExtensions, u_charType for letter/mark decisions. Strong base script and compatible combining marks; unsupported/mixed script abstain; neutral emoji, punctuation, numbers, bidi controls retain source; attach neutral to previous effective strong route or next if leading. Coarse inherited hint cannot introduce spurious voice at whitespace. Exact compatible tags preferred, conflicting supported tag gives script-conflict in Automatic, explicit unsupported tag remains unsupported; inherited only weak, manual scoped override before recognition result; Metadata-only uses eligible tags and no script detector; Off does not invoke classifier, retains default route. Prototype BCP47 parser supports limited syntax/primary alias iw->he, not full registry; no locale inference from keyboard/UI. Provider token coordinate must be resolved by native source owner, not supported by standalone prototype. Malformed hints stale, out of bound, inside surrogate or grapheme, or same-provenance overlapping conflicting invalidated; diagnostic reason only. Exact/inherited proof synthetic not live API. Source bytes never normalized or bidi-reordered.

Immutable dataclasses Profile/Voice/Hint, exact synthetic provider IDs and rates, missing or nonlocal route explicit fallback or unavailable; no native configuration writes. Max 16KiB source,64 hints,64 native runs,256 evidence spans (research-only new representation cap, NOT approved runtime accounting). Evidence spans preserve provenance; separate native runs merge adjacent same effective token/rate even if punctuation/evidence differs. This avoids per-word engine restarts from neutral separators. Protected/unknown sensitivity returns before text encoding, detection or metadata access (None input mock). No user content storage. URL and certain code syntax treated as literal, explicit semantic literal ranges accepted; no general language-specific code/URL pronunciation. Neutral fallback and unsupported tag behavior explicitly characterized; generated catalog labels and dictionary transformations not implemented in prototype. Production requires mapping from original semantic source through pronunciation/markup/native marks, not simply original scalar offsets. No cursor/selection edits or actual native token/voice verification.

Executable controls: eight exact manually specified EGC cases (surrogate emoji, niqqud, decomposed accent, CRLF, ZWJ family/skin tone, flag, variation selector), Script_Extensions shared Japanese mark and inherited combining mark, UTF8/UTF16/scalar range positives and invalid offsets, stale/overlap/alias, three modes and manual, unsupported/absent/remote voice, coalesced native runs, protected no-call, max source/spans/hints refusal. 48 metadata cases x3 modes =144 pass, deterministic rerun matches predictions. Metadata-only and Off tested not calling classify (metadata still uses EGC validation). Frozen goldens validate exact lexical coordinates, not all are EGC boundaries; planned boundaries explicitly checked. No claim independent human approval.

## Performance and limitations

Results.json: warm 3800 calls each, script classification including offset and EGC p50 173.032us / p95 245.512us / p99 343.275us; full plan p50 433.787 / p95 609.544 / p99 760.621us. Orthographic 188.829 / 258.640 / 340.407us; full 457.254 / 612.931 / 762.012us. Process peak RSS 31576 KiB, not incremental. Timing varies and is not native Rust or audio. Size sweep shows long ordinary inputs reject or far exceed proposed budget; see voices-and-performance.md. No production allocation safety or safe fragmentation established. Keep this negative evidence; W2 must use compact streaming/range representation and original bounded document continuation rather than just raising limits. No new production dependency approved; ICU is research oracle only, evaluate existing Rust unicode-segmentation and compatible script tables after approval.

## Decision

Proceed with approved script-first baseline direction. Keep orthographic abstention experimental until independent holdout and false-abstention review; not required for P0. Do not wait for general language identification to prove three cross-script routes. Independent language review, realistic unseen examples, large/fragmented inputs, native source mapping, actual listening and resource/owner qualification remain required.
