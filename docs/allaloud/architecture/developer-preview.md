# Developer Preview — D0 capability and delivery contract (2026-12-06)

This is a narrow, founder-testable portable preview, not a daily-reader replacement.
Windows x64 and ARM64 are separate gates; macOS and Linux are independent.
Existing comprehensive OpenSpec requirements, reference oracles and product gates
remain unchanged. This subset defines the practical preview, not a waiver of
safety or an authorization to activate typed interception or ship.

## Scope and acceptance

Each required row in developer-preview-acceptance.csv needs evidence for the
exact candidate revision, architecture, OS/app/provider version and configuration.
PASS requires the stated independent observable effect; distinguish replay,
provider observations, actual speech and manual tasks. Record FAIL, BLOCKED,
NOT RUN and DEFERRED without counting them as success. No cross-platform
inheritance of live results. No release on the basis of build-only evidence.

Prefer already functioning inherited focus, navigation, editable-text,
document, speech and settings paths where their actual owner and safe recovery
are demonstrated. Do not enable two owners for the same keyboard, native
provider or speech route. A new path is opt-in qualification only until D0
accepts the exact adoption and the founder authorizes activation. Unsupported
requests must refuse or remain bounded without swallowing ordinary typing,
fabricating completion, leaking protected text or blocking independent stop.

Ordinary closed lines/paragraphs and practical browser content take priority.
Arbitrary oversized indivisible lexical runs, exhaustive rich nesting,
unqualified providers, Wayland interception, Braille and extensions are
explicitly deferred. Their safe refusal/stop tests remain required. Secure
desktop/elevated UI is not in unsigned portable scope. Do not imply that
arbitrary document recovery or staged nonresident speech is delivered.

## Windows founder package

Use the existing baseline-build workflow on the exact review ref; native
PE machine checks, locked build, source/compiled-input fingerprint, archive
SHA256, internal checksums, existing package smoke and actual lab results
must be retained. No public release or main merge. Until all preview gates
pass, artifacts are engineering-only, not founder-ready.

Use Windows 11 with a native Windows folder, choose ARM64 on Apple Silicon
or x64 on Intel/AMD. Extract the entire verified archive, keep both executables
together. Keep the established reader available and use START-SAFE.cmd for the
first session; this avoids external voice provisioning/probe. No simultaneous
active readers during the initial controlled session. Know the independent
STOP-ALLALOUD.cmd and Ctrl+C console stop before starting. If orderly stop
fails, use the established reader/Windows Task Manager to end the known
AllAloud process in the isolated VM; verify ordinary typing and the established
reader, restart the VM if necessary. Do not proceed if access cannot be
recovered independently. No privilege elevation, disabled security tools or
automatic third-party adapter installation required by this preview.

Voice setup is optional and separately consented/tested; an installed-provider
label or a sample callback does not prove audible or offline behavior.
Use ordinary system speech if an optional voice is unavailable. Keep distinct
settings directories; back up the preview settings before changes and retain
the last known good extracted archive. To roll back, stop the exact current
reader, restore backed-up preview settings if changed, run the previously
verified package; uninstalling third-party components is not implicit.
No private application files, logs, credentials or screen content in public CI.

Manual founder session is still required for acoustic output, practical
BlindBase, ordinary editing/navigation, settings, coexistence and recovery.
The founder explicitly authorizes coordinated native testing by the assigned
platform and qualification agents on the founder's Apple Silicon Mac and
Windows ARM64 Parallels guest via Remote Desktop Commander. D0 coordinates
exclusive test slots and acceptance; agents may execute their assigned tests
directly after safety and artifact preflight. Testing permission does not
authorize local development/build, installations, elevation, configuration
changes or interference with incumbent accessibility tools. Physical Mac and
Linux candidates require their own native lifecycle, permission, audio and
workflow evidence before separate package delivery.

## Coordination and approval

D0 owns review/merge, exact pins, common reference qualification and release
acceptance. The active five-role delivery team is defined in
developer-preview-delivery-team.md: W1-WINDOWS owns native Windows, W1-MAC
owns native macOS/Linux, W2 owns all shared runtime/product semantics and
configuration, W5 owns independent qualification and application fixtures.
Historical standalone lanes hand off and pause; all technical gates remain.
Compatible isolated work may begin without repeat approval. Breaking shared
changes, production adoption and activation require exact approval.
No public release, main merge or production activation without founder approval.


## Subsequent Israeli closed-alpha gate (founder decision 2026-12-13)
This narrow engineering Developer Preview contract remains unchanged.
Before inviting the Israeli multilingual closed-alpha cohort, D0 must
additionally accept ML-01..09 in
[establish-seamless-multilingual-speech](../../../openspec/changes/establish-seamless-multilingual-speech/acceptance.md).
The new gate requires actual offline speech and independently observed
Hebrew/English/Russian mixed-language tasks and recovery per offered
Windows architecture. Research may proceed now; implementation follows
accepted selected settings persistence/restart. Do not infer native or
user acceptance from portable tests, or defer existing safety gates.
The founder's later instruction prohibits development on the Mac and
requires separately explicit permission before any new Mac/VM access.
