## Context

Current main vendors 0.15.2. Windows native candidate 415ba944 and common runtime dbfad15a diverge; local Mac 83ac403f is not a remote qualifying revision. Use the source disposition map, not blind merges. One implementer; one independent reviewer.

## Goals / Non-goals

Goals: registry-coherent dependency graph, upstream generic primitive reuse, retained reader semantics and native safety, real Windows and Mac first slices. Non-goals: parallel lab programs, new reader architecture, frozen broad compatibility, Linux production, release or upstream communication.

## Decisions

1. Baseline and inventory: capture immutable base, existing package graph/checksums/licenses, actual selected source tree differences and reasoned reuse/reimplement/defer disposition. Establish same-workload baseline using existing fixtures and historical measurements only where comparable; record measurement limitations.
2. Prototype direct 0.17.1 in a separate reversible checkpoint (one implementation worktree): all xa11y family versions coherent, no mixed identity. Run Linux cross-platform-neutral tests and native target compile. Feature inventory must cover discovery, roles/properties, text/ranges, focus/actions, event subscriptions, disconnect and privacy semantics, and platform permission boundary. Document API vs real behavior per OS.
3. Retain in AllAloud typed reading commands, modes, event/generation ownership, keyboard policy, speech selection, interruption, settings, recovery and bounded document work. Prefer native in-process APIs; missing generic primitive requires minimal native repro and upstream evidence. Use supported local adapters first; fork only after approval with minimal MIT patch ledger and explicit retirement criteria. No mandatory external bridge.
4. Native Windows then Mac: isolate profile and actual permissions, test native focus/title/text and keyboard routing in ordinary safe apps, actual audio and interruption, independent stop and process/lease retirement. Use fail-open key routing, protected-field fail-closed, no secure desktop/elevation or forced incumbent shutdown. Test stale/duplicate/uncertain actions, same-text distinct events, revocation and restart. Physical test authorization and independent stop preflight mandatory.
5. Performance and maintenance: use the existing workload harness plus missing narrowly targeted app tests. Compare same architecture/build/workload with accepted baseline, report p50/p95/p99, tail failures, bounded RSS/CPU, typed event and actual speech latency separately (actual listening where authorized). No regression without explicit owner disposition; no fictitious threshold waiver. Add a dependency update check (advisory/check-only, no automatic merge); review release metadata and rerun same contracts on proposed updates. Requalification is required before removing old implementation path, preserving old history/notices.

## Risks / Trade-offs

Upstream API and event identity may differ; risky transitions retain isolated rollback revision; never ship mixed dependency identity or silent fallback. Public CI cannot prove actual physical speech or incumbent behavior. A permission or hardware blocker is an honest HOLD for that gate, not a reason to expand the lab.

## Migration Plan

Checkpoints A baseline/inventory; B registry spike; C shared contracts + Windows first actual slice; D Mac reconcile and actual slice; E final review and dependency cleanup. Do not archive historical incomplete specs. Independent reviewer accepts actual receipts before subsequent beta changes. Roll back by reverting selected checkpoint, preserving isolated profiles and restoring ordinary keys; no data migration required without a reviewed plan.
