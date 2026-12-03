# Application and acceptance roadmap

Every record keys OS build, architecture, application version, provider, reader SHA/profile, task ID, fixture hash, evidence type and pass/fail/blocked/skipped. Advertise task-level support only, not entire application from one passing task. Native tests on Windows x64/ARM64, Mac Apple Silicon (Intel conditional) and Linux X11; Wayland explicitly unsupported until per-compositor qualification. Use synthetic accounts/content, no real purchases or sending messages. Correct target app's accessibility if source is under our control; reader rules only for reproducible provider quirks with version scope and removal criteria.

| Family | Representative tasks | Native qualification |
|---|---|---|
| OS shell | switch apps, dialogs, menus, settings, recover after permission denied | Windows shell/Settings; Finder/System Settings/Dock; Linux desktop |
| Files | create/open/rename/delete synthetic file, selection and list navigation | Explorer/Finder/file manager; verify actual name and selection |
| Browser | headings/links/tables/forms, input address bar, dynamic updates, tabs, live alerts | Edge/Chrome/Firefox where supported, Safari/WebKit Mac; keyboard injection plus foreground guard and event trace |
| Native editors | edit A😀é אב, caret/selection, copy, save; password sentinel | Notepad/TextEdit/GTK/Qt editor; check actual file and no leak |
| Terminal | run harmless echo, navigate output and prompt, interrupt | Windows Terminal/PowerShell, Terminal.app, Linux terminal; no command injection |
| Office | Word read/edit/review comments, Excel cell/formula/header, PowerPoint slide list | Windows and Mac Office separately; verify actual document state |
| iWork | Pages paragraph edit, Numbers row/column, Keynote slide title and reorder | Mac native only, explicitly scope provider |
| VS Code/Electron | open file, editor line, problems list, terminal, tab switch | native Electron fixture + actual VS Code; wrong-document action guard |
| Email/messaging | draft recipient/subject, read thread and live message, cancel send | Outlook/Mail/Thunderbird/chat; no real send |
| PDF | heading/page, selection, read text and annotation where supported | Acrobat/Preview/browser PDF; distinguish image-only/unsupported |
| BlindBase | game list, board/move navigation, notation vs explorer, settings/dialog | corrected app separate JAWS/NVDA/AllAloud sessions; compare hooks/keys and event identities; no diagnosis asserted |
| PIM/notes/media/books | calendar event draft, note edit, media playback/pause, read chapter | versioned tasks P2; licensed test documents only |
| Calls/streamed UI/visual collections | navigate controls and mute, read streamed update once, selection | simulated calls/messages and synthetic accounts; no sensitive log |
| Store/hosted/legacy | inspect item, cancel purchase, remote hosted content, legacy control | P2/P3 explicit non-goals and consent; unsupported never pass |

Native gate tiers: Q0 compilation/lint/unit; Q1 portable semantic/replay (preserve inherited denominator); Q2 native synthetic actual effects on every claimed arch/provider; Q3 real audible/tactile output and faults; Q4 independent blind-user repeat workflows and recovery. Report blocked hardware, permissions, fixture activation, or foreground interference. No skipping assertions to make CI green. Release speech-first preview only with Q0–Q3 essential speech tasks, safe recovery and narrow known scope; daily-use requires Q4; Braille-first requires actual device, routing, input, disconnect/reconnect and independent tactile-user evidence.
