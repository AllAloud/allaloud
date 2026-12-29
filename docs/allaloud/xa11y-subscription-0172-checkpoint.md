# xa11y 0.17.2 subscription admission checkpoint

Base: integration/xa11y-upstream at 811050c2. This change is a registry update and **synthetic-only native public subscription qualification**, not production ordinary-reader activation. Existing Windows reader event capture, keyboard/interception, independent stop, native text and privacy policy are unchanged.

## Registry provenance

Downloaded the five official 0.17.2 crate archives in memory, recomputed SHA-256 and cross-checked the corresponding unyanked sparse registry entries. The normalized package dependency manifests for 0.17.1 and 0.17.2 differ only by exact intra-family version pins. The lock changes only the five family versions/checksums; historical qualification receipts remain unmodified. Registry identity script now requires 0.17.2. No fork or runtime vendoring.

## Why selective admission remains necessary

- Upstream now supports 14 IA2 event types. The public event snapshot contains app PID, optional target, receipt time and subscription-local sequence; it does not expose original native HWND/child ID nor a causal action ID. IA2 state change is unsupported, IA2 insert/delete has direction only, UIA caret/text delta must be re-queried. UIA activity ID is an optional grouping hint, not causal identity.
- Source: [event contract](https://docs.rs/crate/xa11y-core/0.17.2/source/src/event.rs), [IA2 routing](https://docs.rs/crate/xa11y-windows/0.17.2/source/src/ia2/events.rs), [UIA routing](https://docs.rs/crate/xa11y-windows/0.17.2/source/src/event_plan.rs). IA2 excludes document child show/hide routes and suppresses edits on noneditable targets. The current native page partial invalidation relies on original child IDs and noneditable text insert/remove.
- **Privacy blocker**: xa11y IA2 0.17.2 [snapshot](https://docs.rs/crate/xa11y-windows/0.17.2/source/src/ia2/mod.rs) calls get_accValue prior to returning password state (snapshot L629–662), and event dispatch resolves this full snapshot (events.rs L213–217). Post-receipt filtering cannot meet AllAloud's pre-acquisition protected-content rule. Even a previously ordinary app can change focus to sensitive input asynchronously. No broad subscription, inferred window safety, or raw snapshot logging is permitted in the live reader. Existing native guarded capture remains authoritative.
- Per-app subscriptions drop oldest on overflow; the public sequence and drop count identify loss, not causal identity. Native cancellation joins the worker; keep it out of keyboard callbacks and independent recovery. No duplicate production consumers.

## Executable bounded qualification

The new native test obtains its PID exclusively from a fresh, own-child synthetic WinForms process with no personal content. It uses public provider and App::subscribe_with, requests a single window-open class, verifies process identity, contiguous sequence and zero drops, and observes an exact later synthetic child-window title without persisting event payload. Test process alone retires child and subscription. A separate capability test asserts the fourteen IA2 supported/partial event kinds and explicit unsupported state_changed. The hosted Windows checkpoint invokes this opt-in fixture test on x64 and ARM64 under a bounded step timeout. This is not a native IA2 browser test, actual blind listening or an ordinary-reader session. Do not pass arbitrary application PIDs into this qualification seam.

## Next production admission

Preserve the existing native event adapter until we can prove a safe supported upstream metadata-only or pre-read protected-content policy. A possible generic upstream improvement, for owner review only: opt-in subscription snapshot policy with protected/unknown field admission checked before any content acquisition; optionally metadata-only event invalidation with stable source identity and no text/value fields. This would enable independently guarded refetch with explicit generation/owner, unknown effect, disconnect and drop semantics. Do not contact upstream without approval. Once such an API exists, qualify just one event class at a time, route exactly one authority per app/type, invalidate stale/replaced subscription epochs, and compare actual native app output, equal-text independent notifications, latency and independent stop before changing the live reader. Owner-supervised Windows/macOS speech and keyboard verification remains separate. No main merge or release.

## Qualification correction

Hosted run 52447582350 Windows x64 and ARM64 failed the unchanged source ratchet before compilation: a standalone integration test added a second platform cfg site. The fixture is moved under the Windows crate's existing platform gate as a test-only module, retaining all assertions and explicit invocation. The original failure remains recorded; native fixture execution was not reached in that run.
