# AllAloud Closed Beta — Tester Onboarding Guide

**Version:** `0.1.0-beta.1` (Closed Beta — Not a public release or daily screen-reader replacement)

AllAloud is an open-source, offline-first screen reader built in Rust. It launches strictly **Off** by default and never removes, alters, or disables VoiceOver, NVDA, JAWS, Narrator, or Orca.

---

## 1. What Is Supported Today

| Platform & Architecture | Archive | Browsers & Everyday Workflows | Current Qualification Status |
|---|---|---|---|
| **macOS Apple Silicon** (ARM64, macOS 14+) | `AllAloud-macos-private-beta-arm64-release.zip` | Menus, Finder, TextEdit, Object Review, Google Chrome & WebKit (real Safari frontmost sessions need tester verification) | Verified on real Apple Silicon hardware (automated + isolated PCM); physical speaker listening & Developer ID signing pending |
| **Windows 11 ARM64** | `AllAloud-windows-private-beta-arm64-release.zip` | Start Menu, Taskbar, Explorer, app menus, Notepad, Object Review, Microsoft Edge & Chromium | Verified on real Windows 11 ARM64 VM (WinForms, Edge, OneCore/SAPI 5); physical speaker listening & Authenticode signing pending |
| **Windows 10/11 x64** | `AllAloud-windows-private-beta-x64-release.zip` | Same Windows feature set as ARM64 | Compiled, linted, automated-tested & packaged on hosted Windows x64 CI; physical x64 desktop verification is an active beta goal |

- **Languages (Offline Only):** English, Hebrew, and Russian using installed local OS voices (macOS AVSpeech; Windows OneCore/SAPI 5). Online-only voices are blocked offline.
- **Not Included in This Bundle:** Intel Mac (not verified), Linux Wayland (HOLD).

---

## 2. Keeping Your Existing Screen Reader Safe

- Keep VoiceOver, NVDA, JAWS, Narrator, or Orca installed and ready at all times.
- AllAloud launches **Off**; nothing speaks or intercepts keys until you explicitly click **Start AllAloud Session**.
- Recovery shortcuts for incumbent readers:
  - **macOS VoiceOver:** `Command + F5` (or triple-press Touch ID).
  - **Windows Narrator:** `Windows + Control + Enter`.
  - **NVDA / JAWS:** Pause/exit temporarily while testing AllAloud and resume anytime.
- **AllAloud Emergency Stop (Immediate Fail-Open):**
  - macOS: `Control + Shift + Command + Escape`
  - Windows: `Control + Alt + Shift + Escape` (or `Insert + Shift + Escape`)
  - Or click **Emergency Stop (Fail-Open)** in the Control Center.

---

## 3. Download, Verify, and Start Safely

> **Signing Status Notice:** macOS `AllAloud.app` is **ad-hoc signed** (not Apple Developer ID signed or notarized). Windows archives are **unsigned portable ZIPs** (not Authenticode signed). Gatekeeper or SmartScreen warnings are expected; never disable OS security globally, and verify `SHA256SUMS` before opening.

### macOS Apple Silicon

1. Extract `AllAloud-macos-private-beta-arm64-release.zip` to a fresh folder.
2. Verify checksums and bundle integrity in Terminal:
   ```sh
   shasum -a 256 -c SHA256SUMS
   codesign --verify --strict --deep AllAloud.app
   ```
3. Launch `AllAloud.app` (if Gatekeeper prompts, use Finder right-click → **Open**, or **System Settings → Privacy & Security → Open Anyway**). For isolated saved settings:
   ```sh
   AllAloud.app/Contents/MacOS/allaloud-macos-ui --control-center --isolated-profile-new ~/allaloud-beta-profile
   ```
4. Grant **Accessibility** (**System Settings → Privacy & Security → Accessibility**) and optionally **Input Monitoring** (adds instant `Control` interrupt, typing echo, and reading chords). Screen Recording is never requested.
5. In Control Center: press **Re-check**, select your local voice(s), press **Test Voice** (*"AllAloud voice ready."* while still Off), then press **Start AllAloud Session**.

### Windows x64 and ARM64

1. Extract the portable ZIP to a fresh folder (e.g., `C:\AllAloudBeta`). No installer or admin elevation is needed.
2. Verify `SHA256SUMS` in PowerShell:
   ```powershell
   Get-Content SHA256SUMS | ForEach-Object {
     $h,$f = $_ -split '  ',2
     if ((Get-FileHash $f -Algorithm SHA256).Hash.ToLower() -ne $h) { "MISMATCH: $f" }
   }
   ```
3. Launch Control Center from PowerShell:
   ```powershell
   .\Launch-AllAloud-Private-Beta.ps1
   ```
   Or with persistent isolated settings:
   ```powershell
   .\Launch-AllAloud-Private-Beta.ps1 -IsolatedProfileDir C:\AllAloudBeta\profile
   ```
4. Click **Re-check**, select verified local EN/HE/RU voices, click **Test Voice**, then click **Start AllAloud Session**.

### Clean Removal

Click **Stop Session**, quit/close AllAloud, verify no `AllAloud.exe`, `AllAloudUI.exe`, or `allaloud-macos-ui` process remains, and delete the extracted folder (and any isolated profile folder). Zero registry entries, login items, or system screen-reader settings are modified.

---

## 4. Verified Keyboard Shortcuts

Press **Command Reference** inside AllAloud Control Center anytime to review shortcuts.

| Action | macOS | Windows (`SR` = `Insert` or `CapsLock`) |
|---|---|---|
| Stop speech & Say All immediately | `Control` | `Control` |
| Read window title / focus / window | `Ctrl+Shift+Cmd + T / Tab / B` | `SR + T / Tab / B` |
| Read line / selection / Say All | `Ctrl+Shift+Cmd + I / S / A` | `SR + Up / Shift+Down / Down` |
| Faster / Slower speech rate (live + synced) | `Ctrl+Shift+Cmd + ] / [` | `Ctrl+Alt + PageUp / PageDown` |
| Local time (2x for date) / Web page summary | `Ctrl+Shift+Cmd + D / G` | `SR + F12 / SR + Ctrl+I` |
| Web Elements List (6 categories + filter) | `Ctrl+Shift+Cmd + E` | `SR + F7` (`F6` Headings, `F5` Forms) |
| AllAloud Virtual Find in page (EN/HE/RU) | `Ctrl+Shift+Cmd + F` | `SR + Ctrl + F` |
| Virtual Find Next / Previous match | `Ctrl+Shift+Cmd + J / U` | `SR + F3 / SR + Shift+F3` |
| Semantic Table cell / edge / first+last / current | `Ctrl+Opt + Arrows / Shift+Arrows / Home+End / C` | `Ctrl+Alt + Arrows / Shift+Arrows / Home+End / Numpad5` |
| Object Review: Parent / First Child | `Ctrl+Shift+Cmd + Up / Down` | `SR + Alt + Up / Down` |
| Object Review: Prev / Next Sibling | `Ctrl+Shift+Cmd + Left / Right` | `SR + Alt + Left / Right` |
| Object Review: Next / Prev / Current | `Ctrl+Shift+Cmd + N / V / O` | `SR + Alt + N / P / Space` |
| Object Review: Activate / Sync to Focus | `Ctrl+Shift+Cmd + Return / Delete` | `SR + Alt + Enter / Backspace` |
| Toggle Web Browse / Forms mode | `Ctrl+Shift+Cmd + Z` | `SR + Z` |
| Spoken command help | `Ctrl+Shift+Cmd + H` | `SR + F1` (or `SR + H`) |
| Pause / Resume reading (fail-open) | `Ctrl+Shift+Cmd + M` | `SR + Shift + P` |
| Emergency Stop (fail-open) | `Ctrl+Shift+Cmd + Escape` | `Ctrl+Alt+Shift+Esc` (or `SR+Shift+Esc`) |

**Web Browse Mode (Chrome/WebKit & Edge/Chromium):** `Up`/`Down` lines; `H`/`Shift+H`/`1–6` headings; `U`/`V` unvisited/visited links; `R`/`Q` landmarks/main; `B` button; `F` form field; `E` edit; `X` checkbox; `C` combo box; `A` radio; `T` table; `L`/`I` list/item; `Enter`/`Space` activate or enter Forms mode; `Escape` return to Browse mode. Native browser `Cmd+F` (macOS) and `Ctrl+F` (Windows) always pass through untouched.

---

## 5. Known Limitations & Unsupported Scenarios

- **Passwords & Secure Surfaces:** Password fields, macOS Secure Input, and Windows UAC/secure desktops stay strictly silent and fail-open by design.
- **Real Safari Frontmost Sessions:** WebKit AX was verified on an owned `WKWebView` fixture; live Safari user sessions are an active tester verification item.
- **Physical Windows x64 Hardware:** Built and tested on hosted Windows x64 CI; live desktop testing was performed on Windows 11 ARM64.
- **Not Yet Supported:** Intel Macs, Linux Wayland, elevated/administrator Windows apps (requires UIAccess signing), complex canvas/spreadsheet web apps (e.g., Google Docs), Braille displays, and OCR.

---

## 6. 10–15 Minute Suggested Test Sequence

1. **Control Center & Voice Test (2 min):** Open AllAloud. Verify it starts Off, every control is keyboard-accessible and labeled, and **Test Voice** speaks *"AllAloud voice ready."*
2. **Start & OS Menus (2 min):** Click **Start AllAloud Session** (*"AllAloud started"*). Navigate macOS menu bar (`Ctrl+F2`) or Windows Start Menu / app menus (`Alt`). Confirm prompt speech and instant `Control` stop.
3. **TextEdit / Notepad & EN/HE/RU (3 min):** Type two lines (optionally English, Hebrew `שלום עולם`, and Russian `Привет мир`). Verify character/word/line/selection/delete reading and interruptible Say All.
4. **Object Review (3 min):** Step Parent, Child, Sibling, and Next/Previous Object in an ordinary app window without moving keyboard focus; activate a safe button semantically.
5. **Web Browsing, Elements List, Find & Tables (4 min):** In Chrome (macOS) or Edge (Windows), test headings (`H`), links (`U`), buttons (`B`), **Elements List** (`Ctrl+Shift+Cmd+E` / `SR+F7` — filter, Enter to jump without accidental activation, Escape to restore), **Virtual Find** (`Ctrl+Shift+Cmd+F` / `SR+Ctrl+F` — try EN/HE/RU text and Next/Prev wrap, confirm `Cmd+F`/`Ctrl+F` passes through to the browser), **Tables** (`T` + `Ctrl+Option+Arrows` / `Ctrl+Alt+Arrows` cell & header reading), Forms mode (`Enter` → type → `Escape`), dialogs/live updates, and verify a password box stays silent.
6. **Emergency Stop & Clean Exit (1 min):** Trigger Emergency Stop mid-speech; confirm instant silence, normal keyboard pass-through, and clean exit with zero leftover processes.

**Optional Everyday Tasks:** Switch rapidly between two browser tabs, adjust speech rate or voice via **Apply** mid-session, and (on macOS) try real Safari and report any issues.

---

## 7. Privacy-Safe Bug Report Template

> **Privacy Rule:** Diagnostics are opt-in and redacted. Never include real passwords, private documents, personal emails, or unrestricted logs.

```text
OS & Version:        (e.g., macOS 15.2 ARM64 / Windows 11 24H2 x64 or ARM64)
AllAloud Build SHA:  (copy from SOURCE_COMMIT in the extracted folder)
Voice & Language:    (e.g., English Samantha / Hebrew Carmit / Russian Milena)
App or Browser:      (e.g., Chrome / Edge / Notepad / TextEdit / Safari)
Other Screen Reader: (e.g., VoiceOver paused / NVDA exited / none)
Steps to Reproduce:
  1. ...
  2. ...
Expected Behavior:   ...
Actual Behavior:     ...
Severity / Safety:   (missed speech / wrong announcement / stuck key / crash)
```
