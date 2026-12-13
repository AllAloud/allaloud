# Evaluation design

Retain okur-ui-model and ToUi/FromUi as the shared semantic contract;
the Rust core owns settings, validation, persistence and commands.
The renderer only presents controls and reports user actions. Keep
a separate ordinary-privilege helper process, with bounded IPC, original
dialog identities, truthful shown/focus acknowledgements and cleanup.
Do not move the renderer into the input hook or speech owner.

Known baseline: Windows Win32, Linux GTK4; macOS no renderer in inspected
branch 83ac403f. The reviewed Windows candidate is 01bd15d6.
Compare a native AppKit adapter and GPUI Kit using a pinned identical
model and representative dialog flows. A small native fallback must
remain usable with graphics failure or main helper failure; emergency
stop is independent of any rendering stack. Avoid tying core settings
to GPU, WebView, toolkit or app-specific component state.

Evaluate exact licenses/dependencies, version stability, native
Windows ARM64/x64, Apple Silicon, Linux support; build/package footprint,
startup and focus response, CPU/RSS, crashes/restart, GPU unavailable
and software rendering where supported. Actual testing with JAWS,
NVDA, Narrator, VoiceOver and Orca on relevant platforms is required;
semantic accessibility trees and compile success alone are insufficient.
Preserve native high contrast, zoom/text scale, keyboard traversal,
control names/roles/values/states, trees/sliders/editing, language
and mixed-direction UI, modal focus restoration, settings persistence.
Separate UI design flaws from toolkit limitations. Prefer native
controls unless comparative evidence establishes equivalent safety and
accessibility plus meaningful maintenance benefit.

First improve native UX and deliver Windows preview; gather blind-user
feedback. Research gate before major macOS renderer implementation;
if macOS work becomes ready earlier, D0 may schedule the isolated
comparison without blocking existing Windows milestones. No adoption
until D0 approves exact findings and migration/rollback plan. No device
access without fresh explicit founder permission.
