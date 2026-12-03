# Braille technology decision — W0-BRL-DESIGN, 2026-12-04

Status: documentary feasibility, no code or hardware qualification. Baseline cea495c8e0d42f07c09f27cb0b7d9a5c19b53589. Sources are public documentation, not competitor code. D0 and founder approval required before dependency adoption.

## Feasibility recommendation and accepted boundary
The original W0 research hypothesis favored louis-rs for long-term evaluation and Liblouis C 3.40 as a reference. D0 accepts both as competing candidates, with neither selected as a production dependency or automatic fallback. W4 must compare both pinned implementations before proposing a selection; keep a narrow asynchronous adapter. The official 1 Dec 2026 release announces C maintenance through Nov 2027, then Rust successor only [1]. The 18 Nov 0.4 beta claims 99.4% of ~2.2M forward/back assertions, not routing parity or independent testing [2]. 0.4.1 is referenced by louis-capi 0.1.0 (24 Nov); the latter is a different C API, not a drop-in lou_* ABI [3]. Do not assume LGPL Rust static linking satisfies redistribution obligations. Prefer an optional separately installed or separately distributed replaceable translation helper, subject to review; compare in-process replaceable C shared library against helper. No per-frame process launch. Never build our own contracted engine. If no approved translator is available, report unavailable and preserve speech; optional explicitly labeled raw Unicode Braille passthrough is not translation.

First hardware path: descriptor-driven USB HID Braille usage page 0x41 using a narrow native adapter or MIT hidapi-rs with BSD HIDAPI option; Linux additionally evaluate client access to independently installed BRLTTY via BrlAPI. BLE HOGP and vendor transports are second-stage separate claims. No automatic takeover, no services installed by reader. If routing cannot be tied to current acknowledged frame, do not enable routing; full output-only qualification can be useful but cannot pass G4.

## Competitive functional matrix
D=documented; ?=not established in sources, not absence; limited=specified scope. Sources [4–10]. No hands-on tests.

| Capability | JAWS | NVDA | VoiceOver Mac | Narrator | Orca | BRLTTY |
|---|---|---|---|---|---|---|
| Refreshable output / speech off | D | D | D | D | D | D (console) |
| Literary contracted/uncontracted | D | D | D | D | D | D |
| Computer braille | D | D | D (8-dot) | D | D | D |
| Focus and review/tether | D cursor modes | D focus/review/auto | D VO cursor | D scan/navigation | D flat review | D screen/window |
| Routing, pan | D | D | D | D | D | D |
| Auto advance | ? | D | D | ? | ? | ? |
| Braille keyboard text | D | D | D | D supported displays | ? | D device-specific |
| Status cells | D | ? | D | ? | ? | D device-specific |
| Selection / attributes | D | D | D | ? | D | D |
| Cursor style | D | D | D | ? | D | D |
| Multi-line | D Dot Pad ARM documented | ? | ? Mac | ? | ? | ? |
| App-specific presentation | D app settings | D profiles | D activities/context | ? | D app preferences | console-specific |
| Separate language/table input/output | D | D | D | D language/settings | D contraction table, input ? | D tables |
| Discovery and reconnect | D device selection; recovery ? | D automatic discovery; recovery per device | D supported devices; recovery ? | D configured USB/serial, no Bluetooth per guide | via BRLTTY | D configured drivers |
| Multiple displays | ? | ? | D mirrored | ? | ? | ? |
| Tactile transient messages | D | D | D | D | D | D |

Daily core: independent focus/review, pan, cursor/selection, routing, separate tables, stable ownership and reconnect, tactile-only feedback, accessible configuration. Professional next: safe chord/text entry, mixed language, attributes, status cells and messages, configurable bindings, auto-scroll and app policy. Advanced: multiline/graphics/touch, math, multiple active displays and study mode; retain canonical deferrals; no inferred support from competitor documentation.

## Translation candidates
| Candidate | Function and integration | Licensing/packaging | Decision |
|---|---|---|---|
| Liblouis C 3.40 | Offline contracted/uncontracted and reverse, lou_translate/lou_backTranslate mappings, many tables; inspect lou_charSize and ABI, input/output index units; serialize calls, table changes and cleanup on one owner (thread safety not assumed) | LGPL-2.1-or-later core; individual tables/programs may differ; DLL/so/dylib; build and sign native x64/ARM64 Windows, macOS arm64, Linux independently | Reference/fallback; no binary tested |
| louis-rs >=0.4 beta | Native Rust, same tables, modes at cursor, forward/back and position data; API and reported position mismatches require per-table checks; table compilation/cache costs unknown | LGPL-2.1 repository, verify exact crate/SPDX and transitive resources; normal Rust static linkage triggers review; helper isolates crash/latency and permits replacement; no actual cross-target build verified | Preferred candidate contingent on mapping, correctness, licensing and perf |
| louis-sys/louis ecosystem (liblouis crate 0.4.1) | Public wrapper advertises serialized/thread-safe access, generated bindings, BRLTTY integration; check whether exposes both maps and standalone operation, widechar handling and maintained release | Binding license and exact dependency/build script audit still required; documented Linux native dependencies; Windows ARM64/macOS not established | Evaluate only narrow FFI if wrapper fails; no mandatory BrlAPI coupling |
| Permissive alternatives | No maintained permissive general contracted multilingual bidirectional engine with source mapping established by this search; Unicode cells / simple alphabet maps are not equivalent | Do not use unverified package or tables | Reject as production replacement absent evidence |
| OS facility | VoiceOver/Narrator expose user configuration, no public general translation+mapping API established for third-party reader; Linux separately installed Liblouis | Proprietary OS terms or separate package license; no redistributable OS code | Not shared engine; investigate documented APIs only |

Correctness is a gate, not a ranking based on implementation language. Compare independent golden vectors and C/Rust differential output **and** mappings; never auto-fallback mid-frame (table/generation change invalidates routing). Test cold compilation, warm translation, RSS, cache limits, contention, cancellation and target builds; unknown numerical costs and thread safety require measurement. All targets listed above are candidates, not proven. Pin engine/table closure digest and release ID. No system installs or downloads in W0.

## Language plan
Select via table metadata rather than guessing filenames; pin exact file and every include before shipping. Source [1,11,12]. Each row needs both forward and backward qualification independently; round trip is not a correctness oracle because contractions lose distinctions.
| Locale | Candidate code / coverage | Independent checks |
|---|---|---|
| en | UEB grade 1/2; separate US/UK computer eight-dot as selected | caps, numeric mode, whole-word contraction, caret expansion, punctuation |
| he | modern Israeli Hebrew, separate Biblical conventions; mixed Hebrew/Arabic/English per public code | שלום, אב 12 AB, niqqud, logical vs tactile order, final letters, reverse language ambiguity |
| ru | Russian literary and capitals variant; computer table if approved | Привет, Ёж, mixed Latin uppercase |
| de | German basic/full/contracted and computer candidates | Grüße, Straße, numeric apostrophe |
| fr | French unified literary and contracted candidates | été, œuf, accents, apostrophe |
| es | CBE grade 0/1/2 updated 3.40 | niño, ¿Qué?, accented capitals, numeric signs |
| it | Italian literary/computer candidates | città, perché, apostrophe |
| mixed/unknown | per-run explicit language or user override; default chosen table; no guessing from script alone | emoji, combining marks, unknown symbols, bounded visible escape/non-routable |

Full language table inventory and per-include license audit are W4 packaging blockers: no individual table is certified for redistribution here. Table metadata may be wrong/incomplete. Keep text in logical provider order, no automatic physical mirroring for RTL; test with Hebrew readers, record chosen tactile reading convention separately. Translate language runs with explicitly bounded context, retain grapheme mapping across separators; do not normalize silently. Math code and tactile graphics require separate approval, no plain flattening marketed as math. No external inference service.

## Licensing register
Apache core remains unchanged. LGPL components can potentially interoperate with Apache application under component-specific obligations; this is engineering analysis, not legal advice.
| Component | Observed terms / risk | Required gate |
|---|---|---|
| Liblouis library | LGPL-2.1+ [11]; manual separately LGPL-3+; tools/resources not assumed identical | exact source, license notices, source availability and user relinking/replacement rights; verify shared-library mechanism |
| louis-rs | LGPL-2.1 shown in repo [13] | verify version/or-later wording, dependencies, build and relinking; prefer separate replaceable helper with explicit IPC |
| tables/includes | mixed author terms [11,12], unknown closure | allowlist each file+include, license text, copyright, modification notices, source delivery; reject unknown/restricted |
| hidapi-rs / HIDAPI | MIT wrapper; C code choice BSD/original or GPL-3.0 [14,15] | record BSD option and retain notices; validate backend dependencies |
| btleplug | BSD-3-Clause with MIT/Apache and BSD portions [16] | BLE central only; verify dependency graph, platform permissions |
| BRLTTY/BrlAPI | official download identifies LGPL; verify pinned source files, client library and optional components separately [9,17] | separately installed service, client API with independent ownership; no driver source copying; review direct linking or IPC and redistribution |
| OS APIs | public API, proprietary OS runtime terms | no private SDK copying; platform permission/entitlement review |
| vendor SDK/protocol | varied, often proprietary/unknown | public docs only; no NDA or redistributable binary assumption |
| competitor implementations | GPL/other/proprietary | no code copying, public behavioral facts only |

Separate process is not automatic license exemption; consult counsel on actual distribution and interaction, not merely transport boundary. Do not adopt GPL-only code into Apache-only distribution. Founder decision on helper distribution vs user-provided translator and whether weak copyleft dependencies acceptable; no license change proposed.

## Transport candidates
| Path | Benefits | Risks / gate |
|---|---|---|
| USB HID Braille 0x41 [18] | standardized cells/router/button usages; OS HID stack, no custom driver ideally; native parser validates report descriptors | firmware/report variations, OS ownership/permissions, no universal per-frame tactile ack; exact descriptor/length/cell mapping; no arbitrary HID access |
| HIDAPI / Rust wrapper [14,15] | Windows HID, macOS IOHID, Linux hidraw/libusb; USB and OS-exposed Bluetooth HID | bounded timeout read or dedicated owner, write may block, descriptor access/backend differences, Windows ARM64 build required |
| BT Classic HID / serial | OS paired HID or documented serial protocol | no btleplug Classic support; OS exposes only supported collections; explicit user pairing and release; never assume USB format |
| BLE HID over GATT [19] | standard profile, potentially host HID handled by OS | OS may reserve HID service; vendor GATT only via public docs, notifications and writes independently bounded; ATT response not tactile proof |
| btleplug / bluest / bluer | cross-platform BLE central; bluer Linux BlueZ only | backend/permission and native arch checks; no direct evidence of usable Braille HID on all OS; do not add until need |
| BrlAPI [17] | broad existing device coverage, tty ownership, write and key events; Linux first | separate daemon and auth; tty focus/Wayland semantics, display may be busy, write not tactile confirmation, raw/suspend modes not default |
| Windows HID / Narrator | HidP parser, native read/write, optional Narrator Braille package and driver selection [8,20] | Narrator guide explicitly USB/serial, no Bluetooth; no public reusable Narrator transport established; don't change driver binding automatically; x64/ARM64 separately |
| macOS IOHIDManager / CoreBluetooth | public native discovery and I/O; OS paired devices | Bluetooth permission, possible exclusive VoiceOver ownership, sandbox/signing, native owner threading; no private VoiceOver API |
| Linux hidraw/udev/BlueZ | direct HID, evented I/O, local access | distro rules/access groups; no chmod-all, no automatic service disable; BrlAPI preferred when service owns device |
| Vendor SDK | coverage for legacy devices not standard HID | public protocol and license only, model/firmware gate; no private protocol or purchase |

No transport latency or reliable hardware ack established by reading docs. For each actual transport record report semantics, permission, install, callback/thread affinity, outstanding ops, disconnect and ownership. One writer per connection; separate bounded read/control lane where native API permits. If transport blocks, retain charged worker until return or isolated helper exit; never spawn unlimited replacements.

## Hardware qualification candidates (not tested)
Order assumes loan/access and descriptor verification; cost classes relative, not price quotes. Manufacturer docs and NVDA support lists [4,21]. Every cell count/firmware/transport/OS combination starts NOT RUN.
| Candidate | Class | Documented candidate path / questions | Priority |
|---|---|---|---|
| HumanWare Brailliant BI 20X | portable 20, Perkins | USB/Bluetooth; verify actual standard HID mode, router/ack | 1 loan |
| HumanWare BI 40X | professional 40 | USB/Bluetooth; shared family but separate descriptor | 1 loan |
| Orbit Reader 20/40 | affordable 20 / larger 40 | USB HID option documented by NVDA; confirm standard page vs legacy HID, routing availability model-specific | 1/2 |
| Freedom Scientific Focus 40 Blue | professional 40 | USB/Bluetooth; vendor driver/firmware and ARM64 gate | 2 |
| APH Mantis Q40 | 40 QWERTY input | USB/Bluetooth; separate typing behavior, no Perkins assumption | 2 |
| HIMS Braille Edge 40 / BrailleSense | 40 / notetaker | documented incumbent compatibility; public protocol or BrlAPI route | 2 |
| Help Tech Active Braille | 40 touch-assisted | incumbent compatibility; vendor route, touch deferred | 3 |
| Eurobraille Esys / b.note | portable/pro 40 variant | exact model/firmware and publicly documented transport needed | 3 |
| HumanWare B 80 / Focus 80 | desktop 80 | large viewport, status cells, legacy drivers | 3 |
| Dot Pad / APH Monarch | multiline/graphics | distinct layout/protocol; no assumptions, deferred gate | deferred |

Do not assert a device implements standard 0x41 solely because it is HID. Prefer one physically available standard device with routing keys, plus another 20/40-cell family; low-price model without routing cannot be sole routing qualification unit. Founder approval before acquisition/outreach. For each lab row record loan availability, exact cost quote if procurement considered, firmware, descriptors (public/synthetic only), native arch, actual ack capability, permissions, handover and observed tactile result. No hardware tested.

## Public references (accessed 2026-12-04)
1. https://liblouis.io/liblouis/2026/12/01/liblouis-release-3.40.0.html
2. https://liblouis.io/louis-rs/2026/11/18/louis-rs-release-0.4.0.html
3. https://docs.rs/crate/louis-capi/latest
4. https://api.nvaccess.org/documentation/userGuide.html
5. https://support.freedomscientific.com/teachers/lessons/8.6.1_Transcript-ConfiguringPlacementOfStatusCellsOnTheFocus.htm ; https://support.freedomscientific.com/teachers/lessons/8.7_BrailleStudyMode.htm ; https://support.freedomscientific.com/Downloads/JAWS/JAWSWhatsNew?version=2026
6. https://support.apple.com/en-lamr/guide/voiceover/vo15607/10/mac/26
7. https://gnome.pages.gitlab.gnome.org/orca/help/preferences_braille.html ; https://gnome.pages.gitlab.gnome.org/orca/help/commands_braille.html
8. https://support.microsoft.com/en-us/accessibility/windows/narrator/chapter-8-using-narrator-with-braille
9. https://brltty.app/ ; https://brltty.app/download.html
10. https://www.apple.com/ca/voiceover/info/guide/_1129.html (older behavior; confirm current Mac)
11. https://github.com/liblouis/liblouis ; https://liblouis.io/documentation/liblouis/ ; https://github.com/liblouis/liblouis/wiki/Licensing-of-liblouis-tables
12. https://liblouis.io/braille-specs/hebrew/
13. https://github.com/liblouis/louis-rs ; https://docs.rs/crate/liblouis/latest ; https://docs.rs/crate/louis-rs/latest/source/CHANGELOG.md
14. https://github.com/ruabmbua/hidapi-rs
15. https://github.com/libusb/hidapi/blob/master/LICENSE.txt
16. https://github.com/deviceplug/btleplug
17. https://brltty.app/doc/Manual-BrlAPI/English/BrlAPI-2.html ; https://brltty.app/doc/Manual-BrlAPI/English/BrlAPI-5.html
18. https://www.usb.org/hid (HID Usage Tables, Braille Display Page 0x41)
19. https://www.bluetooth.com/specifications/specs/hid-over-gatt-profile-hogp/
20. https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/hid-api
21. https://www.humanware.com/en-usa/support/brailliant-bi-20x/ ; https://www.humanware.com/en-usa/support/brailliant-bi-40x/
22. https://github.com/LeonarddeR/oxidizedBraille (experimental NVDA adoption, not parity proof)

## Supplement: concrete table and transport evidence

The upstream table licensing wiki was edited in 2021, so its entries are **historical candidate evidence**, not a current release bill of materials. It identifies the following top-level files as LGPL-2.1-or-later except where noted:
| Locale | Candidate filenames from upstream inventory | Caveat |
|---|---|---|
| English | en-ueb-g1.ctb, en-ueb-g2.ctb, en-us-comp8.ctb, en-gb-comp8.ctb | UEB vs computer separate modes; include closure |
| Hebrew | he-IL.utb, he-IL-comp8.utb | modern Israeli code; independently test vowels and direction |
| Russian | ru-litbrl.ctb, ru-litbrl-detailed.utb, ru-compbrl.ctb, ru-ru-g1.ctb | verify current capitalization variant metadata |
| German | de-g1.ctb, de-g2.ctb and corresponding core includes | verify basic grade and computer tables separately |
| French | fr-bfu-comp6.utb, fr-bfu-comp8.utb, fr-bfu-g2.ctb | confirm literary uncontracted mode and locale |
| Spanish | es-g1.ctb, es-g2.ctb; historical Es-Es-G0.utb LGPL-3+ | verify modern 3.40 grade-0 name and licenses |
| Italian | it-it-comp6.utb, it-it-comp8.utb | Italian literary mode must be confirmed by metadata, not inferred from computer filename |

The same wiki reports historical unknown licensing on several hyphenation dictionaries (including en_US, de_DE, es_ES, fr_FR, it_IT, ru). Treat every transitive include/dictionary as independent evidence, do not bundle wholesale. W4 should fetch only pinned official release artifacts, calculate hashes, traverse include directives with cycle/depth/path bounds, verify file headers and provenance (including generated files), and produce a manifest: release, path, role, sha256, SPDX/license-text path, copyright, includes, approved distribution status. Unknown license blocks distribution, not optional user-supplied separately installed resources. No resources copied here.

Rust position APIs have explicit directional names: upstream changelog describes TranslationResult.output_positions (input character -> output cell), input_positions (output -> input), cursor_pos, composed over pipeline stages; position mismatches reported separately from translation failures. louis-capi 0.1.0 docs specify character positions rather than bytes and distinct UTF-8 output byte length. This reinforces mandatory independent mapping tests and explicit coordinate conversion. C API is available but not compatible with legacy lou_* ABI. Sources: https://docs.rs/crate/louis-rs/latest/source/CHANGELOG.md ; https://docs.rs/louis-capi/latest/louis_capi/index.html

Public API refinement: hidapi-rs exposes bounded caller-provided report descriptor buffer; Windows backend may reconstruct descriptor from preparsed data, so test parsed semantic layout and native HidP as alternative, not assume exact original byte identity. Apple documents IOHIDManager discovery and close; qualify callbacks/ownership on Apple Silicon. Sources: https://docs.rs/hidapi/latest/src/hidapi/lib.rs.html ; https://docs.rs/crate/hidapi/latest/source/etc/hidapi/windows/hid.c ; https://developer.apple.com/documentation/iokit/iohidmanager_h

Manufacturer evidence: Orbit Reader 20 documentation confirms USB/Bluetooth remote mode and Perkins input; do not assume dedicated per-cell routing keys. Eurobraille b.note 40 standard/basic have 40 routing cursors and Perkins keyboard; light variants differ, and Bluetooth is variant-specific. APH Monarch is 10 by 32 cells, listed at US$15,500 on manufacturer page (US list price, not procurement quote); its 320-cell layout exceeds proposed initial 256-cell cap, requiring a separate reviewed multiline budget, not silent clipping. These are manufacturer claims, not qualification. Sources: https://www.orbitresearch.com/products/blindness-products/braille-devices/orbit-reader-20/ ; https://www.eurobraille.com/product/b-note-40/ ; https://www.aph.org/product/monarch/ . JAWS startup wizard documents structured mode, language/input settings, flash messages and word wrap: https://support.freedomscientific.com/teachers/lessons/2.3_StartupWizard-transcript-Navigating.htm .
