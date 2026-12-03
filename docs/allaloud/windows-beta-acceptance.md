# Windows beta manual acceptance (after automated gates)
Use a disposable or snapshotted Windows 11 VM. Keep the usual reader and
an independent stop method available. Test a checksummed portable native
ARM64 or x64 package at a recorded commit. No elevated or secure-desktop
coverage is claimed.

| Area | Procedure | Evidence |
|---|---|---|
| Launch and stop | Start from native folder; verify speech, stop from separate console; repeat startup | No stranded hook or buttons, normal typing |
| Desktop and applications | Explorer, Notepad, Windows Settings, Word and Excel if present | Titles, focus, editing, menus, table/cell reading |
| Browsers | Edge/Chrome, headings, links, controls, forms, dialogs, live text | Correct actions and announcements |
| BlindBase | Windows build, board navigation, move announcement, dialogs and settings | Real integration, no double announcements |
| Coexistence | Keep normal screen reader available; exercise switching and emergency quit | Keyboard recovered, other reader usable |
| Mouse | Click, double click, right click, button lock/unlock, drag; stop while button is locked | Correct target; no stuck synthetic button |
| Privacy | Synthetic protected-field and app-switch exercise only | No protected text in speech or opted-in diagnostics |
| Speech | Standard OneCore/SAPI voices, selected compatible natural SAPI voice, preview, save, restart, rapid interruption and continuous reading | Actual listening and exact selected identity |
| Offline natural voice | Qualify a user-installed reviewed provider; disconnect network before synthetic rendering/listening | No network-dependent synthesis or silent fallback |

Native speech CI already validates selected stock voice PCM rendering
and unknown identity rejection on both architectures. Hosted machines
do not contain the natural adapter or models. Actual natural playback,
offline status, third-party binary provenance and failure containment
remain distinct acceptance items, not implied by a stock PCM pass.
Do not record or share real private content. Manual tests may uncover
defects; this is beta acceptance, not final production certification.

### Owner feedback on cd47f705 (2026-12-03)
Real Parallels natural speech reported working and much better than stock
speech, with slight audible artifacts compared with Windows voice preview.
Exact voice identity and offline playback have not been independently
verified. Two regressions: Edge address bar consumes typing as web quick
keys; chess move announcement can contain unrelated application title and
repeated number. Treat these as input ownership and speech correctness
release gates. Browser shortcuts must pass immediately, including before
focus notification, and background page refreshes must not initiate page
loads/summary speech. Regression tests use synthetic document and chess move
text; no private app source or data is included in public repository.
The specific observed prefix is not yet traced to a particular event.
