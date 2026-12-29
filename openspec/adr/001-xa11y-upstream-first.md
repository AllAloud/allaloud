# ADR 001 — Upstream-first native accessibility foundation

- Status: Accepted, owner direction, 2026-12-27; implementation and independent qualification pending.
- Scope: AllAloud native accessibility dependencies and integration. See the [active engineering plan](../../docs/allaloud/roadmap.md).

## Context and decision

The default branch contains a modified MIT-licensed xa11y 0.15.2 source tree. AllAloud is an independent Apache-2.0 reader, not a parallel accessibility framework. Start with the official released xa11y 0.17.2 registry packages (xa11y, xa11y-core, xa11y-windows, xa11y-macos, xa11y-linux); verify exact registry identities, checksums, feature declarations and licensing, with one version for all five. Prefer direct in-process native adapters: retain AllAloud's own reader semantics, typed lifecycle, queue/epoch model, local speech, keyboard policy, privacy, settings and recovery. Avoid an IPC/server dependency or extra mandatory service. Do not assume the upstream release supplies every needed primitive. Compare actual API/behavior and native latency before removing existing functionality.

Do not routinely vendor or independently duplicate generic xa11y code. If actual native tests and a minimal reproducer show that an essential generic primitive is absent, first evaluate an AllAloud-local adapter using supported APIs. Only if that is insufficient, document the gap, exact upstream revision, proposed minimal MIT patch, test, dependency impact, expected retirement and obtain explicit owner approval before creating a fork. Keep a tracked downstream patch set with immutable provenance, MIT license and notices; maintain a read-only upstream remote. Generic fixes ought to be suitable for upstream, but opening issues, sending patches or contacting maintainers requires explicit owner authorization. Never automatically merge upstream. Requalify changes and return to direct registry packages when possible.

## Safety and capability contracts

- Use typed capability admission per OS, application, session and permission; require actual outcomes, not optimistic success. Denied/revoked capability, protected field or secure input MUST fail closed for access and fail open for ordinary keyboard routing. Never read or emit protected text, log raw keystrokes/content, or elevate/override secure desktop. No new screen-recording permission without an actual necessity and explicit owner approval. Accessibility/input permissions are independently assessed and requested only for explicit features.
- Maintain bounded queues, generation/session identity, ordering and causal event identity (equal text need not mean the same event). Reject stale/duplicate actions, treat disconnect and uncertain native action outcomes explicitly, and never retry uncertain non-idempotent operations automatically. Retire subscriptions, hooks and speech ownership safely; independent recovery controls remain available even when native operations block.
- Preserve the proven functionality and benchmark evidence in the old branches; selective re-admission requires source diff review, tests and same-workload comparisons. No claimed native correctness from a mock or a compile. Record per-platform logical speech and actual audio separately, p50/p95/p99 latency, failure/timeout counts, memory/CPU and app/build details. Regressions require an explicit owner disposition, never a silent baseline reset.
- Retain Apache-2.0 project license, MIT upstream notices, historical attribution, and clean-room boundaries. No restricted code, JAWS/NVDA/other unadmitted source or private reference captures introduced. Public fixtures must be synthetic and lawful; owner-specific physical tests require authorization.

## Consequences

A smaller dependency and patch surface should ease future updates; upstream changes still require full contract and measured qualification. Native Windows and Mac must each be demonstrated in ordinary applications before closed beta. Linux remains experimental. The initial convergence change is a bounded qualification/implementation task, not a release, fork, upstream publication or license change.
