# everyday-beta-navigation Specification

## Purpose
Defines everyday screen-reader object review, browser Browse/Forms navigation, live regions, event-driven runtime loops, and accessible Control Center command discovery on macOS and Windows.

## Requirements

### Requirement: Reliable Fail-Open Keyboard Interaction and Event-Driven Focus Announcements
AllAloud MUST announce focus, window title, role, name, state, value, selection, menus, and text-editor navigation (character, word, line, paragraph, selection, deletion, typing echo) reliably without stealing ordinary keystrokes (`Tab`, `Shift+Tab`, arrows in native controls/menus/editors, typing, `Enter`, `Escape`, OS/app shortcuts). Bare `Control` MUST immediately cancel active speech and Say All while passing through untouched. Both macOS and Windows runtime loops MUST wake on native accessibility and keyboard events rather than unconditionally polling native accessibility trees at 50 Hz while idle.

#### Scenario: Ordinary typing, editor navigation, and Control interrupt work reliably without stalling or key theft
- **WHEN** an active AllAloud session runs while the user types, edits, and navigates characters, words, lines, paragraphs, and selections in a native text editor or navigates OS/application menus
- **THEN** all ordinary typing and navigation keys pass through to the application without blocking or stealing input
- **AND** typing echo speaks ordinary characters/words for every printable key (never on password/Secure Input surfaces) and editing movements announce characters, words, lines, paragraphs, selections, and deletions
- **AND** pressing `Control` immediately stops both active speech and any running Say All without blocking `Control` shortcuts.

### Requirement: Shared Platform-Independent Object and Review Cursor Navigation
AllAloud MUST provide a shared platform-independent object review cursor cleanly separated from system focus, backed by thin bounded pre-read-private native adapters for macOS AX and Windows UIA. Users MUST be able to navigate parent, first child, previous/next sibling, previous/next object, announce the reviewed object's name, role, state, value, and set position, sync review back to system focus, and deliberately activate a non-protected reviewed object via semantic native actions without scanning the entire accessibility tree on each keypress.

#### Scenario: Reviewing objects independently of focus, activating semantically, and recovering from disappearing or protected nodes
- **WHEN** the user moves the review cursor to parent, child, sibling, or next/previous objects in an ordinary application window
- **THEN** AllAloud announces each object's accessible name, role, state, and value without moving system keyboard focus
- **AND** activating a reviewed button/control invokes the platform's semantic default action (`AXPress` / UIA default action)
- **AND** encountering a protected control refuses content reads and activation, and encountering a disappeared element or window switch clears the stale review handle cleanly and announces recovery.

### Requirement: Native Accessibility Browser Support for Safari, Chromium, and Edge
AllAloud MUST support practical web browsing through the native accessibility layer (macOS AX for Safari and Chromium; Windows UIA for Edge/Chromium) without relying on a DOM browser extension. Live sessions MUST load bounded, password-redacted web document trees, support Browse-mode structural navigation (headings, links, buttons, lists, tables, form controls, edits, landmarks, paragraphs, Say All), distinguish Browse mode from Forms mode without stealing ordinary form input, deduplicate and prioritize ARIA live-region announcements (assertive interrupting, polite queuing), handle modal dialog entry/exit and focus restoration, and recover cleanly from page changes and dynamic element removal.

#### Scenario: Navigating a deterministic web fixture with forms, tables, live regions, dialogs, and password canaries
- **WHEN** an active AllAloud session runs on an owned HTML fixture in Safari, Chromium, or Edge
- **THEN** Browse mode navigates headings, links, landmarks, buttons, lists, tables, and form fields with accurate announcements and supports continuous Say All
- **AND** entering a text input switches to Forms mode so typing passes through without interception, and pressing `Escape` returns to Browse mode
- **AND** password inputs never expose secrets in tree snapshots, announcements, or logs
- **AND** polite and assertive live regions announce deduplicated updates with appropriate priority, and opening/closing an accessible modal dialog announces dialog context and restores focus cleanly.

### Requirement: Accessible Native Control Center Workflow, In-App Command Reference, and Release Qualification
Both native macOS (AppKit) and Windows (Win32 `#32770`) Control Centers MUST present a streamlined, keyboard-only, high-contrast, scalable workflow (open AllAloud Off by default, check permissions/voices, test voice, view accessible in-app command reference, start session, adjust settings live, stop or emergency-stop safely) with zero off-screen or unlabeled interactive controls. Native verification MUST execute on owned synthetic macOS and Windows 11 ARM fixtures and browsers, capture before/after `--release` responsiveness and native call-count measurements, preserve unmodified crates.io `xa11y* = 0.17.2` and structural ratchets, and produce verifiable `--release` private-beta archives without merging `main` or publishing public releases.

#### Scenario: Keyboard-only Control Center layout and verified native qualification
- **WHEN** the macOS or Windows Control Center is audited for accessibility and geometry
- **THEN** every interactive control has a non-empty accessible label, positive on-screen layout bounds with no clipped or negative-coordinate buttons, predictable tab order, and an accessible Command Reference
- **AND** automated native macOS and Windows 11 ARM fixture and browser tests verify focus, menus, text editing, object review, web browsing, live regions, password silence, emergency stop, and measurable event-driven idle overhead reduction.
