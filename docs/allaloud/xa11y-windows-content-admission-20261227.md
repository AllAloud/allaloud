# Windows UIA value acquisition checkpoint

Review of the native migration uncovered inherited paths that acquired UIA values
or TextPattern text before checking whether the element was protected. In
particular, the metadata cache included raw Value and RangeValue, and an error or
missing password property was previously interpreted as false in parts of the
window viewer.

- The local UIA bridge now admits a text acquisition only on an explicit
  Boolean false from GetCurrentPropertyValueEx(IsPassword, ignore-default=true).
  It rejects unsupported, invalid, true and coercible non-Boolean variants.
  Known native edit handles additionally require a successful class/style check
  without ES_PASSWORD; Win32 fallback requires the matching focused handle.
- The focus, visible text, viewer and Value/RangeValue snapshot paths use this
  admission before asking for raw content. Cached tree requests now carry
  pattern-availability metadata instead of raw values, and value-bearing nodes
  are revalidated on their live handles. Protected nodes do not yield child
  value reads. Direct Word cell/heading/paragraph/link content paths also check
  admission; advanced Office workflows are outside the initial beta matrix.
- Unit checks cover strict VARIANT admission and the absence of raw values from
  metadata property arrays. Both structural IUIAutomation line ratchets remain
  exactly 250 (outside bridge) and 24 (bridge).

Local Windows GNU strict Clippy and formatting passed on the main checkpoint
during development; the final commit requires exact hosted x64/ARM64 execution
of all tests. No actual desktop, password field, or user content was accessed.
The new metadata/value split adds native calls and may change providers'
availability behavior. This is a safety-first change, not a performance claim:
real synthetic password/edit, document/selection and comparative latency tests
remain required. Bulk metadata (including accessible labels), provider-supplied
role integrity, native races between checks and reads, document publication and
bounded/cancellable provider work still require native qualification. Never
claim hardened behavior for malicious providers or permission changes solely
from this unit test; keep the protected-content and full native gates open.

Reference: Microsoft UI Automation
[GetCurrentPropertyValueEx](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-getcurrentpropertyvalueex).

## Bounded bulk conversion follow-up

The two-phase cache/value conversion must not turn a large or hung document
into an indefinite stream of additional native calls. The candidate now
admits at most 50,000 converted nodes, depth 256, and 2 s quick / 10 s
normal and selected-element conversion work. Limit exhaustion, malformed
child counts and actual cached-child/element lookup errors refuse the entire
document, not a partially populated root. A successful null child collection
is distinct from a cached-child call failure (the pinned windows-core binding
maps the former to an empty Error carrying S_OK); see Microsoft's
[GetCachedChildren contract](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-getcachedchildren).
The normal client now requests bounded connection/transaction timeouts
as the quick client already does. These are application conversion limits
and requested per-call OS timeouts, not a guarantee of preemption or bounded
memory inside the provider's initial BuildUpdatedCache. The pure budget
regression exercises count, depth and deadline rejection; exact Windows GNU
strict Clippy of both the app and driver (including tests) passed.
Native document publication, completion, provider errors and tail latency
still need fixture measurement. Do not interpret this as closing issue #3.

## Content-free normal diagnostics

The inherited runtime debug path logged the raw key and its text even on ordinary
typing. It also logged speech strings, dialog text, notification payloads and
page titles. These diagnostic fields have been removed or replaced by counts
and timing, without changing the engine's speech or key decisions. Explicit
local console speech and deliberate diagnostic recording are separate outputs,
not permitted proof of a privacy-safe general live capture. The UIA notification
callback now rejects over-16,384-unit/empty payloads and unadmitted background
sources before allocating a Rust text string; logs only counts. Equal-text
live identity, causal deduplication (#2), native notification privacy and
overflow policy are not closed by this change. Exact integrated Windows GNU
strict Clippy passed for app and driver; native and portable replay CI required.

## Independent review remediation

The first integrated native hosted run
[52174608885](https://github.com/AllAloud/allaloud/actions/runs/52174608885)
on 9eccb5e7 passed all five jobs (Windows x64/ARM64 test execution and full
link, Apple Silicon SDK/fixture link, Linux portable replay and strict
integrity). That earlier commit did not include the later supervisor
preflight, bulk limits, log hardening or integrated Mac speech fixture.

An independent read-only review of the later integration found conservative
admission still inconsistent for sensitive-root traversal, native focused
edit HWNDs, legacy WM_GETTEXT and multiline diagnostic fields. The subsequent
remediation:
- Separates accessible static labels from potentially sensitive editable,
  document, combo, value and text-pattern roots. Cached explicit protection
  always denies content; unknown sensitive roots require live admission.
  Denied document roots are errors, not completed empty documents. Cached
  accessible labels remain metadata under the ordinary provider contract.
- Uses exact focused HWND class/style as an additional check; rejects
  ambiguous class names, repeatedly rechecks focused element/handle at the
  native edit and UIA text acquisition/publication boundaries, and limits
  visible text ranges and units. Legacy raw WM_GETTEXT is label/title only;
  an editable combo with no selected index no longer guesses from unadmitted
  raw text.
- Uses the cached RuntimeId variant in bulk trees rather than another live
  GetRuntimeId call per node; validates type and bounds and borrows its
  SAFEARRAY without freeing the VARIANT-owned memory. Timeout configuration
  failure refuses the provider instead of being silently ignored. Adds
  time checks before value stages.
- Removes additional typed echo, focus/name/title, dictionary event and
  settings-value diagnostic payloads. Does not claim a comprehensive
  information-flow proof or remove explicitly requested local speech output.
- Adds tests for strict password tri-state, sensitive vs static traversal,
  cached RuntimeId ownership, metadata content exclusions and conversion
  budget. Strict Windows GNU cross-target Clippy (app/driver including
  tests) passed on the remediation before the combined hosted run.

Native qualification still must establish provider behavior, privacy of
metadata/name/description for protected subtrees (UIA labels are not
authenticated), stale/permission races, ordinary keyboard/speech behavior
and performance. The initial bulk metadata allocation is not bounded by the
conversion counter; synchronous OS operations cannot be forcibly preempted
by the deadline. Unknown sensitive controls and unadmitted non-label Win32
fallbacks may lose legacy functionality: do not silently loosen admission to
recover it, and do not declare feature parity until real tests show it.
No device was activated or private content inspected for this work.

## Shared protected-input and legacy MSAA follow-up

Native text admission alone was insufficient: a protected field could still
have its ordinary key events interpreted as typing echo in the shared engine.
A live `content_denied` flag now distinguishes denied/unknown content from
an actual password role in UIA snapshots, MSAA events, and focus events;
the optional field is omitted when false, preserving historical trace data.
Legacy MSAA reads state before `get_accValue` and rejects missing, malformed,
protected or native-style-denied state. NetUI ancestor value/description
queries follow the same admission. No raw values are inferred from denied
inputs. The engine sanitizes denied/protected focus events, clears retained
field text, pending edit and held-key replay state, suppresses character/word
echo and text feedback, and passes ordinary keys through instead of queuing
or interpreting them while this focus is active. Synthetic regressions verify
protected and unknown-denied typing, stale text and recovery, and the mapping
of denied input to a label without its value. Recorded corpora and their
expected outputs have not been rewritten.

This is an engine-side fail-safe, not proof that Windows native input hooks
can never observe raw keys during a delayed focus transition. Actual scoped
native admission before keystroke collection, causal generation protection,
native protected-provider fixtures and non-sensitive application behavior
remain release gates. No malicious provider guarantees or ordinary reader
activation are inferred.

Exact integrated local check: strict Windows GNU target Clippy of app,
driver/model/lab, including all target tests, passed; both new portable
protected-input and denied-focus mapping regressions executed and passed
(2/2). The structural UIA line count fell to 249 outside the bridge and
remains 24 inside it, so the monotonic gate is lowered rather than waived.

## Protected Auto Forms navigation regression and correction

Hosted candidate e364afdb (run 52177757566) preserved the new privacy
regressions but the broad fail-open branch trapped the virtual cursor at
the signup fixture's password control. Both Ia2 and AT-SPI corpus gates
reported 280-web-forms-arrows-auto-forms/s12–s20. The initial targeted
correction recovered those steps but exposed 282-web-forms-arrows-auto-forms-up/s26–s28:
the OS focus still identified the password after the virtual cursor
moved to an ordinary field. These are navigation regressions, not evidence
that secret entry should be permitted to reach the speech queue.

The correction separates ordinary protected typing (still fail open, no
echo or retained text) from explicit Up/Down virtual navigation. In Auto Forms
Mode a known single-line password field can be left vertically without
querying its text/caret or issuing a native caret move. Predicted protected
focus redacts even a stale captured value. The virtual cursor may continue
through ordinary controls using only the captured page's predicted caret;
until actual focus admission changes, native input stays protected. Unknown
or multiline protected field input does not gain an invented boundary.
Neither corpus evidence nor parity baseline was modified; the new targeted
test asserts the original 13 matched steps on both APIs and the engine
regression tests maintain no-echo/retention guarantees and check that a
protected field's native caret is not moved.

Local correction verified December 28: targeted protected navigation corpus
assertions PASS (13 steps × 2 APIs); full Ia2 and AT-SPI baseline parity
tests PASS (2/2); both protected-input tests PASS (2/2); strict Clippy on
core/corpus all targets/features PASS. No baseline or captured fixture
changes. Hosted same-commit qualification remains required.
