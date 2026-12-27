# macOS convergence, fixture preparation — 2026-12-27

**Status: portable policy PASS; native Apple SDK compile and fixture behavior pending hosted/physical tests.** This is a fixture-only development checkpoint, not a daily-use reader or permission to activate a global hook. Do not change VoiceOver settings or request Screen Recording.

## Admission and remaining gaps

Base 439e638e14ed94f65da865470a520dff13f28e3c. Public historical macOS port df2e6f5b83a7e90f4fb64c40fffe46d7d819a6c5 supplied only the reviewed pure, Apache-2.0 application modules commands.rs, tap_policy.rs, text.rs, model.rs, window.rs, and speech_queue.rs. Those modules consume the shared engine's types and existing registry xa11y-core; none exposes native handles or activates OS services. The existing shared model announcements and UTF-16/code point conversion are retained. Password metadata from registry and explicit caller policy are both respected; protected/mislabeled names are omitted defensively on the conversion boundary. Native privacy must precede acquisition.

The former private ReaderSession, ReaderAnchor, ReaderTextError, application identity helper, and other native reader-only extensions do not exist in registry xa11y-macos 0.17.1. The historical typed focus adapter also imports the not-yet-admitted semantic_contract/command-admission shared runtime. No private local branch or source was imported. Do not restore the historical modified xa11y crate or blindly port the large legacy native reader. No new dependencies or registry version changes aside from declaring the existing pinned registry packages in the new platform crate.

native.m/native.rs implement a new, isolated application-native, one-observation text fixture seam using public Apple APIs; registry permission instructions are reused directly. It only accepts the explicitly given foreground org.allaloud.validation app PID and positive birth date, revalidates window/focus/native ownership and exact synthetic AXTextArea identifier, checks Accessibility and secure input, bounds UTF-16 text length to 16,384, refuses malformed ranges, and checks count/selection and the exact known fixture window title before and after the read. AXStringForRange is requested only after the structural/privacy gate; there is no AXValue fallback. The 150 ms per-message native timeout and 2 s stage deadline bound the intent; an OS call might overrun its timeout. This is not a transactional text-revision mechanism (a same-length edit can evade count/selection equality); the fixture is read-only. It neither enumerates arbitrary apps nor logs any raw content. The native lab never installs an input hook or prompts for permission; only the separately invoked synthetic speech commands can play fixed audio. All native tests in ordinary CI exercise invalid PID only, with no OS probe.

Native ordinary app acquisition, event identity and subscriptions, generation and secure input policy re-admission, AX navigation/actions, production keyboard and speech integration, protected-field and permission-revocation behavior, independent stop/retirement, ordinary TextEdit and browser correctness, native audio, and actual latency remain open. The ported queue/pairing modules are tested policy, not evidence that the native endpoints are wired. Do not mark any full OpenSpec task complete.

## Repeatable noninteractive qualification

Linux x86_64 aiserver, Rust 1.99.0, target cache isolated under /tmp:

- cargo test --offline --locked -p okur-macos: 24 passed, zero failed/ignored (includes synthetic shared engine caret and command replay).
- cargo clippy --offline --locked -p okur-macos --all-targets --all-features -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice: pass.
- cargo fmt --all --check, git diff --check, bash -n tests/macos/build-fixture.sh: pass.
- Hosted macOS must run the same locked package tests/Clippy (includes compilation of native Objective-C and registry native code), and build-only bash tests/macos/build-fixture.sh "$RUNNER_TEMP/AllAloudValidation.app". This verifies native linking and the synthetic AppKit app without starting it. The native check includes one additional invalid PID test. Linux execution is not native compile evidence.

## Authorized physical fixture run

Do not perform this before the owner returns and explicitly authorizes it. Keep VoiceOver available. The test is isolated and installs no global tap, no extra services.

1. On Apple Silicon, build the exact qualified code with cargo build --locked -p okur-macos --bin macos-lab, and bash tests/macos/build-fixture.sh. Start with target/debug/macos-lab --preflight. Exit 77 means Accessibility denied or secure input active; grant only Accessibility to the intended executable manually if authorized. This command merely observes current permission; no prompt.
2. Launch dist/AllAloudValidation.app explicitly. Use its own PID (for example, pgrep -x AllAloudValidation; refuse ambiguity). The ordinary text area is read-only, contains known synthetic Unicode and starts at scalar caret 6. From Terminal run sleep 5; target/debug/macos-lab --fixture-text PID 6 and switch to the fixture before the command fires. Expected: only expected_text:true and expected_caret:true, exit 0. Move caret within the synthetic area, choose the exact expected Unicode scalar offset and repeat. No raw text is printed.
3. Focus the synthetic secure field before a delayed --fixture-protected PID run. Expected: Protected rejection, exit 0. For --fixture-background PID, keep another app foreground; expected: WrongTarget rejection, exit 0. Permission denied is separately classified, not a successful protected-field test. Quit the fixture normally and verify no lab process remains. Never type a real password into this test app.
4. Report native OS/build, command outcomes, exact permission settings, and any departures; do not mark ordinary Mac reader or actual speech accepted from this fixture.

## Integrated synthetic fixture reading and native speech

The separate command --fixture-speak PID now runs a narrow real AX-to-shared-engine-to-AVSpeech vertical slice. It requires the positively identified foreground fixture, its native window title witness, the exact immutable known text, a collapsed scalar caret at 6, and a successful safe native text observation. It reconstructs the shared FocusEvent without unadmitted metadata, then issues the actual shared engine Focus, Title, Character, Word, and Line commands through the admitted Mac command mapper. It refuses missing/mismatched command output rather than replacing it with canned speech. The exact logical expected outputs are:

- Synthetic text document edit Alpha beta. Type in text.
- Title is AllAloud synthetic validation
- b
- beta.
- Alpha beta.

The synthetic label comes from the verified fixture identifier, not a generic provider content read. The native title is independently witnessed, but only equality to the known value leaves native code. Engine role-control markers U+001D/U+001E are removed before synthesis, as in the historical speech adapter. No UI contents or logical utterances are printed. The Rust fixture plan is bounded; the native bridge independently checks all five generated outputs against these known fixture-only strings before any audio, then starts each real AVSpeech utterance in order and requires an identity-matched native start and finish callback. One-shot process lifecycle and stop/idle are the same bounded main-thread pattern as the speech smoke. Each step has an eight-second deadline, total processing at most 40 seconds plus two-second idle teardown polling, subject to the native OS-call limitation.

On Apple Silicon with owner authorization and VoiceOver available, begin with the separate fixture-text and speech-smoke checks. Return the fixture caret to 6, then from Terminal run sleep 5; target/debug/macos-lab --fixture-speak PID and switch to the fixture. Expected: engine_plan:true, started:5, finished:5, native_idle:1, passed:true, audible_verified:false and a content-free longest callback onset metric. Listen for the five correct engine-produced utterances; normal Ctrl+C or external termination of the specific lab process is independent of this one-shot speech path. Record actual audible verification separately. CI never invokes this audio command; it only compiles it and runs hermetic engine-plan and receipt assertions. This is not ordinary TextEdit integration or proof of a persistent reader.

## Optional isolated native speech exercise

An additional one-shot AVSpeechSynthesizer control check is compiled with the same macOS target. Run only after the owner is present and authorizes audible fixed synthetic speech: target/debug/macos-lab --speech-smoke. It owns speech on the process main thread, confirms the first native start callback, explicitly cancels the deliberately long first utterance, separately observes the cancellation callback/idle state, then waits for the short recovery utterance's start and finish callbacks. It always attempts native stop and delegate retirement on normal and exceptional paths. Deadlines are four seconds for initial start, three for cancellation, two for idle before recovery, eight for recovery, and two for teardown; they cannot preempt a synchronously blocked OS method. No dispatch to a worker, no input hook, no desktop query, no file/profile state, no permission prompt. Abort with Terminal Ctrl+C or terminate this specific lab process externally; VoiceOver is independent.

Expected result: passed:true, observations:31, fixed native callback onset milliseconds, and audible_verified:false. The receipt mask unit test rejects any missing/unknown observation. A native callback is not actual audible onset. Report what the owner heard separately; system voice selection, integrated queue delivery, pause/resume, and ordinary-reader session retirement are still open. No synthetic speech command is run in hosted CI or ordinary tests. The native SDK/physical completion remains pending.

The current sample is a deliberately narrow prerequisite for a subsequent supervised ordinary-reader slice. It does not replace the macOS closed-beta checklist.
