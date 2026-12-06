# W3-APP third common integration and native failure receipt — 2026-12-06

D0 third reference: 5979e6d732d5881b7639b7299bd0623e4e9689b9. Clean merge d336b95d reconciles W3-TEXT's live-smoke and qualification-plan edits without changing the reference's Rust source or Cargo.lock. Portable discovery 38/38 passed. D0 authorizes isolated compatible work, not product adoption. Third reference's focused native text run 47685500261 completed green; do not transfer that pass to the merged revision.

## Prior exact receipt: 4f10bb345e5a709b03c4aa0e82f8930f0a72e60c

Run 47681546648 overall red; OpenSpec 47681549372 green.

| Cases | x64 job | ARM64 job | Outcome |
|---|---|---|---|
| Notepad save, Save As cancel, Explorer rename, console caret, equal independent output, ordered burst | 146183800721 | 146183800726 | All listed independent effects pass; console speech provenance not run |
| Chess and ChessHidden | 146183800696 | 146183800807 | First action, notification sources, first speech, rewind, second action/source count and pane navigation pass; second speech fails in all four |
| ChromeModes | 146183800997 | 146183801018 | Form input and virtual mode restoration pass; link DOM effect fails; subsequent effects not reached |
| EdgeModes | 146183800895 | 146183800979 | Same as ChromeModes |

Downloaded current-attempt controls artifacts on both architectures plus browser-x64-ChromeModes and browser-arm64-EdgeModes. Each of the four chess speech histories contains exactly one matching move utterance across two independently journaled moves. Visible notation emits two UIA notifications per action, hidden notation one. Reader debug confirms both actions reached the notification callback (four or two callback entries respectively); only first action produced the runtime spoken event. This isolates the loss downstream of callback ingress, but does not prove which dedup layer is responsible. No evidence of an acoustic pass or actual BlindBase behavior. W1-WINDOWS/W2 own callback identity and output policy, preserve same-action coalescing plus distinct-action delivery.

Both inspected browser speech histories contain Silver link after U. Chrome x64 debug at 17:52:38.606 records virtual navigation, then at 17:52:38.637 Enter PassThrough in VirtualBuffer, forms=false. No expected local DOM title appeared. This is not a missing link or browser readiness prerequisite. Shared engine Enter currently deliberately skips direct native activate for same-page links and tries virtual cursor activation, then falls back. W3-WEB/native owner should review the native effect/virtual anchor contract; no runtime modification by W3-APP. A virtual target jump alone cannot satisfy this particular actual-link action oracle.

## Targeted reconciliation

Preserve original three browser action keys, labels and exact DOM title expectations. Require fresh navigation speech before action and same original browser window for effect. Collect each phase independently even when a preceding phase fails, retain failure status and exact foreground for diagnostics. A failed checkbox can still cause the dependent full submission assertion to fail; do not treat that as proof of independent button failure. Do not replace Enter with Space or bypass the reader to force a pass.

Targeted two-architecture workflow runs Chess, ChessHidden, ChromeModes, EdgeModes and reconciled TextReview with exact sealed binary provenance. No repeat of unchanged full legacy matrix. No real BlindBase, Office, Mac or Linux native qualification inferred. D0/W5 independently review exact artifacts and native ownership before acceptance.
