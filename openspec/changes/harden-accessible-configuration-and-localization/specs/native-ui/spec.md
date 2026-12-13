## ADDED Requirements

### Requirement: Native accessible visual controls
AllAloud SHALL use platform-native accessible UI controls and maintain shared semantic UI descriptions independent of visual rendering. Cross-platform GUI framework adoption SHALL remain deferred unless separately approved based on demonstrated equivalent native accessibility.

#### Scenario: Windows closed alpha native layout
- **WHEN** Settings Center changes panes, search results, or settings at supported display scaling
- **THEN** controls remain visible, aligned, nonoverlapping and reachable with keyboard, labels and native roles and states remain available, and Apply, OK, and Cancel remain outside the pane.
- **AND** actual x64 and ARM64 hosted Windows captures of owned synthetic windows and rectangle evidence are retained with build, architecture and DPI identities; absence of an interactive desktop is blocked evidence, not success.

#### Scenario: Small work area and long configuration page
- **WHEN** available work area or larger text makes the full dialog too large
- **THEN** native reflow or scrolling keeps every required control and footer keyboard reachable without silently removing controls or clipping them.

### Requirement: Accessible native dark theme
AllAloud SHALL support system-following, light and dark native themes before subsequent product readiness; dark theme MAY be deferred from the first closed alpha.

#### Scenario: Native theme and contrast changes
- **WHEN** a user changes theme or enables system high contrast
- **THEN** text, focus, disabled states, buttons, controls and menus remain legible and independently accessible; the theme does not alter command or navigation semantics and system accessibility overrides take precedence.
