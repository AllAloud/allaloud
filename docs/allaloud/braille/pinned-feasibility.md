# W0 follow-up: pinned translation and routing feasibility (2026-12-04)

This is research-only, not implementation. Exact upstream tags resolved using git ls-remote:
- Liblouis v3.40.0 peeled commit de59b54672b1e498a39ae3ca64cc24ec4af9667e.
- louis-rs v0.4.1 peeled commit 093e5adc592838ef5ece647e0a08a3038718020d.
- No upstream checkout, binary installation, cargo build or resource redistribution.

## Table closure inventory

Ran the independently written bounded audit-table-closure.py on aiserver. It fetched 22 selected roots (including unicode.dis) and their ordinary include closure: 53 unique files / 1,104,340 bytes. The CSV records file paths, SHA256, sizes, includes, metadata, copyright notices and preliminary license-header classifications. 51 files have a recognizable LGPL header; two generated German pattern dictionaries have no recognized license header. No resource text was retained. The inventory is reproducible from immutable commit URLs and is a preliminary documentary audit, not a legal clearance or table compiler. Nonstandard include syntax, build-generated inputs, display-table selection, package-level license and provenance require final review. Every row is REVIEW REQUIRED.

| Root | Direction metadata / observation | Closure count and blocker |
|---|---|---|
| UEB grade 1 / grade 2 | literary; mode and reverse independently qualify | 8 / 9; no unresolved header heuristic |
| US / GB computer | separate tables | 3 / 2 |
| Israeli Hebrew literary | explicitly forward only; Hebrew, Arabic, English | 8; reverse NOT qualified |
| Hebrew computer | 8-dot, no direction metadata | 3; reverse verify separately |
| Russian literary / detailed | both | 10 / 11 |
| Russian computer | separate 8-dot | 3 |
| German grade 0 | forward | 11 |
| German grade 1 / grade 2 | forward | 14 / 15; respective generated de-g1-core-patterns.dic / de-g2-core-patterns.dic have no recognized license notice |
| German computer | separate | 2 |
| French literary 6-dot / contracted | both | 9 / 10 |
| French computer | 8-dot | 5 |
| Spanish Es-Es-G0.utb | computer, both; LGPL-3.0-or-later header | 3; separate license obligations |
| Spanish literary g1 / g2 | g1 direction unspecified, g2 forward | 7 / 8 |
| Italian it-it-comp6.utb | despite filename, literary 6-dot, both; Monza code | 6 |
| Italian it-it-comp8.utb | computer 8-dot, both | 5 |

Pinned metadata corrects previous assumptions. Direction=forward does not prove reverse translation impossible; it is a reason to withhold a reverse support claim until separately qualified. No automatic use of literary table for text input. Spanish grade 0 historical filename is computer Braille. Hebrew alef+unpointed bet maps to 1,1236, not 1,12: corrected independently authored fixture; bet with dagesh maps to 12. Source: https://www.blindscholar.com/hebrew-braille/ and cross-check of pinned table. German generated resources must have original-source/license provenance established before bundling; exclude their closures until resolved. No production allowlist approved.

## Rust beta: actual release pin and limitations

Pinned Cargo.toml: version 0.4.1, edition 2024, LGPL-2.1-or-later, five direct normal dependencies (thiserror, search_path, enumset, log, smallvec). This is not transitive license clearance. C API lives separately, not ABI-compatible with legacy lou_*. Upstream parity report at the pinned release uses a different measured Rust commit f862ab6 and C commit d19d8c0b plus five PRs. It reports 2,240,353 assertions, 99.4% pass, 826 unexpected failures, about 0.5% expected failures, three position mismatches across tested positions, and approximately 50 unexecuted blocks. Hyphenation and display test modes were not run. Do not convert that headline into 99.4% AllAloud routing correctness or assert measurements at our pinned pair. Upstream report identifies Russian alphabet-mode failures, German detailed numeric/quotation reverse failures, and backward capital-passage limitations. C 3.40 release fixes capitals back-translation and several unsafe memory cases; our comparison must use exact current pins, not older benchmark commits.

Upstream performance note identifies costly long-input translation and separate compile/translate benchmark groups. Its own post-fix German forward workload is around 14 microseconds per character, not an AllAloud measurement or universal bound. A 4k-character run at that rate would already take ~56 ms before viewport, helper, transport and scheduling; consequently 16 KiB is a memory ceiling, not a latency-friendly work unit. Begin with a bounded paragraph/line policy plus context, precompile/cache only approved table sets and measure tail latency on all intended languages. Do not split contractions arbitrarily, do not convert incomplete source into claimed complete translation. Hyphenation functionality and custom display mapping differ between engines; explicit Unicode dot encoding for shared frames. Thread safety, actual resident memory, helper process overhead and native target compilation remain untested.

Sources:
- https://github.com/liblouis/louis-rs/blob/093e5adc592838ef5ece647e0a08a3038718020d/Cargo.toml
- https://github.com/liblouis/louis-rs/blob/093e5adc592838ef5ece647e0a08a3038718020d/doc/Liblouis_Parity.md
- https://github.com/liblouis/louis-rs/blob/093e5adc592838ef5ece647e0a08a3038718020d/doc/Translation_Performance.md
- https://liblouis.io/liblouis/2026/12/01/liblouis-release-3.40.0.html
- https://github.com/liblouis/liblouis/tree/de59b54672b1e498a39ae3ca64cc24ec4af9667e/tables

## Device acknowledgement: why a host-only epoch is insufficient

Apple's public HID Braille reference describes output cell reports and input router button states, including down/up and descriptor-defined button index. Its documented report layout has no application frame identifier or physical acknowledgement field. This does not exclude device-specific extensions, but generic HID alone provides no demonstrated way to bind a router press to a frame actually felt by a user. BrlAPI writeDots returns success/error, and protocol key packets carry key codes, not AllAloud frame identity. Client or transport-level acknowledgements are not independent physical evidence.

Counterexample: A displayed, host submits B, device asynchronously changes cells. In history H1 user presses router on A before B is raised; in H2 presses same router on B afterward. If report is buffered until after host write returns, both histories may yield identical host observations. Assigning B's ID at input receipt could target an unrelated text position even when document and text revision remain unchanged. Flushing local queues, delaying a fixed interval, requiring fresh down/up, or stamping monotonic time helps some races but does not prove ordering across firmware. No general safe inference from transport completion.

D0 review options:
1. Strict current contract (recommended default): output and non-position-dependent pan/navigation on qualified devices; routing only on transport with documented/tested frame correlation. G4 remains blocked where routing required and unsupported.
2. Candidate protocol-specific evidence refinement: only after real device testing, consider a distinct DeviceCommitted evidence type with explicitly documented device guarantee and verified input ordering, not named physical tactile observation. No generic timeout heuristic. Review exact counterexample and independently verify stale key rejection before approval.
3. Optional accessibility workflow for uncorrelated devices: route key may request a non-mutating preview or explicit refresh; independent shared navigation commands remain available. Do not present preview as exact native caret routing. An explicit second confirmed command must be freshly scoped and independently validated; no silent double-press workaround.

No normative contract changed by these proposals. Use F6-33 to show why write-success-only routing is forbidden. Sources: https://developer.apple.com/documentation/accessibility/braille-hid-reference-for-connecting-to-apple-platforms ; https://brltty.app/doc/BrlAPIref/group__brlapi__write.html ; https://brltty.app/doc/Manual-BrlAPI/English/BrlAPI-7.html

## W4 exact experiment sequence

1. Select pinned table closure after licensing review; explicit search path, no ambient fallback. Record exact engine, table closure, build flags, architecture and library version.
2. Verify Unicode scalar / C widechar / UTF16 / byte positions and actual mapping semantics with F6-01–34. Compare forward, back, maps, cursor and emphasis separately. Reject ambiguous mappings, do not treat output match as routing pass. Use independent goldens, report expected failures and unexecuted cases separately.
3. Measure cold initialization and warm translation at 20,40,80,256,1024,4096 characters, mixed scripts, long context, forward/back; at least 1000 warmed iterations and 30 cold process starts per representative workload. Compare C shared-library and Rust helper round-trip with same pins and machine. Report p50/p95/p99, peak RSS, cache and timeouts. No actual numbers in W0.
4. Exercise typed helper IPC with bounded frame and strict table ID, separate cancellation, process exit, no protected payload or logging, and restart budget. No dependency/production adoption until owner approval.
5. First physical device: verify descriptor, exact OS and firmware, write/ack/input semantics and external tactile observation. Route only after correlation gate. Evaluate manual handover and speech-independent recovery.

This closes the low-cost documentary pinned-table audit, not distribution clearance, execution benchmarks, physical qualification or legal review. No translator was installed on aiserver (lou_translate/louis absent and no liblouis in ldconfig cache). Respect assignment boundary; W4 owns actual production integration and executable fixture qualification.
