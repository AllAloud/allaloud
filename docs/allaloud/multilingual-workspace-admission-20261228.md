# Multilingual workspace admission — 2026-12-28
- Source baseline: a2fb32be92faccd6729e385571a484fc3300b46a.
- New neutral private workspace crate: okur-language. Research harness retains the exact frozen corpus and delegates to this single implementation. Optional okur-runtime/multilingual-routing adds the SpeechFence adapter over existing SessionGate; no default feature or live speech plumbing.
- Registry archive SHA-256 (verified cache bytes against Cargo.lock):
  - unicode-general-category 1.1.0: 0b993bddc193ae5bd0d623b49ec06ac3e9312875fdae725a975c51db1cc1677f (Apache-2.0)
  - unicode-script 0.5.7: 9fb421b350c9aff471779e262955939f565ec18b86c15364e6bdf0d662ca7c1f (MIT OR Apache-2.0)
  - unicode-segmentation 1.12.0: f6ccf251212114b54433ec949fd6a7841275f9ada20dddd2f29e9ceea4501493 (MIT OR Apache-2.0)
- All three dependency versions use Unicode 16.0; no transitive packages for this crate. Archive notice text (Unicode-script CRLF normalized to LF only) plus official Unicode data license and release notice retained under licenses/okur-language. Unicode terms: https://unicode.org/copyright.html; release: https://www.unicode.org/Public/16.0.0/ucd/ReadMe.txt.
- Root lock changes insert only the neutral crate and three dependencies; no existing registry version/checksum changes. Default runtime dependency tree excludes language crate; opt-in tree includes it exactly once. xa11y registry graph integrity passed across existing target/features.
- Portable harness: 29 synthetic/contract tests pass on 1.99.0. 318 held-out targets, 30 edge partitions, disclosed same-script ambiguity, 94,208 bytes and 12,288 synthetic serial children with exact reconstruction. No new corpus reference data.
- Runtime fence has two tests using actual SessionGate generation changes (focus/document/output, source/profile/manager mismatch, retirement and retained child backing). Strict source checking for new crate/integration: no unwrap/expect/panic macros. Targeted tests and strict Clippy on Rust 1.97.1 pass; 1.99.0 full runtime tests 48/48 and strict Clippy for all targets/features passed.
- Strict OpenSpec: 21/21; new change admit-multilingual-speech-routing. CI workflow extends portable and Windows hosted jobs with opt-in tests and standalone oracle. No user settings, hooks, platform drivers or release touched.
- Remaining: native catalog/profile persistence, native provider selection/readback and actual bounded ledger, presentation/mark delivery and actual audio/stop verification. Existing speech defaults remain unchanged. No runtime activation or daily-use beta claim.

## Persisted voice profiles and native catalog admission (local qualification)
- Added a typed, optional multilingual member to the original VoiceSettings
  (including existing named voice profiles and layered TOML persistence).
  Legacy absent settings mean Off; explicit Off retains the selected language
  voices and overrides inherited Auto. No new settings database or preferences
  file, no UI or speech activation.
- Exact provider + opaque native voice ID and -10..10 logical rate are stored;
  availability is deliberately NOT persisted as a user assertion. The
  optional runtime resolver accepts only an unambiguous matching installed
  local voice in the current provider, with a matching conservative
  language/script tag. Unknown, remote, download-required, wrong locale,
  invalid, missing and other-provider choices have distinct status. Explicitly
  configured fallback is the only fallback. Off skips catalog inspection.
- Native observation: existing Windows SAPI5 get_voices currently returns no
  language metadata and get_rate is cached; actual COM token language/rate
  readback is still needed. Existing Mac AVSpeech enumerates language tags,
  not verified offline availability. Neither is silently promoted to verified
  local status by this portable resolver.
- Rust 1.99.0 local tests: okur-core 746 passed + 3 pre-existing ignored, catalog
  7/7; okur-runtime opt-in 52/52. Actual disposable TOML restart test covers old
  config, named profile, opaque IDs/rates and per-application explicit Off.
  Strict Clippy all targets/features for the three affected crates, fmt
  workspace, strict OpenSpec 21/21 all pass. BCP47 and provider keys are
  narrowly declared as non-spoken machine identifiers, not a catalog bypass.
- The native owner must still re-enumerate local availability, advance profile
  generation on changes and confirm native provider identity/rate before every
  child. Tasks 2.1–2.4 remain incomplete; user-facing activation is not claimed.
