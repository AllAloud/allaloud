# AllAloud — developer and autonomous agent guide

AllAloud is an independent Apache-2.0 continuation of Okur. Preserve the original history,
LICENSE, NOTICE, vendored MIT notices and upstream remote (push disabled).
Current status: experimental, not a replacement for a user's established screen reader.
Start with the [canonical roadmap](docs/allaloud/roadmap.md),
[engineering status and source disposition](docs/allaloud/engineering-status.md),
[handoff](docs/allaloud/handoff.md), and [ADR 001](openspec/adr/001-xa11y-upstream-first.md).
The earlier [audit](docs/allaloud/audit.md) is historical evidence. The original guide is preserved at
[upstream agent guide](docs/allaloud/upstream-agents.md); its implementation and
verification guidance remains useful where consistent with this file.

## Authority and workflow

- OpenSpec (installed version at foundation: 1.13.0) is the source of truth for
  active requirements and changes. Existing upstream plans/handoffs are historical,
  not instructions to access external infrastructure or to resume unpublished releases.
- Inspect git status and concurrent work, then read relevant specs and change tasks.
  Use `openspec new change <id>` when starting a change; create proposal, design,
  spec deltas, tasks; validate with `openspec validate --all --strict`.
  Apply approved changes only. Archive only after acceptance and verification;
  use the official archive command; commit with change ID and evidence.
- One implementer, one integration line, and at most one independent reviewer. No blind merges or parallel phase branches by default. Follow the roadmap priority; preserve old pending requirements and evidence.
- Maintain one dated handoff with commit, commands, results, limitations and next steps.
  Do not create competing active plan systems. Keep artifacts in English.
- No broad runtime rewrites, global rebranding, publishing, new paid services,
  or changes to other projects without approval. Check disk before builds;
  reuse artifacts, CARGO_INCREMENTAL=0, prefer hosted CI for heavy builds.
- Windows x64/ARM64 and macOS Apple Silicon are initial native qualification targets;
  newer candidate source exists but neither platform has an admitted daily-use runtime; Linux remains experimental. Preserve offline operation.
  Familiar JAWS-style defaults and documented ARIA-AT improvements are goals;
  do not claim universal parity, nor sacrifice access and safety to imitate a defect.

## Reference integrity and privacy

- Never ingest proprietary JAWS code, scripts, binaries or disassembly. Use public
  documentation and authorized black-box observations, not the upstream owner's
  old-pc, OpenDesk, Dropbox, accounts or private infrastructure. Do not invoke
  inherited remote workflows. Reference collection needs separately authorized lab
  and provenance review. Do not assume license of third-party materials.
- Preserve inherited evidence; never hand-edit captured evidence, generated manifests
  or parity baselines. Keep capture and engine edits in separate commits; run existing
  integrity checks. A known gap is an executable assertion, not a weakened expectation.
- Use real OS accessibility APIs in production; mocks belong in tests. Respect crate
  boundaries and use official registry xa11y first (ADR 001). Prefer direct in-process adapters;
  no routine vendoring, upstream auto-merges or unapproved fork/outreach. Never copy incompatible
  licensed code. Preserve privacy redaction and do not capture personal UI content,
  passwords or raw keystrokes in public CI; synthetic fixtures only.
- Default to fail-open keyboard behavior, accessible shutdown and bounded waits;
  keep an independent reader available during experiments. Do not test untrusted
  public PR workflows on private hosts. Use least-privilege CI credentials.

## Verification and definition of done

For runtime changes run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice`,
`cargo test --workspace`, applicable platform gates, and parity/invariants commands.
Use `.agents/scripts/` existing checks; record skipped/blocked platform gates.
For docs/spec-only changes run strict OpenSpec validation and diff/reference checks.
Live tests and ignored known-gap assertions are distinct; never run all ignored tests
blindly on a real desktop. Report speech-history and synthesizer-output metrics separately,
including denominators, divergences, failures and environment. No performance claims without
measured workload, build type and percentiles. Do not mark release readiness without native
accessibility, recovery, privacy and manual acceptance evidence.
