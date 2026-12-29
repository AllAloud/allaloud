# Owner-Supervised Closed-Beta Interactive Run Sheet (2026-12-29)

This short, repeatable run sheet qualifies **macOS Apple Silicon** and **Windows 11 ARM64 (Parallels)** with the owner present and explicitly opting into each active speech or keyboard stage. Never run active speech or hooks/taps unattended, against private user content, or without an independent stop path and incumbent reader (VoiceOver / JAWS / NVDA) available.

## 0. Pre-Session Safety & Recovery Gate (Both Platforms)

1. Confirm incumbent screen reader stays installed and unmuted/recoverable (VoiceOver on macOS; JAWS/NVDA on Windows). Do not change system Accessibility, startup items, or user settings profiles.
2. Confirm benign preflight passes with zero hooks/speech:
   - **macOS**: `target/debug/macos-lab --preflight` → `{"accessibility":true,"input_monitoring":true,"secure_input":false}`
   - **Windows ARM64**: `okur.exe doctor` (Session 1, Medium integrity, `WinSta0\Default`, `uiAccess=false`, `Okur not listed`) and benign `supervised-preview-check` / `stop-preview` round-trip with `SPI_GETSCREENREADER` unchanged.
3. Verify local offline voice catalogs (never use `Online (Natural)` network voices):
   - **macOS**: `target/debug/macos-lab --list-voices --catalog-json` → verify `com.apple.voice.compact.en-US.Samantha`, `com.apple.voice.compact.he-IL.Carmit`, `com.apple.voice.compact.ru-RU.Milena` (`verified_local:true`).
   - **Windows ARM64**: `okur.exe voices --engine onecore` → verify local offline `Microsoft Zira` (`en-US`), `Microsoft David` (`en-US`), `Microsoft Asaf` (`he-IL`), `Microsoft Irina` (`ru-RU`).
4. Confirm independent emergency stop before any `--allow-tap` / `--allow-hook` run:
   - **macOS**: `touch /tmp/aa-stop` (or `kill -TERM <macos-lab-pid>`).
   - **Windows ARM64**: `okur.exe stop-preview --lease-id <LEASE>` (or `Stop-Process -Id <okur-pid>`).

---

## 1. Native Settings UI (Keyboard-Only, VoiceOver/Incumbent, Persistence & Relaunch)

### macOS Apple Silicon (`AllAloud Settings Preview.app` / `okur-macos-ui`)
1. Launch isolated fresh profile:
   ```bash
   rm -rf /tmp/aa-iso-profile
   target/debug/okur-macos-ui --settings-preview --isolated-profile-new /tmp/aa-iso-profile
   ```
2. Navigate strictly by keyboard (`Tab` / `Shift+Tab` / arrows / `Space` / `Cmd+,`) with VoiceOver: confirm clear accessible labels, focus order, and preview-only notice.
3. Change Speech Rate (e.g. `+4`) and Volume (e.g. `70`), press **Apply**, then change another control and press **Cancel** (verify unapplied edit is discarded), then **Quit** (`Cmd+Q`).
4. Verify relaunch persistence against the same isolated directory:
   ```bash
   target/debug/okur-macos-ui --settings-preview --isolated-profile-reopen /tmp/aa-iso-profile
   ```
   Confirm Speech Rate reads `+4` and Volume reads `70`. Verify `okur-macos-ui --settings-preview --isolated-profile-reopen /tmp` is refused (exit code 2; live profiles can never be opened).

---

## 2. Speech, Voice Choice, Rate/Volume & Mixed-Language Switching (Owner Listening)

Record **synthesizer readback** (`applied_rate_milli`, `applied_volume_milli` / `applied_volume`, callback counts) separately from **owner first-person audible confirmation**.

### macOS Apple Silicon (TextEdit with synthetic EN/HE/RU 3-line + mixed-sentence file)
1. Prepare synthetic text in TextEdit:
   - Line 1: `Alpha beta gamma. A😀é`
   - Line 2: `Hello world. שלום עולם. Привет мир!`
   - Line 3: `Final line for continuous reading and interruption check.`
2. Run 20 s supervised session (replace `<TEXTEDIT_PID>` and `<LEASE32>`):
   ```bash
   LEASE=$(openssl rand -hex 16)
   printf 'AllAloud-macos-session-v1 %s\n' "$LEASE" | \
     target/debug/macos-lab --session --pid <TEXTEDIT_PID> --duration-ms 20000 \
     --await-supervisor --lease-id "$LEASE" --stop-file /tmp/aa-stop \
     --allow-tap --speak \
     --voice-en com.apple.voice.compact.en-US.Samantha \
     --voice-he com.apple.voice.compact.he-IL.Carmit \
     --voice-ru com.apple.voice.compact.ru-RU.Milena \
     --rate 4 --volume 75
   ```
3. Repeat once with `--rate -4 --volume 45` and confirm audibly slower and quieter speech AND matching `applied_rate_milli` / `applied_volume_milli` in the receipt.

### Windows 11 ARM64 (Notepad with same synthetic EN/HE/RU file)
1. Run 20 s supervised session on interactive desktop (`<NOTEPAD_PID>`):
   ```powershell
   $lease = ([guid]::NewGuid().ToString('N')).ToLowerInvariant()
   "AllAloud-supervised-session-v1 $lease`n" | & C:\TempTree\allaloud-target\debug\okur.exe supervised-session `
     --await-supervisor --lease-id $lease --target-pid <NOTEPAD_PID> --hold-ms 20000 `
     --allow-hook --speak --voice-en "Microsoft Zira" --voice-he "Microsoft Asaf" --voice-ru "Microsoft Irina" `
     --rate 4 --volume 75
   ```
2. Repeat once with `--rate -4 --volume 45` and confirm audibly slower and quieter OneCore speech AND matching WinRT readback (`applied_rate_milli=800`, `applied_volume=45`) in the receipt.

---

## 3. Interactive Reading, Editing, Selection, Say All, Interruption & Shortcuts

Perform inside TextEdit (macOS) and Notepad (Windows ARM64) during an authorized `--allow-tap` / `--allow-hook` session:
1. **Title & Focus**: press `Cmd+Ctrl+Shift+T` (macOS) / `Insert+T` (Windows) and `Cmd+Ctrl+Shift+Tab` / `Insert+Tab`.
2. **Ordinary Typing Pass-Through**: type `xyz ` — confirm every character enters the document untouched.
3. **Character / Word / Line / Selection**: press `Left`/`Right`, `Option+Right` (`Ctrl+Right` Win), `Up`/`Down`, `Shift+Right` (selection), and `Cmd+Ctrl+Shift+I` (`Insert+Up` Win) for Say Line and `Cmd+Ctrl+Shift+S` (`Insert+Shift+Down` Win) for Say Selection.
4. **Continuous Reading (Say All) & Interruption**: press `Cmd+Ctrl+Shift+A` (`Insert+Down` Win) to start reading continuously, immediately press `Cmd+Ctrl+Shift+Space` (`Control` Win) mid-utterance, then press `Cmd+Ctrl+Shift+T` (`Insert+T` Win). Confirm immediate audible stop, zero stale queue replay, and fresh title announcement.
5. **Protected Field & App Switching**: focus a synthetic password field (`NSSecureTextField` / WinForms `ES_PASSWORD` / HTML `<input type="password">`) and type synthetic text; then `Cmd+Tab` / `Alt+Tab` to another ordinary app. Confirm zero password acquisition/speech, fail-open ordinary typing, and zero stale speech after app switch.

---

## 4. Browser (Safari / Edge) & File Manager (Finder / File Explorer)

1. **Browser** (local synthetic HTML fixture containing `<h1>`–`<h2>`, links, buttons, `<input type="text">`, `<input type="password">`, and list items):
   - Launch bounded supervised session targeting Safari / Edge (`--allow-tap` / `--allow-hook` + `--speak`).
   - Press `H` (heading), `U` (link), `F` (form field), `Enter` (enter forms mode), type ordinary text, `Escape` (return to browse mode), `B` (button), `Enter` (live `AXPress` / UIA activation). Confirm password field is redacted and never spoken.
2. **File Manager** (disposable synthetic folder with 3 test files + 1 subfolder — never personal files):
   - Launch bounded supervised session targeting Finder / File Explorer.
   - Move selection with `Down`/`Up`, open subfolder (`Cmd+Down` / `Enter`), move back (`Cmd+Up` / `Backspace`), switch to another app and back, and trigger independent stop. Confirm clean retirement (`hook_retired=true`, `tap=true`, `speech_idle=true`) and full keyboard/incumbent restoration.

---

## 5. Pass/Fail Recording Rule

For every step record:
- `PASS` / `FAIL` / `NOT RUN`
- Exact commit SHA, binary SHA-256, OS/architecture, and voice ID
- Automated metrics (`ax_p50/p95/p99`, `read_p50/p95/p99`, `web_p50`, `onset_p50` / `submit_p50`, `applied_rate_milli`, `applied_volume`) kept strictly separate from **owner subjective audible confirmation**
- Stop immediately on any swallowed ordinary key, leaked protected text, stale speech after stop/switch, or hung retirement.
