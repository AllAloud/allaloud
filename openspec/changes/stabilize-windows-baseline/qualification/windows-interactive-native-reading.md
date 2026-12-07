# Windows interactive native speech qualification (operator-only)

**Not production installation.** This is the existing feature-gated native executable, not the normal reader or a replacement output queue. Run only on authorized, non-founder Windows test hosts. The hosted x64 and ARM64 runners have independently established zero active render endpoints; do not repeat the hosted endpoint matrix, install a virtual device, change the default audio route, provision infrastructure, or use the founder's Mac.

## Prerequisites (both architectures independently)

- Native Windows x64 and ARM64 interactive test sessions (not session 0; not an emulated PowerShell process). Standard user, private disposable synthetic fixture, supported installed Chromium and installed SAPI5 voice, already active supported default console render device. Confirm the approved session remains in the foreground and no unrelated applications or protected data are in use.
- Operator authorization for actual synthetic audio and the cooperative stop experiment. Have an independent listener or authorized independent acoustic measurement method; a SAPI event, PCM file, speech log, or native process exit is not acoustic evidence.
- Exact reviewed platform candidate and exact common reference; clean checkout, existing pinned native Rust toolchain, build dependencies and adequate dedicated Windows scratch space. The script installs nothing. No credentials or real user content in the evidence.
- Use a fresh external evidence directory per architecture and run. Preserve previous failure artifacts. Never register a self-hosted runner or change device configuration as part of this script.

## Execute

From the root of the **reviewed** checkout in native PowerShell 7:

```powershell
& .\openspec\changes\stabilize-windows-baseline\qualification\run-interactive-native-reading.ps1 `
  -ExpectedCommit '<exact approved 40-character platform SHA>' `
  -Architecture x64 `
  -EvidenceDirectory 'D:\qualification\windows-x64-unique-run' `
  -AuthorizedInteractiveQualification
```

Use `-Architecture arm64` on the separate native ARM64 host. The operator supplies an approved evidence directory outside the source checkout, which must not already exist. The script checks source and compiler identity, builds the existing explicit executable with locked dependencies, runs source/layer/structure gates, executes normal reading and then active interruption on the same explicit route. It stops at a failure, retains stdout/stderr and manifests, and never treats a forced process kill as a successful stop. Do not retry a failed command just to get a pass.

## Evidence and acceptance

Inspect the exact source and run manifests, executable and Cargo.lock hashes, compiler/architecture, exact original SAPI stream identifiers and START/END events, verified selected route and output accounting. Normal completion must show original C1 command completion, original native acquisition and refetch, exact monotonically advancing terminal anchors, verified End, actual native drain, and no remaining document, ingress or native backing charges. Interruption must follow actual original START and an independently active original stream (not a late stop), native purge/terminal evidence and exact zero remaining resources. Keep 10-second startup and 2-second stop requirements; the outer 90-second process guard is not a substitute. If the endpoint inventory reports zero, classify as infrastructure blocked; if a valid route exists but an event or native effect fails, classify as actual execution failure. Do not waive either gate.

An independent acoustic witness must separately record, for each synthetic run, audible expected speech, interruption of that actual speech, absence of speech from the retired session and any unexpected speech. Record method, test case, UTC and witness identity via approved private evidence handling; no recording of user data. The script deliberately leaves acoustic, physical input, coexistence and rollback untested. Controlled modeled input is not a physical-key proof. Native protocol pass alone does not authorize Developer Preview, founder use or release.

Historical failures: cc8e753e / 47711067192, 122d6cce / 47710315211 (both architectures: zero active render devices, default endpoint 0x80070490, original SAPI output 0x8004503A); f22616a8 / 47701014309 (PCM produced, genuine START/END absent). Preserve those records. D0/W2/W5 review exact evidence before any acceptance.
