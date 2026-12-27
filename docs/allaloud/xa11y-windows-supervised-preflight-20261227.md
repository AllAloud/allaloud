# Windows supervised, isolated preflight — 2026-12-27

Source admission: public historical `415ba94475413d12d17c333644590265afd1d63a` (the portable frontend's exact closed-pipe framing, non-replacement rule, read-only startup profile and no-global-flag contract) and common acceptance ledger `dbfad15a1d676dddba7c00a5998261127709cc3e`. This increment adapts the admission/lifecycle contract without admitting the historical large runtime diff, installed reader, voice acquisition or profile persistence. Base stop-path commit: `9ababc84fae358764aaac8299c1e681335b07b17`.

## Invocation boundary

The Windows console now exposes a benign command only. A supervisor launches this executable with redirected stdin, a unique 32-lowercase-hex lease ID, and bounded hold time:

```text
okur.exe supervised-preview-check --await-supervisor --lease-id 0123456789abcdef0123456789abcdef --hold-ms 5000
```

The supervisor sends exactly the ASCII frame `AllAloud-supervised-preview-check-v1 0123456789abcdef0123456789abcdef\n` (one LF, optional one UTF-8 BOM), closes stdin within five seconds, and independently retains its child-process handle. No TTY, prefix, mismatched lease, extra data, unsupported version or hung pipe is accepted. Framing is not authorization, proof of supervision, or an authentication mechanism. Hold is 1–10000 milliseconds; upon verified native admission, the command emits only content-free readiness and retirement receipts.

Admission checks current nonzero session and matching token session, known non-service user identity, exactly medium integrity with no elevation/UIAccess, WinSta0/Default thread and active input desktop. Unknown facts refuse, not default. Take the existing ordinary desktop mutex without any request to stop or replace an incumbent. Recheck admission with the lock held; only then create an independent secured stop event for this explicit lease. The resources retire in stop-event then lock order, including rollback when admission or stop setup fails. Do not use the ordinary reader's control pipe. A separate command targets the exact preview lease only:

```text
okur.exe stop-preview --lease-id 0123456789abcdef0123456789abcdef
```

The stop helper checks its own local token and Default thread desktop, but may signal the original lease after active input switches away. There is no fallback to an ordinary reader, another preview ID or a PID obtained from a reply.

This command deliberately never constructs the ordinary `System`, live runtime, screen-reader flag guard, hook, event capture, speech synthesizer, start options, logging or disk settings. It creates a compiled in-memory silent profile with typing echo, automatic page reading, visual tracking and exit confirmation disabled and no scoped layers. It accepts no profile or log path. Therefore even forced self-exit cannot strand an SPI flag set by this entry point. No existing profile, incumbent, sign-in configuration or ordinary reader state is modified. This is a **no-activation preflight**, not a user-ready screen reader.

## Qualification

- Pure policy tests compile/run on the Linux server using `rustc --edition=2021 --test crates/okur/src/preview_policy.rs -o <temporary-binary>`; strict native Windows GNU cross-Clippy checks the Windows adapter and CLI tests.
- Native hermetic tests after merging: `cargo test --locked -p okur preview_policy::tests`, `cargo test --locked -p okur preview::tests`, and `cargo test --locked -p okur supervised_preview_requires_explicit_opt_in_and_has_no_profile_options`.
- Native benign owner-supervised qualification, once a candidate executable is built and its SHA-256 independently verified, is prepared in `.agents/scripts/verify-supervised-preview.ps1` (PowerShell 7). Run only on the authorized ordinary Windows test desktop. It tests wrong frame refusal, duplicate ownership, wrong lease refusal, targeted stop, automatic deadline, and observed SPI_GETSCREENREADER equality before/after using read-only API calls. It can stop or clean up only its own uniquely identified preview and child process. No script execution or syntax validation on aiserver (PowerShell unavailable); actual Windows execution remains a separate gate.

Do not count these results as a sealed portable package, the historical typed ordinary-reader activation, speech, native accessibility content, input restoration, protected-field acquisition or real-user beta acceptance. Tasks 3.1–3.3 remain open. The next actual preview must use the same isolated lifecycle (no SPI flag read/write, no persistence, independently stoppable) and a qualified native reader host with explicit target admission and proven protected-content policy. No normal reader command is promoted or loosened by this preflight.
