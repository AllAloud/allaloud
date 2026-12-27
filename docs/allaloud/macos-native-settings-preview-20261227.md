# Native macOS settings helper — bounded engineering handoff

Status: implementation and portable checks; native AppKit build and real assistive-technology operation are pending. This is not a closed beta approval.

## What is available

The new internal okur-macos-ui program is a separate AppKit event loop and helper on the existing okur-ui-model JSON-line protocol. Native standard controls, a scrollable grouped preferences window, a fixed button footer, system colors/fonts and standard AllAloud application menu (Settings, Command-comma; Quit, Command-Q) are used instead of a Windows Settings Center tree. The initial in-memory preview offers nine actual registry fields: rate, volume, punctuation, indicate caps, verbosity level, Say All unit, Say All indicate caps, typing echo and confirm exit. All changes are real typed shared Settings drafts, not a parallel configuration schema. Audio output, installed voices, permissions, keyboard capture, applications/sites and other unqualified settings are not advertised or acquired by the preview.

Apply commits the validated draft; Cancel or close discards unapplied changes, keeping any earlier Apply; Done commits then closes; settings can reopen from the menu. The explicit preview Quit stops only its own process. By default all settings disappear when the preview process exits. An optional explicit new canonical directory uses the existing SettingsFolder persistence and checks exact typed readback; preexisting paths, symlinks, unrecognized entries and replaced directories are refused. This is not a profile migration tool and cannot open an existing personal settings directory.

## Build only, then supervised owner-native test

From the repo on macOS:

    cargo build --locked -p okur-macos-ui
    cargo test --locked -p okur-macos-ui
    cargo clippy --locked -p okur-macos-ui --all-targets --all-features -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice

No invocation of the executable on the CI desktop. Only on explicitly authorized owner hardware, run:

    target/debug/okur-macos-ui --settings-preview

Optional isolated write test (choose a new, non-existing suffix; the parent is resolved because macOS /tmp can be a symlink):

    scratch="$(cd "$TMPDIR" && pwd -P)"
    target/debug/okur-macos-ui --settings-preview --isolated-profile-new "$scratch/allaloud-settings-preview-unique"

Verify menu reopening and Quit; keyboard Tab/Shift-Tab (system keyboard navigation on), arrow keys and Space in native controls; default Done/Return, Escape/Cancel, Apply followed by Cancel; VoiceOver labels, values and groups; light/dark, Increased Contrast and large system text; proper shrink/scroll layout; no requests for Accessibility/Input Monitoring and no synthetic speech. Inspect only the newly created settings.toml after explicit Apply; existing directories are refused. Preview restart deliberately cannot reopen the test destination; production store restart is a separate host qualification still open.

## Host migration boundary

Host mode (no arguments) starts an accessory helper without reading a settings profile, requesting input or starting an ordinary reader. Its bounded stdin reader feeds existing ToUi JSON frames to the AppKit main thread; FromUi replies/events are written to stdout only. One flat active dialog, supported Group, CheckBox, Choice, Slider, Button, Text, Message, Note and Edit control kinds, typed value/update/enable/label/default/focus/close operations, and native Show/Settings/Quit menu events are admitted. Unsupported or busy dialog IDs get explicit DialogClosed acknowledgement. Unsupported controls, hidden controls, dialog shortcut bindings, tree/table/wizard and arbitrary menu actions are refused. Only settings_center and exit menu command IDs are forwarded. EOF terminates helper; no global event taps or acquisition APIs are present. The common wire is not a hostile-provider authentication boundary; the native helper is intended solely as a private child of the host.

The reader host still needs to select and package this separate executable in UiSpawner rather than the Win32/GTK okur-ui helper, route settings_center to a flat registry-backed preferences controller using its actual SettingsLayers, and route exit to its normal supervised shutdown. Reuse the pure preview draft and wire admission patterns without reusing preview-only persistence as the production store. Connect the actual verified voice catalog and speech/rate application separately; validate permission and independent reader recovery before expanding the control set. Windows is untouched. Do not label this helper as an integrated live reader settings center until actual native host dispatch and lifecycle acceptance.

## Evidence

On Debian, the 9 portable helper unit tests passed (bounded/truncated wire framing, unsupported duplicate/trees, menu ID allowlist, stale/disabled/out-of-range events, registry mapping, cancellation/reopen, and real isolated SettingsFolder save/readback plus symlink/temp refusal). Targeted strict Clippy and cargo fmt passed. Rust FFI module was metadata-checked with a forced macOS cfg on the Linux host, which checks Rust types only; actual Apple SDK/Objective-C compile and native behavior remain unrun. No real profile or native UI was opened, no installed voices were queried and no speech or input acquisition was invoked.
