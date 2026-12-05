# W1-MAC migration safety notice

This migration build defaults to **Passive**, with a listen-only tap that
does not inspect event fields or suppress keyboard input. Keep VoiceOver
or your normal reader available. Stop using Terminal Control+C, or send
SIGTERM to the reader process. The historical pilot chord instructions
below are not applicable to the migration build. They are retained as
historical rollback evidence, not as current acceptance instructions.
Do not attempt active interception or physical acceptance of migrated
commands until the W2, native authority and recovery gates are satisfied.
The historical pilot remains preserved at 252eb385.

---

# AllAloud native macOS pilot — physical acceptance

Experimental, ad-hoc-signed ARM64 console executable. Not notarized and not a
daily-use screen reader. Do not disable VoiceOver automatically or change
login items, SIP, Gatekeeper, security policies, or system-wide settings.
Keep your normal reader available and use a test account and synthetic files.
If macOS refuses the downloaded executable, use a local source build rather
than weakening security. Terminal can be operated with VoiceOver.

## Launch and recover

1. Extract the development archive to a local folder. In Terminal, change to
   that folder. Run `./allaloud doctor`. This only checks existing permissions.
2. Accessibility permission is required. Input Monitoring preflight is reported
   separately; the actual session event tap is authoritative. If macOS denies
   the tap, use System Settings > Privacy & Security > Input Monitoring as
   needed. Grant only to the executable or launching terminal as macOS requests.
3. Run `./allaloud run --settings ./pilot-settings`. No start-at-login,
   persistent service, automatic VoiceOver toggle, or screen recording request.
4. The pilot command prefix is Control+Command+Shift (all three held).
   Tab reads current focus, T reads window title, Space interrupts speech,
   Escape stops AllAloud. Ordinary Tab/Shift+Tab, Command+Tab and all other
   application shortcuts are passed through. This is a temporary explicit
   profile, not the complete JAWS-style key map.
5. Terminal Control+C or TERM is an independent stop. If speech or commands
   fail, use the regular reader to return to the terminal and stop the
   foreground process. A disabled event tap is not automatically rearmed.
6. Restart only after reviewing the cause of any loss of access.

Local source build (Apple Silicon, from the development branch):
```sh
cargo build --locked --release -p okur --bin okur
bash tests/macos/package.sh
```

## Acceptance protocol (not executed by CI)

Record commit, macOS build, CPU, keyboard layout, VoiceOver state and result.
Use synthetic data, do not upload actual screen contents or keystrokes.
Permission denial, silence, unsupported AX attributes, and skipped tests are
failures or limitations, never passes.

| Test | Expected |
|---|---|
| No Accessibility authorization | Doctor reports denial; run exits without hook. |
| AX allowed, input tap unavailable | Tap creation fails; normal keyboard remains usable. |
| Start with regular reader available | Focus of a simple control is spoken by AllAloud. |
| Finder | Move among synthetic files using native keys; focus names/roles follow. |
| TextEdit | Tab to controls; title and focused edit role are available. Optional scoped pilot described below; native acceptance outstanding. |
| Application switching | Command+Tab passes unchanged; new app/window focus announced. |
| Four pilot chords | Focus/title/stop speech/exit; non-pilot chords unaffected. |
| Checkbox / disabled control | State announced where AX provides it. |
| Password field | No password value or typed text enters announcements. |
| Unresponsive app | Reader does not block normal typing; stale focus read disabled after a failed sample. |
| Tap timeout / permission revocation | Tap stays off or reader exits; keyboard remains available. |
| VoiceOver fallback | Switch back using ordinary OS controls; no settings altered. |
| SIGINT / TERM / emergency chord | Reader stops and no hook persists; confirm keyboard works. |

## Current limits

No browser virtual cursor, general editable text support or typing echo,
braille, app integration, native GUI, stable Developer ID-signed bundle
identity, or protected OS surfaces. The native voice catalog and explicit
voice selection passed synthetic native CI at 2458aad1; acoustic quality
and installed voice availability remain machine-specific.
Native control navigation uses the app's own focus behavior (some apps
and macOS keyboard settings do not put every control in the Tab order).
Real audio, AX notification coverage, recovery, secure-input behavior,
and timing are not established until the physical trial. A build or replay
pass does not constitute native accessibility validation.

## Controlled native text and laboratory pilot

Use **only synthetic text** and do not enable debug or speech logs for personal
documents. With the fixture open or a synthetic TextEdit document, launch:

```sh
ALLALOUD_MAC_TEXT_PILOT=1 ./allaloud run --settings ./pilot-settings
```

The same Control+Command+Shift prefix adds comma (character), K (word), I
(line), P (paragraph), S (selected text) and A (continuous read).
Native arrows, Option+Left/Right, Shift selection and delete are never
consumed; only their semantic edit events are sent to the engine when an
eligible text context is available. Typing echo is not implemented. Commands
may be unavailable during an AX read or secure input. Ctrl+C in Terminal
remains independent. Native behavior is unverified.

Fixture lab (requires AX permission; use no personal apps or data):
```sh
open AllAloudValidation.app
pgrep -x AllAloudValidation
./macos-lab --fixture-pid PID
```
Substitute the actual fixture PID, focus the fixture, and navigate its button,
checkbox, text area and secure field. Probe samples for 15 seconds and prints
JSON Lines, structural metadata only, including AX snapshot latency percentiles.
A result of 77 means permission blocked (or unsupported host), not a pass.
The browser fixture is a standalone synthetic HTML page, not proof of browser
navigation. No automated global keyboard injection.

## Automated fixture acceptance
From the repository root (or use the packaged script with the extracted folder
as its argument):
```sh
bash tests/macos/run-fixture-scenario.sh dist/allaloud-macos-arm64
```
The fixture changes only its own controls, with no keyboard injection.
It stops if it loses focus. The probe must observe the button, both checkbox
states, a redacted secure field, caret offsets 0 and 6, and selection 6..10.
A single AX response is not sufficient for a pass. Exit 77 is a permission
block, not acceptance. This is not a speech, real keyboard or user trial.

## Native speech callback smoke (manual, synthetic audio)
From the extracted package run `./macos-lab --speech-smoke`.
It speaks three short synthetic lines, requires start callbacks in order,
then starts a fourth utterance and requests immediate stop. It records
delegate-start and native-idle timing, not microphone-measured audio latency.
Listen to verify the sound; the tool never claims audible acceptance.
No permission request or global keyboard tap is used.

## Bounded native window reading
Control+Command+Shift+B invokes the shared Say Window command. The current
pilot requests a read-only, foreground-window AX walk, limits it to 64
nodes, depth 12 and a 600 ms traversal budget (individual AX calls are
bounded separately), and rejects stale or incomplete results. Editable
content and secure-field descendants are never included. Unknown controls
may be omitted from speech; complex windows may exceed the pilot budget.
The fixture scenario now requires a successful bounded walk with button,
checkbox and edit roles. This is not an object cursor or native activation.


## Rust native keyboard tap lifecycle

Run `./macos-lab --tap-smoke` to check permission-gated creation, servicing
and teardown of a listen-only CGEvent tap. It examines no event contents,
does not suppress or post keys, and reports status only. Exit 77 means
permissions are blocked. This is not interactive acceptance: separately
verify command chords, ordinary Tab and typing, secure input, key pairing,
emergency exit, and VoiceOver coexistence on a physical Mac.


## Opt-in Rust speech backend

The default remains the proven native Objective-C synthesizer bridge.
Compare it with the Rust AVFAudio pilot on identical synthetic text:
```sh
./macos-lab --speech-smoke
ALLALOUD_MAC_RUST_SPEECH=1 ./macos-lab --speech-smoke
```
The pilot is opt-in and uses the same shared queue and marked speech API.
Both runs must report ordered start markers 1, 2, 3 and successful
interruption of marker 4. Callback timings are not acoustic measurements.
Native errors stop the experimental reader rather than silently switching
backends. Keep your normal reader available. Voice enumeration and explicit
selection have passed native synthetic tests; real audible output and
coexistence remain unverified. See the handoff for exact pause/resume evidence.

## W0 pilot follow-up qualification

The archive now contains BUILD-INFO.txt with the build SHA, system and Mach-O
minimum OS metadata. It remains ad-hoc signed and portable; do not assume
macOS 14 or Intel support from the package name. The automated fixture now
requires selected emoji and Hebrew word observations as well as prior cases.
The explicit automated fixture scenario also attempts one AXPress on its
uniquely identified, focused synthetic checkbox after prior assertions pass.
It checks the resulting checked state and an independent AppKit action journal.
It never posts keyboard events or enables actions in ordinary applications.
Run both speech-smoke commands; voice_catalog and explicit_voice_selected
report catalog availability and requested identifier, not actual audible voice
quality. An unavailable named voice is BLOCKED separately. The invalid voice
must be rejected. Report actual sound, pause/resume, stop and recovery separately.
Keep VoiceOver available throughout. Record OS/build, layout, app version, output
route, SHA and exact task outcome; the native callback timings are not acoustic
measurements. See docs/allaloud/macos-pilot-handoff.md in the source branch.

## Subsequent native pilot package and regression procedure

The development archive also contains AllAloudPilot.app and START-PILOT.command.
The bundle has the provisional identifier org.allaloud.reader.pilot and an
ad-hoc signature; it is not Developer ID signed or notarized. The bundle's
CLI requires explicit arguments. Launch the command script in Terminal, run
read-only diagnostics, and type START only when ready. Keep VoiceOver available
and use Control+C in that Terminal as an independent stop. If macOS blocks
launch, do not disable security protections; build from source or stop.

The fixture includes a wrapped synthetic line with an independent AppKit
layout oracle, and an oversized synthetic document. Full TextContext acquisition
must refuse the oversized document before AXValue or full AXStringForRange.
The lab separately probes a bounded native line via parameterized AX APIs.
An unsupported optional provider capability is reported separately, not as a
PASS. The package does not claim runtime large-document text navigation.

For both speech backends run the synthetic controls acceptance:
    ./macos-lab --speech-controls
    ALLALOUD_MAC_RUST_SPEECH=1 ./macos-lab --speech-controls

These verify actual native pause/resume state and ordered marks, not acoustics.
Run only with synthetic speech and an independent recovery reader available.
Record audio onset/cessation and coexistence separately on the physical Mac.
