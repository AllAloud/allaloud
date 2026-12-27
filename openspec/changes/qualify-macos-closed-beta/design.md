## Context

One shared runtime and native in-process adapter, after accepted upstream-first convergence. Carry forward the source disposition map and known gaps. A green build is not a real screen-reader session.

## Goals / Non-goals

A guarded ordinary-use closed beta with responsive familiar keyboard operation, clear local speech, settings and safe recovery. No full incumbent-reader equivalence or release without owner approval.

## Decisions

1. Reuse first-slice qualification and existing fixtures, then test actual TextEdit, Finder, Safari/Chrome, native settings and authorized BlindBase. Cover focus/title, document and native structural reading, browser headings/links/forms, address or input field editing, keyboard modes, caret/selection, navigation, interruption and no accidental duplicate/lost actions. Measure outcomes against reference expectations; unsupported operations are explicit. Synthetic fixtures are not actual private-app acceptance.
2. Verify AX observer generation/recovery, CGEventTap keyboard pass-through, TCC accessibility/input permission grant and revoke, secure-input/IME handling, native local speech and actual VoiceOver coexistence/handover. Independent stop must release taps and speech even when provider hangs. No forced VoiceOver disable. No protected content capture; use synthetic profiles and test data, explicit authorization for real-device tests. Leave incumbent recovery available; controlled handover and documented coexistence boundaries, never demand uninstallation or permanent disabling.
3. Preserve ML-01..09 P0 from the reviewed multilingual proposal (immutable source 103997bdaf921480df1a450b833e3c9080471a8b): actual English/Hebrew/Russian native voices and all pairwise switches, Unicode grapheme/RTL correctness, explicit language/fallback, independent rates/volume/profile setting persistence, speech boundary/interrupt/recovery, bounded long input, offline privacy, native app tasks and consented blind listening. Test logical output separately from actual audio. No neural/AI or ML-10/11 expansion.
4. Native accessible UI and settings must be operable end-to-end by keyboard and reader, including contrast/scaling, selected voice/rate/language, save/reopen/restart, denied or revoked permissions, failed/corrupt settings preserving a recoverable profile.
5. Distribution: native application package and accessible onboarding, documented signing status, checksums, safe rollback; no Apple Developer purchase or notarization assumption. No additional screen recording permission without explicit necessity and approval. State actual architectures, known limitations, safe use and recovery. Candidate-specific performance/quality gates and measured actual app latency must pass or have documented owner disposition; no silent regression. Reuse current native CI and physical tests.

## Risks / Trade-offs

Actual platform APIs, voice availability and incumbent behavior differ; no generalized support claim from one fixture. Hold unavailable native hardware scenarios explicitly. Advanced features are deferred and old tasks remain open; prefer fixing user-visible/reproducible defects over new test infrastructure.

## Migration Plan

Accept convergence, conduct a supervised ordinary session, expand to the bounded real apps and multilingual tasks, verify package/rollback, conduct independent review, then request separate owner authorization for closed-beta distribution. Stop on unsafe failure, restore keyboard and speech, revert candidate checkpoint/profile.
