## ADDED Requirements

### Requirement: Native session and recovery qualification
The reader SHALL qualify permission readiness, independent bypass, OS session changes and reader handover on each supported platform before claiming active native interception.

#### Scenario: Mac permission and coexistence
- **WHEN** on physical supported macOS hardware with VoiceOver available, deny AX permission, start AllAloud, restore permission, explicitly enable takeover, simulate blocked AX or main-thread speech, invoke independent stop and return to VoiceOver
- **THEN** denied startup never takes keys, ordinary input passes within emergency budget after stop, no automatic VoiceOver disable, no stale native output after restart, and unsupported protected surfaces are clearly identified.

#### Scenario: Windows native architecture gate
- **WHEN** on Windows x64 and ARM64 execute a checksummed exact-SHA package, perform native focus/edit/menu tasks, then stall provider and invoke external emergency stop
- **THEN** package PE architecture matches, actual edit result correct, no lost ordinary keys, emergency stop independent of engine, and incumbent reader remains usable; foreground interference is blocked not pass.

### Requirement: Native provider acquisition and identity qualification
The native adapter SHALL expose supported provider facts, owner-confined identities, explicit partial results and verified action effects.

#### Scenario: Mac AX provider distinction
- **WHEN** TextEdit, Finder, Safari and an Electron fixture each expose supported or missing AX attributes, a label arrives after focus and an old process token is reused
- **THEN** supported labels update correct object once, missing attributes do not fabricate false, retired identity cannot target new process, no general app support claimed without task tests.

### Requirement: Actual output and transport qualification
The reader SHALL distinguish native callbacks and frame acknowledgments from independently measured audible or tactile delivery.

#### Scenario: Mac audio and Braille gate
- **WHEN** compare default and opt-in native speech on real hardware using the same text/voice/rate, interrupt while queued, change audio route, and if claiming Braille attach a supported display and manually hand it back to the incumbent reader
- **THEN** capture actual audio onset/cessation separately from callbacks, stale marks rejected, explicit fallback or safe bypass, and physical tactile routing/ownership verified for a Braille claim; absent hardware or audio evidence remains blocked.

### Requirement: Reproducible performance and evidence
The reader SHALL record exact workload, hardware, versions, tail latency, faults, misses, duplicate outputs and resource usage without private content.

#### Scenario: Native storm and long run
- **WHEN** execute 10,000 synthetic events and an eight-hour representative soak with focus and document transitions on each claimed architecture
- **THEN** report p50/p95/p99/max, queue count and bytes, CPU/RSS, misses, duplicates, recovery, and compare against agreed ceilings; no silent critical loss or unrecoverable input failure.
