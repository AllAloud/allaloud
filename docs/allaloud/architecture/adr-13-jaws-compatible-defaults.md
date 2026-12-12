# ADR-13 — Evidence-led JAWS-compatible defaults

Status: Accepted (owner decision, 2026-12-13). Implementation and
platform qualification remain separate from architectural acceptance.

## Context

AllAloud prioritizes a predictable transition for users familiar with JAWS.
During the private Windows reading qualification, the founder heard the
HTML document title before its body. Suppressing this as redundant was
initially proposed without an equivalent reference comparison. The owner
required comparison with JAWS first.

## Decision

- For the Windows JAWS-compatible default profile, reproduce established
  observable reference behavior: command meaning, navigation and cursor
  anchors, keyboard interactions, semantic announcements, speech content,
  order and context. Do not substitute subjective preferences for evidence.
- Keep speech synthesis/voice choices independent of semantic parity.
  Preserve platform-native accessibility and the shared semantic engine;
  do not import competitor code, scripts or implementation details.
- A departure from safe established reference behavior, including terser
  speech or suppression of an otherwise intentional announcement, must
  be an explicit, documented, accessible opt-in setting or separate profile,
  with a reversible return to the compatibility defaults. No new optional
  setting is required merely by accepting this ADR.
- Do not reproduce unsafe input interception, privacy leaks, stale actions,
  inaccessible recovery or defects that prevent access. Such differences
  require a documented rationale, explicit acceptance criteria and review.
  Existing fail-open, scoped authority, resource and privacy rules take
  precedence. Do not silently redefine an evidence baseline to make a test pass.
- If reference evidence is missing, conflicting, version-dependent or
  not equivalent to the target context, record the uncertainty and obtain
  authorized observations. Do not claim parity solely from a synthetic
  AllAloud run or general familiarity with a screen reader.

## First concrete application: browser Say All and title output

The HTML document title at the initial virtual reading position is distinct
from the window title or browser-chrome announcement. In the JAWS profile,
preserve the document title at the top of Say All; do not inject it as an
unconditional prefix when reading starts inside the document. Respect
existing focus/tab/window announcements and explicit title commands
independently. Repetition alone is not evidence of redundancy.

### Reference evidence

Read-only review of the committed JAWS 2025 Chrome observations at
[441906e1](https://github.com/AllAloud/allaloud/tree/441906e18811c320589a0016503ab18506bfb10a).
The denominator is reviewed Say All starts, not distinct participants,
machines, versions or independent experiments. The reference page title
differs from its visible heading.

| Scenario IDs | Reviewed starts | Recorded behavior |
|---|---:|---|
| 01-doc-say-all | 5 | HTML title first, then heading/body |
| 111-article-say-all | 3 | HTML title first |
| 500-web-say-all-cursor | 12 | HTML title first after each Ctrl+Home |
| 670-article-say-all-intermediate, 671-article-say-all-advanced | 6 | HTML title first |
| 677-article-say-all-by-sentence, 678-article-say-all-by-paragraph | 6 | HTML title first |
| 680-web-say-all-cursor-by-sentence, 681-web-say-all-cursor-by-paragraph | 24 | HTML title first after each Ctrl+Home |
| 718-web-capitals-say-all-indicate-caps, 719-web-say-all-line-pauses, 729-web-say-all-indentation, step s10 | 9 | Starts at interior text without title prefix |

All 56 reviewed top starts include the exact document title; all nine
reviewed interior starts start at current content. Later-format reviewed
observations have contamination=false; the original five use an older
evidence format without that field. Scenario 624-web-say-title-in-a-page
separately observes explicit window title (including browser suffix)
and contextual information. Original evidence remains unchanged.
See corpus/scenarios/<scenario-id>.json and
corpus/evidence/<scenario-id>-evidence.json at the reference commit.

These are Chrome captures, not proof of parity in Edge, every JAWS build,
all settings or other platforms. See the owner clarification and reference
review in [issue 6](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7662212463).

## Required acceptance

For each supported browser/provider and profile, use an owned fixture
with distinct window title, HTML title, heading and paragraphs. Compare
equivalent JAWS/AllAloud versions, cursor positions, settings and gestures.
Capture separate receipts for page load/tab switch, Ctrl+Home then Say All,
Say All from an interior position, interruption/resumption, and explicit
window-title announcement. Check speech content/order, exact reading
anchor, no extra unconditional title injection, and native input/cleanup.
Record discrepancies with evidence and profile scope. Distinguish
reference replay, native synthetic execution, actual human acoustic and
physical-keyboard confirmation. Never certify one category from another.

The existing synthetic title-plus-three-paragraph golden transcript
remains valid; the current Settings Center correction and exact earlier
interruption/recovery evidence do not depend on changing its title.
Ordinary physical browser qualification is still open. This ADR supersedes
the earlier suggestion of unconditional title suppression; it does not
authorize production activation or release.

## Alternatives and consequences

Rejected: silent simplification of familiar speech; exact imitation of
unsafe behavior; per-browser ad hoc semantics without a shared policy.
Accepted: evidence-led compatibility with explicitly selected alternatives.
This requires more contextual reference tests, preserves muscle memory,
and may retain speech that an individual user considers verbose. Optional
profiles can offer improvements without forcing a behavior change.
