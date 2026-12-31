# everyday-beta-hardening Specification

## Purpose
Defines hardened active browser-document selection, incremental accessibility-tree sync, causal live-region deduplication, nested modal focus restoration, and epoch-bound UIA review caching.

## Requirements

### Requirement: Active Browser-Document Selection Across Tabs, Popups, Frames, and Dynamic Pages
AllAloud MUST select the active, non-protected primary web document in the foreground browser window across tab switches, browser WebUI popups/bubbles, sidebars, DevTools panes, modal dialogs, nested iframes, and reloads. It MUST NEVER acquire unrelated background-tab, cross-window, or password/protected document content.

#### Scenario: Browser popup, sidebar, or nested iframe does not hijack active page selection
- **WHEN** a supported browser (Chrome/WebKit on macOS or Edge/Chromium on Windows) displays a primary web page alongside a WebUI popup bubble, sidebar, secondary window, or nested `<iframe>`
- **THEN** AllAloud selects the active foreground window's outermost non-protected main web document matching focus or largest visible viewport area
- **AND** unrelated browser popups, cross-PID windows, and protected/password surfaces are never acquired as the active document.

### Requirement: Bounded Incremental Accessibility-Tree Updates with Stable Document Identity and Position Preservation
AllAloud MUST track a stable document identity per active window/URL/root, support bounded incremental subtree patching with automatic safe full-rebuild fallback when a target node is missing, ambiguous, or exceeds patch bounds, and preserve the user's virtual browse position across same-document dynamic mutations without re-announcing the entire page from the top.

#### Scenario: Dynamic DOM mutation preserves reading position while tab switch or reload resets cleanly
- **WHEN** a dynamic web page inserts, updates, or removes content inside the active document while the user is reading halfway down the page
- **THEN** AllAloud applies a bounded subtree patch (or safe full-rebuild fallback if out-of-bounds/missing) while restoring the virtual browse cursor to the same surviving element or nearest valid line
- **AND** when the user switches tabs, reloads the page, changes windows, or enters a protected context, AllAloud invalidates stale document state and resets cleanly.

### Requirement: Causal Live-Region Deduplication, Announcement Priorities, and Nested Modal Focus Restoration
AllAloud MUST distinguish repeated polling of an unchanged live region from genuinely distinct causal live-region events so equal text triggered by distinct user actions or causal updates is never silently lost. Assertive live regions MUST interrupt non-critical speech and cancel Say All; polite live regions MUST queue behind active focus speech without cutting it off. Nested modal dialogs MUST maintain a bounded dialog stack that restores focus and browse context step-by-step from inner dialog to outer dialog and back to the originating page trigger.

#### Scenario: Distinct equal-text alerts announce while unchanged polls deduplicate, and nested modals unwind cleanly
- **WHEN** a user triggers two distinct causal live-region updates producing identical text (e.g., `"Saved"`) and periodic DOM refreshes inspect the unchanged region in between
- **THEN** both genuinely distinct causal updates are spoken while unchanged snapshot re-scans are deduplicated
- **AND** assertive alerts interrupt active speech/Say All while polite status updates queue behind active focus speech
- **AND** opening Dialog A then nested Dialog B, closing B, and closing A announces each transition and restores focus/browse position first to Dialog A and then to the original trigger control (or nearest surviving element if removed).

### Requirement: Epoch-Bound Cached Windows UIA Object Review
AllAloud's Windows UIA object-review adapter MUST cache the active reviewed element handle bound to `(app_pid, launch_epoch_ms, foreground_hwnd, runtime_id)` with bounded TTL and single-element cached property reads performed strictly AFTER pre-read `IsPassword` and Win32 `ES_PASSWORD` verification, invalidating stale or disconnected handles immediately and preserving structural ratchets (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`).

#### Scenario: Epoch-bound UIA cache accelerates object review without weakening privacy or staleness rejection
- **WHEN** the user performs consecutive object-review steps in a Windows application and then encounters a password field, disappears an element, or switches windows
- **THEN** cached steps execute substantially faster than uncached full-tree `find_by_runtime_id` lookups with comparable `--release` measurements recorded
- **AND** password/protected controls are refused before reading `Name`, `Value`, or `Description`, and stale/cross-window handles are immediately invalidated and rejected.

### Requirement: Verifiable Closed-Beta Packages, Accessible Onboarding Guide, and Non-Public Invitation Readiness
AllAloud MUST produce reproducible `--release` closed-beta archives from the final accepted commit for macOS Apple Silicon (`AllAloud.app` ZIP preserving permissions) and Windows x64/ARM64 (portable ZIPs), each containing accessible README/onboarding instructions, exact source SHA, `SHA256SUMS`, license notices, and truthful signing/notarization status. Accessible tester onboarding guides (plain text, HTML, Markdown) and English/Hebrew/Russian invitation email drafts MUST be verified for accuracy, reflect actual private download access truthfully without publishing a public release, and preserve all remaining human acceptance gates.

#### Scenario: Closed-beta package extraction, smoke verification, and truthful non-public distribution readiness
- **WHEN** the final `--release` closed-beta archives are extracted and verified on macOS Apple Silicon and Windows 11 ARM64 (plus hosted Windows x64 CI)
- **THEN** `SHA256SUMS` verification, Control Center headless accessibility/voice checks, off-by-default launch, and clean removal succeed
- **AND** signing status (ad-hoc/unsigned), private link hosting requirements, unsupported scenarios, and remaining physical human gates are stated candidly with zero public release publication or unsolicited email sending.
