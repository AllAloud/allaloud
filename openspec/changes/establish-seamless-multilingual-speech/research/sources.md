# Public source register, accessed 2026-12-13

All sources describe documented behavior or upstream claims, not independent measurement. Links retrieved during this research; no competitor code copied. Exact dependency versions not adopted, current maintenance snapshot is docs/repo availability rather than full maintainer audit.

- S1 Apple VoiceOver macOS 26 voices settings: https://support.apple.com/en-euro/guide/voiceover/cpvouspvoices/mac — Detect Languages.
- S2 Apple change VoiceOver voice: https://support.apple.com/guide/voiceover/change-the-voiceover-voice-unac009/10/mac/26 — add voices, adjust voice.
- S3 NVDA 2026.2 user guide: https://download.nvaccess.org/releases/2026.2/documentation/userGuide.html — automatic language/dialect and punctuation language. GPL reader code not reused.
- S4 Freedom Scientific languages demo: https://support.freedomscientific.com/SurfsUp/11-Languages.htm — language switching.
- S5 Freedom Scientific FSCast 249 September 2024 transcript (JAWS 2025 beta): https://blog.freedomscientific.com/wp-content/uploads/2024/09/FSCast249Transcript-September2024.htm — prediction without site metadata.
- S6 Freedom Scientific Swedish release page JAWS 2025 (English text): https://freedomscientific.se/news/view/vad-ar-nytt-i-jaws-20251/ — local prediction and settings path; current 2026 release notes https://support.freedomscientific.com/Downloads/JAWS/JAWSWhatsNew?version=2026.
- S7 JAWS 16 voice settings: https://support.freedomscientific.com/downloads/jaws/JAWSWhatsNew?version=16 — per-language settings.
- S8 Microsoft Narrator appendix: https://support.microsoft.com/en-us/accessibility/windows/narrator/appendix-a-supported-languages-and-voices — Asaf, Pavel/Irina OS names, not actual API inventory.
- S9 Narrator reading text: https://support.microsoft.com/en-us/accessibility/windows/narrator/chapter-4-reading-text — installed voice switching.
- S10 UAX24 https://www.unicode.org/reports/tr24/; related normative UAX29 https://www.unicode.org/reports/tr29/ and UAX9 https://www.unicode.org/reports/tr9/ — script/grapheme/bidi.
- S11 unicode-script 0.5.8 https://docs.rs/crate/unicode-script/latest/builds and https://docs.rs/unicode-script/latest/unicode_script/ — generated tables, version; license header https://docs.rs/unicode-script/latest/src/unicode_script/tables.rs.html.
- S12 existing unicode-segmentation 1.13.3 pinned by repo Cargo.lock; review exact notices before additions.
- S13 Whatlang 0.18.0 MIT https://docs.rs/crate/whatlang/0.18.0 and https://github.com/greyblake/whatlang-rs — classifier, supported languages, code license.
- S14 Lingua 1.8.0 Apache-2.0 https://docs.rs/crate/lingua/latest and https://github.com/pemistahl/lingua-rs — rules/models, Leipzig corpora, features; training/model rights pending.
- S15 Whichlang MIT https://github.com/quickwit-oss/whichlang — 16 languages, upstream benchmark and model architecture.
- S16 fastText model sizes and license https://github.com/facebookresearch/fastText/blob/main/docs/language-identification.md — LID176 model CC-BY-SA, NLLB NC; no weights acquired.
- S17 Apple Natural Language https://developer.apple.com/documentation/naturallanguage/identifying-the-language-in-text — public API only.
- S18 Microsoft WinRT https://learn.microsoft.com/en-us/uwp/api/windows.media.speechsynthesis.speechsynthesizer.allvoices ; https://learn.microsoft.com/en-us/uwp/api/windows.media.speechsynthesis.speechsynthesizer ; https://learn.microsoft.com/en-us/uwp/api/windows.media.speechsynthesis.voiceinformation — catalog, SSML, language per voice.
- S19 Microsoft SAPI 5.4 XML TTS https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee431815(v=vs.85) — voice matching semantics, rate, bookmark.
- S20 eSpeak NG https://github.com/espeak-ng/espeak-ng and https://github.com/espeak-ng/espeak-ng/blob/master/docs/languages.md — languages, GPL.
- S21 Speech Dispatcher https://github.com/brailcom/speechd and https://github.com/brailcom/speechd/blob/master/doc/speech-dispatcher.texi — SSIP settings/modules; no code copied.
- S22 Piper https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/VOICES.md and https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/LICENSING.md and https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/COMMERCIAL_USE.md — GPL runtime, per-voice rights, supported list.
- S23 MMS https://huggingface.co/facebook/mms-tts-heb and https://huggingface.co/facebook/mms-tts-rus — NC weights.
- S24 sherpa-onnx https://github.com/k2-fsa/sherpa-onnx — project roadmap candidate, detailed model/runtime review deferred.
- S25 Apple AVSpeech voice https://developer.apple.com/documentation/AVFAudio/AVSpeechSynthesisVoice — public selected utterance voice, not actual VoiceOver behavior.
- S26 Microsoft UIA Culture and mixed attribute https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-textattributes and https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextrange-getattributevalue .
- S27 IA2 text attributes https://github.com/LinuxA11y/IAccessible2/blob/master/spec/textattributes.md — public interface documentation.
- Internal engineering references: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7671991953 (assignment), https://github.com/AllAloud/allaloud/issues/6#issuecomment-7665453614 (settings milestone still open), https://github.com/AllAloud/allaloud/issues/6#issuecomment-7663758683 (modal evidence). Source references in implementation.md.
