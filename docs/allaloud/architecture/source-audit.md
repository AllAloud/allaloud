# Source and evidence audit — follow-up

Read-only inspection of pinned AllAloud source, not a build or complete unsafe-code audit. Exact source pins: Windows a7ca1dbacd09e5294b8de74c75a565899a1ef866, Mac 4a70c0b02fa0969a60ecd7400e5f43f237bcd51d. B1/B2 proposals independently validated in temporary OpenSpec-only exports: B1 26/26, B2 27/27. No original restricted materials read. The source review below supersedes grouped baseline-only assumptions, not the existing implementation evidence.

| Source path/symbol at pin | Observed engineering fact | Disposition / regression |
|---|---|---|
| a7 okur-runtime/src/host.rs take_for_key, busy_key_action, hook.start | waits for mutex up to 150ms; legacy busy reader chords consumed even when engine not handled; callback executes handle_key_event while holding engine mutex | refactor admission seam only; preserve legacy parity path; explicit new bounded reservation and paired tests, migrate old busy expectation openly |
| a7 okur-core/src/actions.rs ApplicationActions | bool focus/activate and page binding, comments require quick return inside key callback; provider-specific spreadsheet and OCR operations exist | additive typed action port, move native effects off hook; no full rewrite or Windows API emulation |
| a7 okur-runtime/src/events.rs EventSink::bounded/send_scoped, DocumentEpoch | 256 cap in host; mouse reserve one eighth; stale return and deliberate shed can be true; epoch wrapping; critical overflow faults | preserve queue; typed outcome, checked session generation and byte limits; tests with 4/8 entries |
| a7 okur-runtime/src/watchdog.rs Registry/WorkerWatch/Supervisor | separate thread 100ms poll, worker caps 64; mutex busy period; key 750ms, engine/page 15s deadlines in host | retain supervisor; prove independence even with wedged worker, avoid unbounded blocked-lane replacement |
| a7 okur-runtime/src/host.rs build_off_engine, event_task | scoped logical cancellation and MAX_PAGE_BUILDS semaphore; native blocking closure cannot forcibly cancel | preserve bounded builds and permits through native return; add scope match and resync |
| a7 okur-windows/src/hook/windows.rs handle_keyboard | try_lock callback but consumed ledger uses lock; native password focus local HWND style/class check; reports slow callback only after return | no provider RPC in hook; nonblocking native ledger and lease; secure/editable Unknown pass, no silent key swallow |
| a7 okur-windows/src/text_context.rs native_password_focus | local class/style check returns false when invalid HWND, only Win32 EDIT-like case | useful fast guard but not proof unprotected for other providers; fail-closed for capture and fresh context required |
| a7 okur-core/src/engine/tests.rs browser_address_typing_survives_delayed_focus_and_page_load, background_live_region_refresh_cannot_announce_a_new_document | explicit regression tests exist | preserve and add native chrome input race; source test exists ≠ actual pass |
| a7 okur-core/src/engine/focus.rs handle_focus_event; page.rs handle_live_region_event | recent atomic echo heuristic uses 500ms and title/window match, then text equality (not verified same object); live region keeps intentional repeated atomic content | retain current guarded behavior until causal fixture, replace only heuristic when stronger identity/provenance available; no generalized text dedup |
| a7 okur-windows-model/src/event_trace/tests.rs paired_chromium_events_say_one_atomic_announcement_not_the_window_title, msaa_protected_edit_cannot_import_a_stale_provider_value_or_text | synthetic paired event and protected value tests exist | preserve, extend source identity and distinct repeated alerts; real BlindBase cause unconfirmed |
| a7 okur-core/src/event.rs TextContext/UnitTexts/LineStructure | offsets are scalar characters; selection only ordered pair, native word and line optional; structural fields for comments/spelling | versioned range adapter, absent/unknown explicit, grapheme/bidi tests; retain existing replay shape |
| a7 okur-core/src/engine/cursors.rs ActiveCursor, route_okur_to_pc, route_pc_to_okur; screen_model.rs ScreenModel/ScreenRun | existing distinct cursor modes and geometry | extend scoped anchors, don't replace review engine |
| a7 okur-core/src/buffer.rs VirtualBuffer, PageIndex::build, TableGrid | indexes and table spans already exist | preserve; bounded partial root pages, revision/delta and stable anchors, no second Mac virtual buffer |
| a7 okur-core/src/engine/say_all.rs hold_say_all/say_all_after_refresh/speech_reached | existing refresh anchor and mark handling | preserve; generation-tagged audible progress vs submitted |
| a7 okur-core/src/document.rs announce_revision, form_field_at, comment_viewer, page_reached | inherited rich document semantics | preserve; native provider capabilities and real Office/iWork tasks, not separate app engine |
| a7 okur-core/src/announcement.rs PartKind/Part/Line/Announcement | structured parts with rendered strings, context and short forms | preserve profile rendering/parity, add typed semantic facts incrementally |
| a7 okur-runtime/src/speech/thread.rs SpeechThread::start_with_timeout, carry_out, poll_provider | existing bounded requests 512, catalog queue 4, interruption counter, worker health and restart; startup wait 15s | preserve worker and recovery; separate semantic output budget and control lane; no claim existing 512 slots meet proposed byte or interrupt limits |
| a7 okur-runtime/src/synthesizer.rs TtsEngine, SynthesizerFactory | existing exact IDs, marked speech, follows_marks false default, worker health and catalog methods | adapter for epoch, capability and observed audio; no second TTS system |
| a7 okur-core/src/settings_layers.rs SettingsLayers::resolve/change, session and focus layers; okur-runtime/src/settings_file.rs write_whole/set_aside/BackgroundStore | existing layered config and sync+rename single file, unreadable file set aside and background store | preserve; add transaction across related files and last-good rollback with fault tests; no config rewrite |
| a7 okur-core/src/apps/windows/{explorer,word,excel,terminal,taskbar,settings,...}.rs and apps/web/google_docs.rs | existing app-specific rule modules | keep as compatibility layer; use scoped declarative profiles where equivalent; real per-task tests, upstream fixes preferred |
| a7 okur-linux/src/{events,keyboard,actions,speech,ui}.rs | existing Linux implementation | preserve AT-SPI/X11; no inferred Wayland support |
| a7 tests/windows/{live-smoke.ps1,coverage_report.py,performance_report.py,workload_report.py,package-smoke.ps1,voice-render-smoke.ps1} | existing separate native fixture, reports, packages and speech diagnostics | extend actual artifact/trace schema, no duplicate lab, preserve strict assertions |
| 4a okur-macos/src/keyboard.rs key/Dispatch and tap_policy.rs | bounded sync_channel(8), accepted command can later drop stale; native pair rules; explicit Exit | retain native tap/ledger, unify accepted command terminal outcome and freshness, physical pairing/handover gates |
| 4a xa11y-macos/src/reader.rs ReaderSession::new/read_window/snapshot_scoped/read_text | AX timeout 150ms per call, 64 nodes/depth12 and deadline; Option result, wrapping focus/window generations | native owner intact; typed errors, root/object tokens and transaction deadline; per-provider range capabilities |
| 4a okur-macos/src/actions.rs MacActions::focus/activate | both false; window and caret query supported pilot | introduce genuinely supported AX actions, no broad object activation claim |
| 4a okur-macos/src/text.rs utf16_boundaries_are_scalar_offsets, invalid_or_oversize_ranges_are_rejected | existing scalar conversion, max range pilot and tests | add grapheme/revision/selection direction; preserve native tests |
| 4a okur-macos/src/speech_rust.rs main_call, stale_callbacks_do_not_advance_or_finish_new_utterance | retained main-thread session, bounded worker wait, old delegate callbacks fenced | retain opt-in backend, compare actual audible/voice/device/stop; don't force switch |
| 4a okur/src/cli.rs Doctor, run.rs first_start | Mac permission diagnostic, startup wizard disabled while native UI missing | preserve and later qualify accessible UI/permission onboarding |
| base Platform + a7 speech and core model | no actual Braille transport or isolated extension runtime in reviewed interfaces | introduce narrow optional Braille transport; declarative extension pilot first; no unsupported claims |

## Latest independently retrieved CI logs

Windows run 47094921252, exact a7 SHA, actual failed job steps retrieved via GitHub jobs API and job-log filters. Not a rerun. Coverage table independently observed:

| Suite | x64 | ARM64 |
|---|---|---|
| Advanced | 20 passed | 16 passed, 2 failed, 4 not reached |
| Chrome | 13 passed | 2 passed, 1 failed, 11 not reached |
| ChromeLandmarks | 6 passed | 2 passed, 1 failed, 4 not reached |
| Performance | 40 passed | 37 passed, 1 failed, 2 not reached |
| Speech | 3 passed, 2 blocked | 3 passed, 2 blocked |

| Job ID | Failure evidence | Next diagnostic |
|---|---|---|
| 144215719196 Performance | focus-sample-027: guarded keys --allow pwsh, AllAloud CI Window Shift+Tab; aggregate timing also failed | reproduce fixture activation and exact key journal, compare observed foreground and actual effect; timing report includes harness startup/log matching, not audible |
| 144215719404 Advanced | native-text-focus: guarded Home; advanced-group-setup: guarded F2 End, expected PowerShell fixture | verify focus HWND and fixture process before command; do not bypass guards |
| 144215719510 ChromeLandmarks | web-snapshot: guarded Chrome Ctrl+Home | inspect target foreground and native effect, rerun same SHA |
| 144215719569 Chrome | IA2 snapshot failed: no Chrome_RenderWidgetHostHWND in window | verify renderer widget and page readiness, separate provider failure from fixture activation; no broad browser conclusion |
| 144218458507 Consolidated | failed aggregate with above suite failures, speech blocked both architectures | keep failed status, inspect exact run attempts, no release promotion |

Do not classify product vs hosted-runner cause without full fixture journal/artifact. Existing guarded failures are actual failed run checks; downstream not reached is not pass. No new native test execution in Agent C.

Mac run 47060928512, job 144095927713: all steps successful including native ARM64 host/toolchain, formatting, strict lint, adapter/deterministic replay/CLI tests, native build, Mach-O packaging, noninteractive smoke, permission-gated fixture, listen-only tap, native speech delegate AND Rust AVFAudio pilot delegate. Confirms native compile and controlled smoke at exact pin; no physical suppression, actual acoustic, VoiceOver handover or broad provider coverage.

## Existing test migration discipline

Never delete inherited tests or reduce parity denominator. Tests encoding obsolete policy (notably busy-engine reader chord consume) must be explicitly retained for old compatibility path or revised with owner-reviewed rationale and paired replacement assertions. New tests must demonstrate that changing behavior corrects a safety defect without losing normal supported reader commands. Existing console, atomic alert, address-bar, protected-field, UTF16 and stale-speech tests remain regression anchors. No native claim inferred from their presence in source.

Full independently retrieved consolidated coverage is in windows-current-coverage.csv: {'passed': 42, 'blocked': 2, 'failed': 4} suites; scenario checks {'passed': 490, 'failed': 5, 'blocked': 4, 'not_reached': 21, 'not_tested': 0}. This is the exact a7 run, not the older reconstructed 778ee20b run.
