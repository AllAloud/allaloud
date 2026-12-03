# Implementation baseline and evidence

Git object IDs observed on aiserver (local refs and origin-tracking refs, no forced fetch; 2026-12-03). Common specification base 441906e18811c320589a0016503ab18506bfb10a. Do not implement against that old runtime alone.

| Ref | Full SHA | Decision |
|---|---|---|
| B1 | b4804b88f14c97d319ff351ca42251f78989a202 | read-only spec |
| B2 | 72b2038ab81b57f0c54093f76dfdd6f0b359b356 | read-only spec |
| Windows beta announcement fix | a7ca1dbacd09e5294b8de74c75a565899a1ef866 | candidate runtime; live CI red |
| Windows stabilization | e4de81654fd717329b3e9b474ce0d2e294451e39 | unique commit is evidence-only; preserve |
| Windows lab | 02cce5f8fd860877865e1df8ffbc6c44f284b92b | ancestor of beta, no duplicate merge |
| Joint lab | 0bd7b7778431a4b916dd43e77cbfd0c880bfc757 | ancestor of beta |
| Browser input | 88e323ae42152bdab48652877db1ed8b0374c7bc | ancestor of beta |
| Auto voice setup | cd47f7054c875fb279b433951cab2ec8fe445f4b | ancestor of beta |
| Voice branch | 11357c659bb3fbe59c945860fb5d88a85fc0a58f | ancestor of beta |
| Natural default | 615368a43b87c5454f7f464341a6787dcaeeee3c | ancestor via beta history |
| Prior beta checkpoint | 778ee20b7a1336e0af25ca848ffb65a6614094ff | qualified fallback, limited evidence |
| Mac native | 4a70c0b02fa0969a60ecd7400e5f43f237bcd51d | native pilot, separate integration |
| Extensions / BlindBase | 441906e18811c320589a0016503ab18506bfb10a | active specification directories, no dedicated refs in observed branch listing |

Historical integration tips (do not replay merges): 1dddd01d392b8e4b2b39bd884bbfffa8180bc428, abf10ea3a1bfc0fc4dd496aeb531faf2127effd9, 60243d30c3beb5bf160ce454a7c0b0c998cb5401, eefe628a7cab52f88d7b4bed6677d1613e73054b, 2c8a05569e4c2be641728f2b4fa70160d45ed736, 8f619a582511324cd70ca2c07db550b26889d6ff, c9985804d7e680f17d47533302c5f287a7ae2401, 6c872ec5d9dccae0024ac1ee7059210ecf1d9c08, 59ca46ecf4c0425adfd829e2d6510c7b1c1cc307. Restricted research branches not inspected.

## Evidence levels
S = source inspection, R = portable/replay result, N = native functional test, A = independently measured audible/tactile output, H = human task acceptance. A green workflow alone is not proof of every task. Blocked is not pass. Per-capability status is conservative in capabilities.csv.

| Capability | State at candidate | Evidence and remaining gap |
|---|---|---|
| Existing core, AOM, commands, buffer, cursor, app adaptations | implemented on main; historical R | preserve core; per-capability native qualification missing |
| Bounded ingress | implemented unmerged | a7 events.rs EventSink::bounded; host.rs capacity 256; reserves 1/8 for non-mouse; stale scope returns bool conflating disposition; overflow faults; current queue contract not fully typed |
| Watchdog and stop | implemented unmerged, insufficiently verified | a7 watchdog.rs registry (64 weak workers, 100ms supervisor interval); host key deadline 750ms, engine/page 15s; emergency_disable_interception in Windows hook; not a guarantee of hard native-call cancellation or recovery if process/hook hung |
| Document generations | partial unmerged | DocumentEpoch and private QueuedEvent; unscoped events accepted; host checks before/after build; need window/process/focus incarnation, bounded worker count and action guards |
| Keyboard ownership | partial unmerged | Windows hook uses try_lock for callback but blocking consumed-key mutex; native password check local HWND style/class, not complete protected-context truth. Current callback measures duration after return; cannot abort hang. Mac tap_policy pure accepted chord ledger; clear on secure transition. Preserve behavior while removing blocking risks and adding fresh context lease. |
| Speech interruption | partial unmerged | inherited TtsEngine, bounded marks (64) and speech worker; Mac callback identity/queue, 2s request wait; actual audible interruption unqualified |
| Browser address bar | fix unmerged | 88e323ae ancestor a7, needs actual typing/focus-race gate |
| Atomic echo suppression | fix unmerged | a7 focus.rs/page.rs/converter.rs; same-object short-window correlation and focus echo guard plus console output isolation; cause in BlindBase unconfirmed; no generalized string suppression |
| Offline natural voice | implemented unmerged / not fully verified | 11357c65 preflight and exact voice; cd47f705 provisioning; stock PCM N only, founder report of natural output with artifacts, offline/identity/license review outstanding |
| Windows native lab | implemented unmerged | x64/ARM64 packages and native runs, failures/blocked checks below; do not weaken foreground guard |
| Mac AX | partial unmerged | 4a70c0b0 okur-macos events/model/actions, xa11y-macos AX/identity; bounded read-only navigation; no full document/provider equivalence |
| Mac keyboard | pilot unmerged | tap_policy and keyboard.rs, native unit and listen-only evidence; no physical exclusive-input or coexistence certification |
| Mac speech | pilot unmerged | speech_rust.rs opt-in AVFAudio, ObjC default; main-thread-local session, bounded wait, late callbacks fenced; audible/voice enumeration/coexistence open |
| Linux | existing implementation, insufficiently verified | AT-SPI/X11 inherited; no Wayland claim |
| Braille | specified/missing | no established hardware path or portable transport in baseline |
| Extensions | specified/partial existing app rules | prepare-cross-platform-extension-architecture; no marketplace or trusted sandbox claim |
| BlindBase | specified, founder observations | existing synthetic integration proposal; corrected build and isolated comparison needed |
| Optional OCR/remote/graphics/full magnifier | intentionally deferred | see registry reactivation; never count unsupported as pass |

## CI and release evidence
Direct GitHub run-list retrieval: a7 CI 47094914997 success; live accessibility 47094921252 failure. Jobs endpoint retry returned five failures: Performance laboratory (arm64), Live native desktop (arm64, controls), Live browser (arm64, ChromeLandmarks), Live browser (arm64, Chrome), Consolidated coverage and acceptance. Follow-up retrieved exact job steps and filtered failure logs; see source-audit.md. Root cause not independently established. Mac 4a70c0b0 native ARM64 run 47060928512 success (single native job); 47060178600 and 47058117727 success; 47058798389 and 47008719041 historical failures. Branch docs report earlier 76 native tests, four ignored; AX 73/73, 13 controls, secure redaction/caret/selection, listen-only tap, speech stop-to-idle 116ms, not acoustic. Latest Rust speech default remains opt-in.

e4de8165 documents independently reconstructed native acceptance for 778ee20b: 46 passed suites, 2 speech suites blocked, 510 passed checks, 4 blocked, 0 failed/missing; stale artifact duplicate caused aggregate failure. Verified ZIPs on both PE architectures documented there. This is branch-reported evidence, not our rerun. Preserve exact hashes in that commit. a7 branch docs report 35/38 initially; ARM64 foreground interference; no false navigation success. Historical speech-history replay 12,818/13,414 exact steps excluding 392 accepted divergences; spoken/synth input metric distinct. No new builds or parity run in this assignment. Existing corpus and reference tests must remain intact.

Integration sequence: create disposable runtime integration candidate from a7; bring e4 documentation forward (not overwrite subsequent notes); compare actual diffs with Mac and existing spec changes, negotiate shared interface ownership. Merge no runtime changes into this documentation branch. Re-run same-SHA native and strict gates, archive evidence only after acceptance. Rollback to last qualified artifact, not a moving branch name. Never force-merge Mac or beta to make spec validation green.

## Runtime branch overlap
Three changed paths intersect from the common base: Cargo.lock, crates/okur/src/cli.rs, crates/okur/src/run.rs. Resolve lockfile via reproducible dependency resolution (no uncontrolled upgrade), preserve Windows portable console/voice and stop behavior and Mac CLI/run-loop entry points. This narrow path overlap does not establish behavioral compatibility: Mac native code was authored against earlier shared runtime; audit Platform, action and speech adapters against the new signatures and run all native gates. No trial merge attempted in this spec-only assignment.

Follow-up: read-only git ls-remote --heads origin confirmed main, Windows candidate, stabilization, lab, Mac and voice branch tips unchanged at the pinned SHAs. No fetch or branch modification. Latest actual coverage table and job logs recorded in source-audit.md and windows-current-coverage.csv.
