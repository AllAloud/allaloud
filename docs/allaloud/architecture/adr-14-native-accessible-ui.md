# ADR-14 — Native accessible UI and visual quality

Status: Accepted owner direction, 2026-12-13; implementation and acceptance
remain pending. This supersedes the earlier deferred framework evaluation
as a development option, not its historical evidence.

## Decision

Use platform-native accessible controls and windowing by default throughout
AllAloud: Windows Win32/common controls (or a proven native Windows
framework), macOS AppKit/appropriate native controls, and native GTK on
Linux. Share semantic UI descriptions, command IDs, localization and
configuration, not the visual control implementation. Native controls are
not automatically accessible: verify names, roles, states, focus, keyboard
and actual operation with relevant independent screen readers.

Do not implement or evaluate a cross-platform GUI framework as part of the
current roadmap. Reopening needs a new owner-approved decision backed by
independent demonstrated equivalent or better accessibility across the
supported platforms/readers, including native keyboard and assistive
technology interoperability. No framework change for appearance alone.

Use system fonts, native visual styles, standard platform theme/color
tokens, contrast/focus and DPI-aware sizing. Platform-native styling
libraries may be considered if their accessibility and fallback are
demonstrated, without replacing controls by custom-drawn inaccessible
equivalents. No new styling dependency is selected here.

## Windows closed alpha gate

A sighted/low-vision tester must be able to use the same controls as a
blind keyboard-only tester. No control collisions, obscured labels,
inaccessible clipping, floating action buttons, misplaced focus or
unreachable settings. Reserve an actual Settings Center pane; action
buttons are outside it. Use meaningful grouping, stable spacing, readable
labels, logical keyboard navigation, a visible focus indicator and
native semantics. Check configuration pane changes, search results,
Apply/OK/Cancel, startup/recovery, menus, help and error dialogs.

Require actual hosted Windows x64 and ARM64 native GUI screenshot
artifacts with source/build/architecture/DPI/geometry identities; capture
only synthetic owned windows, never the founder's or testers' desktop.
Automated rectangle and native identity checks supplement—not replace—
visual review and actual assistive technology testing. Headless or
unavailable desktop/DPI is BLOCKED, not accepted. At minimum qualify
100%, 125%, 150%, 200% on suitable native work areas and a small work
area; require usable scrolling/reflow where content does not fit.
High contrast, keyboard focus, JAWS/NVDA and Narrator interoperability
are independent gates. The screenshot fixture must be the real native
renderer consuming the production model; full reader integration is
separate. No mocks or generated images as native evidence.

## Required post-alpha dark theme

Dark mode is required for subsequent product readiness but may be
deferred from the first closed alpha. Support Follow System, Light,
Dark, with accessible persistent preferences. Respect Windows high
contrast and platform accessibility overrides; standard controls, menu,
popup, slider, text, disabled and focus states must remain legible.
Qualify native theme changes without restart where supported, both
architectures, contrast, keyboard and screen-reader interactions.
Do not make unsupported dark rendering a hidden alpha dependency.
