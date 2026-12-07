# W5 eighth checkpoint follow-up — independent oracle and persistent evidence

Eighth qualification commit 48f6b7be is now synchronized to the
persistent W5 worktree. Raw eighth evidence copied from temporary RAM
to the existing private evidence directory. Rerunning the committed
verifier reproduced the identical receipt SHA256
41698e6ce9d6f97a58d8db2e8885c4f20ad31f09816dd25beffe25108aca66ee.
176 diagnostic hashes, 108 snapshots, 256 native assertions verified;
strict OpenSpec 29/29. No evidence deleted and no owner worktree modified.

## Independent review of W3-APP's per-action oracle

Exact local W3-APP f5641ad66656fa3c01fbd950a548d7c0e61b57d1
reconciles 092165dd against eighth. The oracle and its tests matched
their committed bytes at review. Independent read-only unit run:
6 tests passed, no Python bytecode in owner worktree. Source and
journal hashes recorded in w5-eighth-oracle-followup.json.

Historical native run 47701172947 / 08d7ad93:
all four Chess/ChessHidden x64/ARM64 journals contain ordered
1:e2e4, rewind e2, 2:e2e4. Each action has exactly its expected
board+notation or board-only source set. One matching speech record
per entire run. All originally passing independent assertions
are consistent with the new oracle; in a temporary in-memory copy
of each results record, changing only chess-repeat-announced from
FAIL to PASS was rejected (4/4). Original evidence unmodified.
The two distinct actions, missing second announcement and all
actual failed statuses remain binding. This is an oracle regression
review, not new native execution, causal provenance or a runtime fix.
Do not publish the owner branch on W5's behalf or use a private
fixture lineage proposal to infer stock provider causality.

## Actual BlindBase protocol

Read-only review of the W3-APP local manual protocol and blank
receipt, exact hashes recorded. AC-AA-BB requires actual corrected
native app, same synthetic game, three readers separately, correct
board, one report per intended move, ordinary bracket keys and
explicit repeat. Protocol covers BB-01..05, board checkpoints,
capture/rewind/repeat, hidden notation and explorer, editable control
key ownership, list/filter, modal cancel, engine position/stop.
Alpha and Beta synthetic PGN checked against the listed main lines;
board checkpoint table consistent. All five receipt cases NOT_RUN,
session_authorized false, no action or native evidence. Do not
publish uncommitted owner materials or private application data.

Before actual execution, extend the existing private receipt/run
metadata with exact reader binary and app artifact hashes, test
slot authorization ID, separate independent observer/method and
per-action expected/observed records, cooperative and emergency stop
and recovery timing, separate virtual stream versus physical acoustic
observations. Keep these in private evidence, with only reviewed
content-free summaries public. Blank receipt is not a completed gate.
W3-APP owns its source/protocol publication, D0 owns exclusive founder
slot; W5 reviews actual resulting evidence. No founder access initiated.

## Remaining dependencies

No new published integrated candidate or downloadable native Windows
artifact at inspection. Existing Windows build-only result stays
build-only. Native health-loss cooperative shutdown requires platform
owner correction, not independent W5 runtime modification. Actual
ARM64 guest and Mac native testing remain contingent on D0's exact
sealed artifact, readiness and exclusive slot; native x64 separate.
Prior Windows notification failure and Linux overlay source defects
remain open. No complete DP gate promoted, release HOLD.
