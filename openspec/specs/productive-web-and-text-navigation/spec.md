# productive-web-and-text-navigation Specification

## Purpose
Defines shared Elements List, Unicode/RTL Virtual Find in Page, real semantic table navigation, EN/HE/RU runtime localization, and strict focus/text-context race protection across macOS and Windows.

## Requirements

### Requirement: Live Accessible Elements List
The system SHALL provide a shared, keyboard-first native accessible Elements List dialog/panel on both macOS (AppKit) and Windows (Win32 `#32770`) wired through the live keyboard and accessibility runtime loops.

#### Scenario: Filtering and jumping without accidental activation
- **WHEN** the user invokes Elements List (`Ctrl+Shift+Cmd+E` on macOS, `Insert/CapsLock+F7` on Windows, or category shortcuts `F6`/`F5`) while browsing a non-protected web document
- **THEN** the dialog opens with categories for Headings, Links, Landmarks, Form Controls, Buttons, and Tables, announces the active category and item count, filters items live in-memory without extra AX/UIA calls, jumps the virtual cursor (and focuses focusable controls without clicking/activating) on `Enter`, and restores prior cursor and window focus on `Escape`.

#### Scenario: Cross-document, modal, mutation, and privacy safety
- **WHEN** the underlying document mutates, switches tabs/windows/apps, closes a modal boundary, or contains password/protected controls
- **THEN** protected field names and values are never included in list labels, search matching, speech, logs, or metrics; same-document mutations re-resolve stable item identity or announce staleness cleanly; and jumps across tabs, documents, modal boundaries, or applications are strictly refused.

### Requirement: Live Virtual Find in Page
The system SHALL provide a shared Virtual Find in Page workflow on macOS and Windows distinct from the browser's native Find shortcut (`Cmd+F` / `Ctrl+F`), operating solely on the admitted virtual document buffer.

#### Scenario: Multilingual Unicode/RTL search with wrap, counts, and cancel/restore
- **WHEN** the user opens Virtual Find (`Ctrl+Shift+Cmd+F` on macOS, `Insert/CapsLock+Ctrl+F` on Windows) and searches in English, Hebrew, Russian, or mixed RTL/LTR text
- **THEN** matching is performed in-memory against non-protected admitted lines within active modal scope, supports case-insensitive Unicode matching and invisible bidi-mark normalization, announces match index/count/context and top/bottom wrap on next/previous navigation, announces when no match exists, restores prior position on `Escape`, and leaves browser `Cmd+F`/`Ctrl+F` pass-through untouched.

### Requirement: Semantic Table Navigation and Honest Fallback
The system SHALL support row- and column-wise navigation across semantic HTML/ARIA tables through real macOS AX and Windows UIA web captures and shared `allaloud-core` indexing.

#### Scenario: Merged cells, headers, empty cells, nested, irregular, and virtualized tables
- **WHEN** the user navigates cells (`Ctrl+Option+Arrows`/`Home`/`End`/`Shift+Arrows`/`C` on macOS; `Ctrl+Alt+Arrows`/`Home`/`End`/`Shift+Arrows`/`Numpad5`/`C` on Windows) in tables containing `thead`/`tbody` groups, column/row headers, `colspan`/`rowspan`, empty cells, nested tables, irregular rows, or ARIA virtualized indices (`aria-rowindex`/`aria-colindex`/`aria-rowcount`/`aria-colcount`)
- **THEN** AllAloud reports intelligible cell content (or `"blank"` for empty cells), associated headers, span details, and truthful coordinates/dimensions from the innermost enclosing table without fabricating missing coordinates or swallowing ordinary typing/Forms Mode input.

#### Scenario: Incomplete table semantics fallback
- **WHEN** table navigation is invoked outside a table or on a surface lacking table coordinates
- **THEN** AllAloud announces that honestly without inventing coordinates or stealing ordinary navigation keys.

### Requirement: Strict Cursor Sync, TextContext Race Safety, Rate Persistence, and Localization
The runtime SHALL prevent stale/ambiguous cursor jumps, stale cached text leaks, lost speech-rate updates, silent UTC mislabeling, and keyboard pass-through regressions.

#### Scenario: Unambiguous document-bound native-to-virtual cursor sync
- **WHEN** native focus changes within a web document containing duplicate link/button names or colliding element hashes, or when document/app epoch is stale
- **THEN** `sync_virtual_cursor_to_native_focus` updates cursor position and `current_node_id` only on a verified non-protected unique identity within the active document epoch, and refuses to jump arbitrarily when ambiguous or stale.

#### Scenario: Fresh TextContext refresh failure or protection transition before reading chords
- **WHEN** a user presses a text-reading chord (`SayLine`, `SaySelectedText`, `SayWord`, `SayAll`) on Windows or macOS and the fresh native observation fails, switches focus, or transitions to a protected control
- **THEN** stale cached `TextContext` is cleared immediately, protected transitions revoke input fail-open silently, and cached selection/line text from the prior control is never spoken.

#### Scenario: Live speech rate delivery and persistence consistency
- **WHEN** the user adjusts speech rate live during either single-voice or Multilingual `Auto`/`MetadataOnly` mode
- **THEN** the rate change reaches the active native speech sink immediately (updating per-language rates when multilingual is active) and synchronizes with `CanonicalSettingsController` / isolated profile persistence without clobbering corrupt files or touching unmarked user profiles.

#### Scenario: EN/HE/RU localization and honest local clock
- **WHEN** live announcements, command help, Elements List/Find status, or Say Time/Date are rendered
- **THEN** parameters expand cleanly in English, Hebrew, and Russian without corrupting bidi speech, local wall-clock time uses locale-appropriate formatting, and missing native clocks announce unavailability honestly instead of labeling UTC as local time.

### Requirement: Upstream xa11y Registry Discipline and Qualification Evidence
The workspace SHALL remain on unmodified crates.io `xa11y* = 0.17.2` until an official registry release containing upstream PR #799/#800 is published, and SHALL qualify all changes with native macOS/Windows `--release` benchmarks, 7/7 hosted CI, refreshed release packages, and an honest private distribution manifest.

#### Scenario: Verified closed-beta candidate with preserved fallback and honest human gates
- **WHEN** milestone verification completes
- **THEN** matched before/after `--release` measurements, 7/7 green CI, verified immutable macOS ARM64 / Windows ARM64 / Windows x64 ZIPs (retaining `6c11e3d4` fallback), selective OpenSpec archival, and updated EN/HE/RU onboarding and invitation drafts exist without public release or unverified physical acceptance claims.
