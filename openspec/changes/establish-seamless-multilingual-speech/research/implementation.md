# Implementation and gap map

Read AGENTS.md, proposal/design/spec/tasks/acceptance and relevant output/config/text/document/natural voice deltas, architecture.md and voice-roadmap. Static read-only inventory references below use Windows integration b2c396ce5580e985c3f9838bcc6f05278f04c4d0; reproduce with git show REV:PATH | nl -ba. The research base predates some integration details; reconcile with latest accepted W2/W1 source before production.

## Text and acquisition

| File under crates/ | Existing capability | Gap / owner |
|---|---|---|
| xa11y/xa11y-windows/src/ia2.rs:302-317, 461-502, 864-879, 2076, 2264-2294 | Locale interface declared; text attribute calls carry offsets; used for font/spelling and probes | W1 acquire precise language run metadata, validate actual offset units; do not infer whole text from first run |
| xa11y/xa11y-windows/src/uia_element.rs:290-299 | Annotation text attributes read; public UIA CultureAttributeId exists | W1 probe culture on bounded native ranges, mixed/unsupported distinct, map LCID correctly, no per-character native RPC |
| okur-windows/src/text_context.rs, native_context.rs; okur-core/src/event.rs:79-107 | TextContext string/caret/selection/font/native word, line, spelling, structure | No language run field; add optional revision-bound sidecar without changing inherited replay serialization |
| okur-model/src/web.rs:101-125 | WebNode object attributes and first-run text attributes | Distinguish coarse inherited tag and exact runs, propagate into AOM |
| okur-core/src/aom.rs:260-279, buffer.rs, linearize.rs, linearize/bounded_lines.rs, bounded_words.rs | AomNode text/attributes and bounded virtual buffer | W2/document owner propagate scoped metadata through bounded publication and deltas without changing anchors |
| okur-core/src/semantic_contract/text.rs:6-87 | Half-open numeric UTF8/UTF16/scalar or opaque native token, validated revision, stale and protected/unknown rejection | Scalar boundary is not grapheme boundary; validate using existing unicode-segmentation =1.13.3; preserve original logical order, no normalization or bidi reorder |
| okur-core/src/editing.rs:171ff | grapheme_at_scalar / caret helpers | Reuse; cover niqqud, accents, emoji ZWJ, regional indicators, CRLF and directional controls |
| okur-runtime/src/events/document_publication.rs, coverage/plain_field/history/logical_unit.rs; speech/output_port/document_window/plain_reading.rs | bounded publication and original unit reading binding | Current unit only; partial continuation not whole paragraph; no cursor update from detection |
| xa11y/xa11y-linux/src/atspi.rs:716,4249,4778; okur-linux-model/src/page.rs:801-825 | AT-SPI attributes acquired; test explicitly drops language in normalization | preserve language separately; demonstrable data loss; native live behavior NOT RUN |
| xa11y/xa11y-macos/src/ax.rs; docs/allaloud/architecture/architecture.md | vendored native AX seams, no established Mac runtime | later Mac owner probe attributed ranges, speech and permissions independently |

Malformed, overlapping, stale, split-grapheme or excessive metadata must not corrupt original text; reject affected hint, keep ordinary text if safe. Do not derive language from UI, keyboard or OS locale. Protected and unknown sensitivity redacted before detector, diagnostics and history; no raw content or hashes.

## Presentation and output

okur-core/src/announcement.rs:18-155 PartKind Name/Value/Role/State/Message/Text, Part has text/short, no language; render inserts historical control marks. SpeechFormatter (speech.rs:16ff) supplies semantic messages. Preserve role/state markup and history; generated message locale known by catalog; application text detected independently. Do not treat marker bytes as script.

speech.rs:1389ff InstalledVoice id/name only and SpeechOutput plain/character/symbol/phonetic/spell/marked/configure; legacy okur-runtime/src/speech/thread.rs:17ff requests, :912ff SpeechOutput, distinct cursor context rates tests. Context voices are not language routes and legacy queue not W2 authority.

okur-runtime/src/speech/mod.rs: prepare_fenced_speech, prepare_fenced_presentation, prepare_fenced_history, prepare_fenced_page_unit; dictionary and punctuation processing, immutable manager revision, invoke_fenced_speech at :606ff calls TtsEngine::speak_tagged once. Add language plan during existing reserved CPU prep, mapping source to transformed native text, preserve explicit SpeechForm Running/Symbols/Character/Phonetic and original history. Never infer authority from length or language.

output_port.rs:26-49 MAX_OUTPUTS=64, MAX_OUTPUT_BYTES=256KiB, utterance=16KiB, marks=64, announcement items=1024, history=32 entries/64KiB, critical/interactive reservations. :73ff OutputTag epochs; :192ff ReadingSession; :808ff SpeechMark id + UTF8 offset; :842ff NativePronunciation route/manager revision/form/punctuation/processing/pitch; :874ff Entry retains provenance/stage/marks/backing charge. :1041-1075 native_marks and mark_at_native_offset map exact unmodified payload and explicitly require separate mapping for rewritten SSML. :1081ff backing reservation, :1314ff logical_start_mark one start mark, :2163ff native terminal, :3413ff submit, :4340ff begin_native_call, :4408ff callback. Preserve all original fences, history generation, cancellation, receipt identity, bounded accounting and health. Tests stale callbacks :5727, backing :7178, offset mapping :8423. No second queue, no per-word output slot, no native work in keyboard hook, no progress from submission or arbitrary offset. Retain charge until actual release.

## Settings

okur-core/src/settings/selected_profile.rs:7-79 only SAPI exact token/default, rate -10..10, volume <=100, max ID 4096, rejects other fields. VoiceSettings legacy contexts not language-specific. SelectedProfileControl catalog/current/request/result. okur-runtime/src/speech/selected_profile.rs ProfileOwner/NativeProfileChange; existing w2-selected-profile-transaction.md explains exact old-owner drain, new identity/readback, fresh health, applied receipt THEN core layer/save; catalog 4096 entries/256KiB. settings_file.rs:93ff preservation, :291ff save_layers, :393ff BackgroundStore. Native applied != durable file.

Private 92a84775 diff: engine/selected_profile.rs unchanged private OK avoids legacy save; ui/settings_tree.rs restricts controls. Actual save/restart still open per issue #6 comment 7665453614. Do not call configure per span or misuse selected-profile transaction to switch every word. Add new explicit version and atomic language-preference snapshot under W2 review; unchanged restart retains exact bytes.

## Native path

SAPI legacy sapi5.rs:157ff plain, :176ff pitch XML, :199ff marked, :266ff stop, :346-398 catalog and selection; language None in catalog, legacy name match not exact token proof. Selected sapi5/tagged.rs:237-260 SPF_ASYNC|SPF_IS_NOT_XML, :911-960 accepts only zero pitch and no mark or tag start, stores original Operation then native stream. :707ff observe, :961ff control; profile.rs:56-145 exhaustive exact token enumeration with observed end and catalog ID/name only. Controlled stream/endpoint/selected_owner maintain custody. Need actual new scoped markup or child interface, not formatting tweak. Preserve freshness/purge/drain, independently established original native handle.

OneCore onecore.rs:429-440 Language already available; :446ff plain SynthesizeTextToStreamAsync; :520ff chunk overlap/WAV/WASAPI/cancel, legacy per-stream max 32MiB. Not selected tagged route; no separate legacy queue allowed. Linux speech.rs:170ff SSIP messages and marks, :234ff stop, :274ff language catalog, :301ff set voice; external module must be local and exact. Mac future AVSpeech only architecture direction, no live owner.

Evidence: read-only source and branch diff, no builds on these branches. Issue #6 7671991953 establishes research; 7663758683 actual modal open/close only; 7665453614 x64 pass, ARM64 hosted foreground refusal and save/restart open. No private evidence folders read. Native behavior and provider availability remain NOT RUN.
