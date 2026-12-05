# D0 — accepted W1 shared baseline and parallel implementation authorization

Accepted production: c0504c40a3f3b1edd154a76ad3b397748cc5335b.
Accepted final evidence: cbcdd0cf8269c0026100d200d3692b84abd0ba53.
Previous integrated parent: b73de64a265558817ffd4e8a1d5b21a3463df117.
The evidence branch descends directly from that integrated lineage; D0
fast-forwarded without conflict. The published D0 commit adding this record
is the common baseline for all four implementation lanes. No main merge,
archive, release approval or active typed interception authorization.

## Exact verification and evidence

GitHub run 47346011021 attempt 2: head c0504c40, conclusion success, nine
jobs successful (including command stress and ingress soak; earlier successful
jobs carried forward on the same SHA, two canceled Mac jobs rerun). OpenSpec
47346017603 success at same SHA. See w1-command-final-evidence.md and
evidence/w1-command/ for original attempt provenance, metrics and limitations.
Two million command offers, 1,660,000 commitments and exact terminal
inventory, 340,000 passes, peak 64 slots and 53,784 charged bytes.
Ingress soak 1800.009322258 s, 84,688 rounds, 1,355,008 critical events in
order, 84,688 stale pages discarded, 242/256 peak slots, 542,710 peak charged
bytes, zero faults. Synthetic, not native or acoustic qualification.
IA2 12,818/13,414 and AT-SPI 12,549/13,414 history parity, 392 previously
accepted divergences each, zero errors. Reference corpus unchanged.
Fresh D0 checks: exact production tree and workflows/tests/lockfile match
qualified SHA, Braille and Windows lab evidence/tests/workflow unchanged from
b73de64a, 33/33 lab Python tests, strict OpenSpec 29/29, reconciliation,
formatting, whitespace and reference separation passed. Previous integrated
CI 47234828723 and OpenSpec 47234832727 green; native product run 47234838010
red. Dispatch exact new integrated hosted checks separately; no product
gate bypass. No heavyweight local build (about 5.1 GiB free).

## Frozen interfaces and canonical migration ownership

Use w1-command-runtime-handoff.md, command-migration-inventory.json,
w1-command-d0-checklist.md and the four platform/output handoffs.
Keep one semantic command registry, reducer, admission ledger and output
policy. Freeze C0 types, original C1 authority/tickets, InputOwner,
CommandAdmission, profile/lease eligibility, physical pairing decisions,
NativeOwner/NativeBroker, terminal inventory, resync and output-origin
ports. Native adapters may translate OS input and provide native facts,
not implement another semantic route. W2-OUTPUT may propose a narrowly
scoped final publication commit interface with D0 review; no unilateral
changes to frozen shared admission/runtime ports. Shared executable entry
paths (okur/src/{cli,run,lib,main}.rs, shared manifests/lock, shared CI and
layer policy) are D0-owned; platform agents submit reviewable patches and
coordinate before changes. No copy/paste parallel runtime.

Inventory audit: 287 unique semantic commands; 148 detached document,
4 detached status, 3 detached mode, 129 deferred, one scalar focus,
one explicit activation, one local bypass. All 287 physical qualification
statuses not-run. Five logical profile candidates are not OS mappings.
No default Activate binding; explicit binding and independent attestation
required. Passive first; DetachedFixture test-only; TypedFocus gated
partial route only after W2 and native qualification. Legacy is a separate
rollback configuration, never a fallback inside typed interception.

Canonical ownership resolution (binding for all lanes):
- W2-TEXT is historical handoff/inventory terminology for W3-TEXT
  (unify-text-and-review-semantics): native text/range semantics, editing,
  object/review cursor, Unicode and formatting; actual platform range
  acquisition remains with the native adapter owner.
- W2-DOCUMENT is historical terminology for W3-WEB
  (evolve-shared-document-navigation): virtual document identity/revision,
  scoped document objects and traversal. W3-WEB depends on W3-TEXT and
  W1-ARBITRATION; live publication also requires W2-OUTPUT.
- Generic live document identity/revision entries (148 detached routes)
  need W3-WEB and W2-OUTPUT; native text portions also require W3-TEXT.
  The three other detached route classes and every deferred route retain
  their exact eligibility and dependency checks. No new work packages.
- W2-OUTPUT remains output policy, not text or document engine ownership;
  W2-CONFIG owns interactive settings/help, W2-VOICE owns voice provisioning.
  Preserve canonical work-packages.csv and dependency DAG. The compiled
  inventory, localization allowlist and historical evidence retain their
  exact qualified bytes (97 W2-TEXT-tagged and 48 W2-DOCUMENT-tagged rows).
  This explicit canonical crosswalk supersedes those labels for planning;
  any future regenerated label change must be separately qualified.

## Four authorized parallel lanes

| Lane / canonical change | Exclusive implementation paths | Shared boundary |
|---|---|---|
| W1-WINDOWS / stabilize-windows-baseline | crates/okur-windows native hook, events, actions, text/provider/control paths; Windows-only native fixture/instrumentation tests and existing Windows workflow with D0 review | No edits to shared admission or scheduler; preserve independent lab oracles, seals and assertion plan; voice backend/provisioning changes coordinate W2-VOICE |
| W1-MAC / implement-macos-native-foundation | crates/okur-macos, crates/xa11y/xa11y-macos, tests/macos, macos-native workflow and Mac-specific docs/spec | Merge reviewed pilot 252eb385 into dedicated branch from common baseline; D0 controls shared CLI/Cargo/layer changes; reconcile design/spec/tasks conflicts preserving historical checked tasks; no second command queue |
| W1-LINUX / unify-semantic-command-profiles | crates/okur-linux, crates/okur-linux-model, Linux-only native fixtures | Own actual X11 grabs/release/replay and AT-SPI lifecycle/dispatch; Wayland capability assessment only unless independently proven; no shared semantic or profile rewrite |
| W2-OUTPUT / evolve-semantic-output-policy | crates/okur-core announcement/speech/pronounce and engine/say_all seams; crates/okur-runtime speech and synthesizer; output-specific portable tests/spec | Own final output reservations/epoch/stop/tagged callbacks and selected-modality health; no native backend rewrite; D0 reviews shared host/command/output port additions and coordinates native callback adapters |

W1-LINUX may add Linux-specific implementation evidence to the shared
command OpenSpec, but does not own its common specification or task status;
D0 consolidates any overlapping spec/evidence changes. Each lane must work
in its own worktree/branch and report exact production/evidence SHAs.
No agent starts native interception as qualified until shared W2 final
publication, actual native ownership and independent physical gates are
satisfied. Native lanes can implement and test passive acquisition and
isolated fixture migration immediately, without waiting for W2 completion.

Suggested branches: openspec/migrate-windows-native-safety,
openspec/migrate-macos-native-safety, openspec/migrate-linux-native-safety,
openspec/implement-origin-fenced-output. D0 allocates disk before creating
large worktrees: shared compatible caches, hosted heavy builds; do not
start heavyweight local builds below 5 GiB free, do not delete other
agents work. No Mac development build; physical Mac for authorized
acceptance testing only. Agents receive this record via the published
branch and founder handoff; no separate chat message assumed delivered.

## Unresolved gates

LAB-P01 through LAB-P05 remain OPEN with previous owners and exact
reproduction evidence in runtime-integration.md and
windows-native-qualification-closure.md. Preserve independent notification
versus same-action duplicate distinction, actual application effect and
original lab assertions. Full live document/object/review/text navigation
remains deferred per migration inventory. Actual native ownership,
foreground-transition availability, physical emergency recovery, final
publication/acoustic interruption and complete native profile compatibility
remain NOT RUN/unqualified. No relaxed command eligibility, synthetic-to-
physical promotion, mixed legacy/typed interception, or premature archive.
W0-MAC-PILOT native integration explicitly authorized within W1-MAC, not
merged into common baseline prematurely. W4-BRL still dependency-gated.

## Rollback

Prior complete integrated SHA b73de64a retains C0/C1 arbitration, lab and
Braille. This integration was fast-forward (no merge to revert). Disarm
capture and cancel output independently, verify physical release/removal,
revert dependent native/W2 changes first, then D0 record and reviewed
W1-COMMAND range b73de64a..cbcdd0cf in reverse order (check for merge
commits and first parents before reverting). Use detached separate
worktree for diagnosis, no shared reset/force push. Rebuild/requalify and
restart from a separately qualified configuration or remain passive.
Never revive retired authority or retry unknown effects.
