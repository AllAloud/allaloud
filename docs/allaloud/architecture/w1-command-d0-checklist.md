# W1-COMMAND — integration checklist for D0

Production candidate: c0504c40a3f3b1edd154a76ad3b397748cc5335b.
This document is part of the evidence-only handoff. It does not authorize
production interception, and the OpenSpec cross-platform change stays open.

Canonical package ownership and the binding alias crosswalk are recorded in
[native-parallel-baseline.md](native-parallel-baseline.md). The generated
qualified inventory retains its original labels for evidence provenance.

## Integration boundary

- Integrate the exact production commit, plus documentation-only evidence,
  on D0's integration branch; compare any intervening C0/C1/W2 changes.
  Shared semantic types, input ownership, original authority, command lane,
  terminal accounting, native request IDs and output-origin interfaces are
  frozen for this wave. Coordinate incompatible changes through D0.
- Use one engine/reducer and C1 registry; no per-platform semantic dispatcher.
  Freeze the canonical handoff and inventory before native adapters branch.
- Activate only a deliberately selected, separately qualified mode.
  Passive is the default migration path. DetachedFixture is qualification
  only. TypedFocus is a gated partial role/name, explicit activation and
  local bypass route. Legacy is a separate rollback path, not a fallback
  inside typed interception.
- Do not promote live document, text, object/review, help or output policy
  routes until their listed contracts and tests are satisfied.
- Re-run applicable exact integration-SHA checks after combining changes;
  W1's branch evidence cannot certify a different integration revision.

## Candidate profile coverage

The machine-readable [profile coverage evidence](evidence/w1-command/c0504c40-profile-coverage.json)
lists every unbound entry, bound-but-deferred entry, and actual resolution
conflict check. It is derived from the compiled inventory, not hand-counted.

| Profile | Bound IDs | Detached document/mode/status | Gated scalar/local | Deferred bound | Unbound |
| --- | ---: | ---: | ---: | ---: | ---: |
| Compatibility desktop | 181 | 89 | 2 | 90 | 106 |
| Compatibility laptop | 189 | 94 | 2 | 93 | 98 |
| NVDA-style desktop candidate | 68 | 54 | 2 | 12 | 219 |
| NVDA-style laptop candidate | 68 | 54 | 2 | 12 | 219 |
| Mac-native candidate | 68 | 54 | 2 | 12 | 219 |

No candidate supplies a default Activate binding. Explicit user binding and
independent capability attestation are required. No duplicate resolved
logical gesture exists within the exported mode/profile maps. This says
nothing about physical conflicts: native agents must qualify reader-modifier
mapping, standalone Caps/Insert behavior, external keyboards, system and
incumbent-reader shortcuts, input sources and IME. The Mac candidate's
logical Insert is not a physical Mac key requirement; Fn/Home/End/Page
and F-key/media mappings are unqualified. Windows laptop normalization
does not prove CapsLock delivery. Do not use a candidate mapping as
evidence that a native shortcut can be suppressed.

## Acceptance responsibility

| Case | Portable evidence | Native or other remaining dependency |
| --- | --- | --- |
| KEY-01 / PROFILE | Stable semantic registry, conflict rejection, context precedence, inherited equivalence, preview and candidate coverage | Accessible interactive help/editing, immutable native emergency control, actual shortcut conflicts, laptop/external hardware, all source obligations |
| KEY-02 | Reservation invisibility, pair ownership, repeats, saturation, before/after commitment invalidation | Native suppression and application delivery, missed release, device/side distinction |
| KEY-03 | Fail-open uncertain/IME/edit/protected context | Actual AltGr, dead keys, committed CJK and Hebrew/English text, privacy assertions |
| KEY-04 | No active pointer/touch route | Dedicated capability/consent and native pointer/alternate gesture evidence; no pass claimed |
| KEY-05 | Independent stop, sleep/bypass, stalled reducer and native request accounting | Physical hook removal, incumbent coexistence, real provider failure and modality cancellation |
| KEY-CTX | Original authority, profile/output/document/witness revocation, ordinary resync | Independent native capture and context classification on each provider |
| ADDR | Synthetic context invalidation and fail-open printable input | Real Edge/Chrome h123 delivery and return-to-heading after live browse qualification |

W1-WINDOWS, W1-MAC and W1-LINUX must own native acquisition, pairing,
dispatch, recovery and physical tests in their respective paths.
W2-OUTPUT must own origin-fenced output, callbacks and acoustic/tactile
qualification. W3-TEXT and W3-WEB own the scoped range/document
integration needed for live navigation. The inventory records the exact
route-specific dependency, not a blanket implementation exemption.

## Rollback

Stop new capture and old output independently. Confirm physical release
and removal before selecting the old qualified configuration or remaining
passive. Do not resurrect a retired session, reuse old native identities,
retry unknown native effects, or leave legacy and typed hooks active
together. If ownership or output cancellation cannot be independently
verified, remain passive and preserve the incumbent reader. Actual
physical emergency and recovery timing remains a native gate.

See [final evidence](w1-command-final-evidence.md) for the exact hosted
checks and any infrastructure blocker. Do not infer a missing check's
success from an earlier SHA or another OS.
