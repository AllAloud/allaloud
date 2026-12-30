# Design: Everyday Interactive Screen Reader Beta

## 1. Explicit Keyboard & Focus Contract

### Fail-Open Authority & Non-Stealing Rules
1. **Zero ordinary key theft**: `Tab`, `Shift+Tab`, arrows in native controls/editors/menus, printable typing, `Enter`, `Space`, `Escape` (outside exiting web forms mode), `Alt`, `Win`, `Cmd`, and OS/application shortcuts ALWAYS return `PassThrough`.
2. **Mac `CGEventTap` fast path**:
   - `Control` interrupt (`kCGEventFlagsChanged` bare Control) and `Ctrl+Shift+Cmd+Escape` Emergency Stop execute lock-free with zero Mach IPC and return pass-through.
   - Pass-through editing and typing-echo observations (`PassiveEdit`, `PassiveTypedChar`) NEVER invoke synchronous AX Mach IPC (`aa_macos_live_focus_identity`) inside the tap callback; they rely on `IsSecureEventInputEnabled()` + coherently published `TapAuthority` state and always return `false` (`PassThrough`).
   - Only explicitly consumed AllAloud commands (`Ctrl+Shift+Cmd+<cmd>`) and active web Browse-mode keys verify `live_focus_identity` before returning `true` (`Consume`), and pair down/repeat/up bits cleanly in `TapPolicy`.
3. **Windows `WH_KEYBOARD_LL` fast path**:
   - Bare `Control` interrupt and `Ctrl+Alt+Shift+Escape` / `SR+Shift+Escape` Emergency Stop execute before `target_gate` and always pass through.
   - When `target_gate::is_scoped()` is active and `GetGUIThreadInfo` reports no child `hwndFocus` (Start Menu, Taskbar, Edge/Chrome, XAML windows), fall back to `live_fg` ONLY when `target_gate` explicitly admitted `focus_hwnd == fg_hwnd`, still checking `native_window_text_allowed(live_focus)` and `verify_live_target`.
   - Consume ONLY explicitly enabled AllAloud chords (`Insert`/`CapsLock` modifier + reading/object-review/help keys) and active web Browse-mode single-key commands (when `target_gate::is_browse_mode() && !target_gate::is_forms_mode()` and no `Ctrl`/`Alt`/`Win` modifiers), strictly when `target_gate::current() == TargetAuthority::Admitted` and `!protected_flag`.

### Consistent AllAloud Command Sets
- **Global Speech & Safety**:
  - `Control`: immediately cancel speech AND active Say All (pass-through).
  - macOS `Ctrl+Shift+Cmd+Escape` / Windows `Ctrl+Alt+Shift+Escape` or `Insert|CapsLock+Shift+Escape`: lock-free Emergency Stop.
- **Focus, Reading & Text Navigation**:
  - macOS `Ctrl+Shift+Cmd+{Tab, T, B, Comma, K, I, P, S, A, H, Z}` = Focus, Title, Window, Character, Word, Line, Paragraph, Selection, Say All, Command Help, Toggle Browse/Focus mode.
  - Windows `Insert|CapsLock+{Tab, T, B, Up, Down, Shift+Down, Numpad5, F1, Z}` = Focus, Title, Window, Line, Say All, Selection, Word, Command Help, Toggle Browse/Focus mode.
  - Native editor navigation (always pass-through): arrows, word (`Option`/`Ctrl`+Left/Right), paragraph (`Option`/`Ctrl`+Up/Down), `Home`/`End`, `PageUp`/`PageDown`, `Shift`+movement selection, `Backspace`/`Delete`.
- **Object / Review Navigation (Separate from System Focus)**:
  - macOS `Ctrl+Shift+Cmd+{Up, Down, Left, Right, N, V, O, Return, Delete}` = Parent, First Child, Prev Sibling, Next Sibling, Next Object, Prev Object, Announce Current Review Object, Activate Reviewed Object (`AXPress`), Sync Review to System Focus.
  - Windows `Insert|CapsLock+Alt+{Up, Down, Left, Right, N, P, Space, Enter, Backspace}` = Parent, First Child, Prev Sibling, Next Sibling, Next Object, Prev Object, Announce Current Review Object, Activate Reviewed Object (UIA default action), Sync Review to System Focus.
- **Web Document Browse Mode (when inside `AXWebArea` / UIA `Document` and not in Forms mode)**:
  - `Up`/`Down` lines, `Left`/`Right` chars, `Home`/`End`, `PageUp`/`PageDown`, `H`/`Shift+H` & `1`–`6` headings, `U`/`V` links, `B` buttons, `F` form controls, `E` edits, `X` checkboxes, `C` comboboxes, `L`/`I` lists/items, `T` tables (`Ctrl+Alt+Arrows` cells), `R`/`Q` landmarks/main, `P` paragraphs, `Enter`/`Space` activate or enter Forms mode, `Escape` exit Forms mode back to Browse mode.

## 2. Shared Platform-Independent Object Review Model (`okur-runtime/src/object_review.rs`)

- **Core Types**:
  - `ReviewObjectId { app_pid, launch_epoch_ms, native_id, runtime_id }`
  - `ReviewObject { id, role, name, value, description, states, position_in_set, is_protected, actionable, has_children }`
  - `ReviewMove { Current, Parent, FirstChild, NextSibling, PrevSibling, NextObject, PrevObject, SyncToFocus, Activate }`
  - `ReviewError { Stale, Gone, Protected, Boundary, Unsupported, Unavailable }`
  - `ObjectReviewPort` trait with thin native adapters:
    - **macOS (`okur-macos`)**: bounded single-step AX parent/children/sibling lookup (`aa_macos_review_step`, `aa_macos_review_activate`) using pre-read `aar_element_is_protected` BEFORE reading any title/value/description, verifying incarnation + foreground, and skipping empty unlabeled wrappers up to 8 hops without scanning the full tree.
    - **Windows (`okur-windows/src/scoped_reader.rs`)**: bounded single-step UIA `ControlViewWalker` traversal reusing `uia_capture::automation()` and `uia_bridge::find_by_runtime_id` / `text_acquisition_allowed` / `do_default_action` with ZERO new `IUIAutomation` identifier lines (preserving `.agents/structure-baseline.json`).
- **Focus Separation & Invalidation**:
  - `ObjectReviewCursor` never moves system focus during exploration; only explicit `ReviewMove::Activate` invokes semantic activation.
  - App switch, window change, or protected focus clears the review cursor automatically. If the reviewed object disappears mid-navigation (`ReviewError::Gone | Stale`), the cursor safely resets to the current non-protected focus and announces the recovery concisely.

## 3. Browser Accessibility Architecture (Native AX & UIA, No DOM Extension)

- **macOS (`Safari` + `Chromium/Chrome/Edge`)**:
  - Opt-in `AXManualAccessibility = true` set on frontmost browser `AXApplication` while session is active so Chromium exposes its `AXWebArea` cleanly without relying on VoiceOver globals.
  - Bounded `aa_macos_scoped_web_tree` (up to 1024 nodes, 1.5 s deadline, strict pre-read password redaction) captures headings, links, landmarks, buttons, forms, checkboxes/radios/comboboxes, lists, tables, dialogs (`AXWebDialog`/`AXApplicationDialog`), DOM ids (`AXDOMIdentifier`), and ARIA live regions (`AXARIALive`).
  - `ScopedAxObserver` adds best-effort `AXLiveRegionChanged`, `AXLiveRegionCreated`, `AXLoadComplete`, and `AXLayoutChanged` notifications.
  - `MacLiveRuntimeControl` caches the loaded web tree by `doc_hash`, synchronizes `TapAuthority::set_web_mode`, routes live-region deltas via `NativeReaderRuntime::handle_native_live_region` (politeness + deduplication), and executes semantic `AXPress` / `AXFocused` on reviewed/virtual controls.
- **Windows (`Microsoft Edge` / `Chromium`)**:
  - `WindowsWinEventMetadataSubscriptions` widens the zero-value object hook range to include `EVENT_OBJECT_LIVEREGIONCHANGED` (`0x8019`) with ZERO COM/UIA reads in the callback.
  - `observe_live_interactive_focus` detects `in_document` from the UIA focus chain; `WindowsLiveRuntimeControl` loads the bounded password-redacted `ScopedWebSnapshot` via `observe_scoped_web_document`, caches by `doc_hash`, synchronizes `target_gate::set_web_mode`, extracts polite/assertive live-region changes, and activates/focuses controls via `activate_scoped_web_node` / `focus_scoped_web_node`.

## 4. Event-Driven Responsiveness & Speech Resilience

- Replace unconditional 50 Hz (20 ms) AX/UIA polling in both `MacLiveRuntimeControl` and `WindowsLiveRuntimeControl` with a shared `Arc<(Mutex<bool>, Condvar)>` wakeup signal triggered immediately by `AXObserver` / `SetWinEventHook`, keyboard hooks, `WorkerCommand`, and speech callbacks, with a bounded 150–250 ms idle heartbeat (12 ms while waiting for post-key editor update, 40 ms while in an open menu).
- Add bounded single-retry `recover_speech()` on transient sink faults in `NativeReaderRuntime`, keeping queues bounded and interruption immediate.

## 5. Control Center UX & Branding Boundary

- Fix Win32 `okur-ui/src/template.rs` `form_layout` so inline section buttons render in clean 2-column rows inside their group in logical tab order, reserving the bottom footer row strictly for `Reset to Defaults`, `Apply`, `Cancel`, and `Done`.
- Streamline `CanonicalSettingsController::spec()` to remove verbose explanatory walls, surface status/permissions/voices cleanly, and include an accessible in-app **Command Reference** control.
- Use high-contrast semantic colors (`NSColor.labelColor` + dynamic text styles on macOS; standard system Win32 `#32770` colors + DPI scaling on Windows).
- Safely replace user-visible legacy `"Okur"` fallback titles (`okur-ui` main window fallback, `okur-macos-ui` error message, CLI descriptions) while documenting the retained internal crate/binary/IPC and parity-locked `.ftl` boundaries.
