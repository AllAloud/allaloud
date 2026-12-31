## Context

One shared runtime and native in-process adapter, after accepted upstream-first convergence. Carry forward the source disposition map and known gaps. A green build is not a real screen-reader session.

## Goals / Non-goals

A guarded ordinary-use closed beta with responsive familiar keyboard operation, clear local speech, settings and safe recovery. No full incumbent-reader equivalence or release without owner approval.

## Decisions

1. Reuse first-slice qualification and existing fixtures, then test actual Notepad, Explorer, Edge/Chrome, accessible Settings Center and authorized BlindBase. Cover focus/title, document and native structural reading, browser headings/links/forms, address or input field editing, keyboard modes, caret/selection, navigation, interruption and no accidental duplicate/lost actions. Measure outcomes against reference expectations; unsupported operations are explicit. Synthetic fixtures are not actual private-app acceptance.
2. Verify UIA focus/text/range/navigation, causal equal-text events, real ordinary hook and key pair restoration, native profile selection and refusal of privileged/secure desktop. Use the reviewed supervisor containment and independent stop; no indefinite foreground admission wait. No protected content capture; use synthetic profiles and test data, explicit authorization for real-device tests. Leave incumbent recovery available; controlled handover and documented coexistence boundaries, never demand uninstallation or permanent disabling.
3. Preserve ML-01..09 P0 from the reviewed multilingual proposal (immutable source 103997bdaf921480df1a450b833e3c9080471a8b): actual English/Hebrew/Russian native voices and all pairwise switches, Unicode grapheme/RTL correctness, explicit language/fallback, independent rates/volume/profile setting persistence, speech boundary/interrupt/recovery, bounded long input, offline privacy, native app tasks and consented blind listening. Test logical output separately from actual audio. No neural/AI or ML-10/11 expansion.
4. Native accessible UI and settings must be operable end-to-end by keyboard and reader, including contrast/scaling, selected voice/rate/language, save/reopen/restart, denied or revoked permissions, failed/corrupt settings preserving a recoverable profile.
5. Distribution: unsigned isolated portable x64/ARM64 archives plus a separately qualified ordinary x64 per-user installer (owner direction, 2026-12-31), accessible launch/stop instructions, checksums and rollback; no UIAccess, elevated mode or signing claim. State actual architectures, known limitations, safe use and recovery. Candidate-specific performance/quality gates and measured actual app latency must pass or have documented owner disposition; no silent regression. Reuse current native CI and physical tests.

## Risks / Trade-offs

Actual platform APIs, voice availability and incumbent behavior differ; no generalized support claim from one fixture. Hold unavailable native hardware scenarios explicitly. Advanced features are deferred and old tasks remain open; prefer fixing user-visible/reproducible defects over new test infrastructure.

## Migration Plan

Accept convergence, conduct a supervised ordinary session, expand to the bounded real apps and multilingual tasks, verify package/rollback, conduct independent review, then request separate owner authorization for closed-beta distribution. Stop on unsafe failure, restore keyboard and speech, revert candidate checkpoint/profile.

### x64 installer scope (owner-approved)

Use official pinned NSIS 3.13, native standard wizard and no privileged installation. The existing machine-wide setup/UIAccess implementation is not admitted for this beta. Package the independently qualified 867decb reader and native UI byte-for-byte rather than rebuild or substitute. A small native asInvoker Win32 launcher starts the existing control-center entry point Off in a dedicated marked beta profile, without a console, shell or PowerShell. Hold the per-session mutual-exclusion guard for the launcher and setup lifetime, prevent replacement/removal while running, retain the reader's existing emergency stop, contain child processes and preserve isolated settings through reinstall. Start Menu and HKCU Apps uninstall only; no automatic launch or elevation. Uninstall only owned files and preserve the explicitly independent marked profile unless the user separately chooses removal. Build/test on disposable Windows x64; actual UI automation verifies wizard, ordinary shortcut, Off state and emergency stop while Off, guarded upgrade and uninstall. Physical blind listening, active recovery, SmartScreen and independent Windows x64 hardware remain open. No publication or tester invitation by this engineering change.
