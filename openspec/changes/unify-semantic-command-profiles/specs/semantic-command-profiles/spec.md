## ADDED Requirements

### Requirement: Stable semantic commands and profiles
The reader SHALL expose stable semantic command IDs with independently selectable familiar JAWS-style, NVDA-style and Mac-native profiles where supported, configurable bindings and accessible conflict/help reporting.

#### Scenario: Observable stable semantic commands and profiles
- **WHEN** the user selects a profile and rebinds an already assigned gesture
- **THEN** the conflict is reported accessibly and resolution does not change the command meaning or emergency gesture.

### Requirement: Safe keyboard ownership
The reader SHALL pass through native editing, system shortcuts and IME composition unless an explicitly authorized reader command applies; accepted key pairs SHALL be handled consistently.

#### Scenario: Observable safe keyboard ownership
- **WHEN** the user types quick-navigation letters in Edge address bar or active IME
- **THEN** ordinary text reaches the native field without virtual navigation, and no key or modifier remains stuck.

### Requirement: Bypass and coexistence
The reader SHALL provide one-shot pass-through, temporary bypass and independent emergency stop without relying on provider or extension responsiveness.

#### Scenario: Observable bypass and coexistence
- **WHEN** another reader or app hook intercepts a key while the provider is stalled
- **THEN** OS input remains usable, accessibility events may still be processed independently and emergency stop remains available.

### Requirement: Reservation and paired physical ownership
The native callback SHALL consume only an authorized command with fresh scope and committed work reservation; SHALL pass uncertain, unowned or overloaded input; SHALL NOT re-inject an accepted command that becomes stale.

#### Scenario: Reservation and paired physical ownership fixture
- **WHEN** In a fixture press unbound down/repeat/up, accepted reader down/repeat/up, and then a command whose scope changes after admission; saturate queue and press an ordinary key; hold left and right modifiers independently during bypass.
- **THEN** App receives all unowned events in order, no accepted pair leaks into app while interception valid, stale action never executes or reinjects, new keys pass during bypass, no stuck modifiers. OS-imposed secure transition recorded as a separate handover case.

### Requirement: Native editing before delayed focus notification
The reader SHALL preserve native browser chrome, IME and protected editing even before asynchronous focus delivery when context is ambiguous.

#### Scenario: Native editing before delayed focus notification fixture
- **WHEN** On native Edge and Chrome fixtures, focus address bar, deliberately delay accessibility notification, type h123 and use AltGr/dead-key or IME fixture, then return to document browse mode.
- **THEN** Address bar contains exact typed text, no virtual heading action, composition remains native; an explicit supported browse command works after fresh document lease. If fixture cannot foreground, report Blocked rather than Pass.
