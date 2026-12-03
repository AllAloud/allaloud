# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W3-BB: corrected app comparison; prerequisites W1-WINDOWS;W1-ARBITRATION;W3-WEB; owner BlindBase integration test owner; exclusive scope synthetic chess fixtures and integration docs; no private BlindBase source here; gate G2 one move report, correct key ownership, actual board.

## Capability cases

### AC-AA-BB — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q2 real native task + Q4 independent user for daily-use claim.
- Given: Corrected BlindBase native build and same synthetic chess game, notation/explorer panes, three readers separately.
- When: Navigate identical moves and bracket keys, compare structural events, repeat explicit read.
- Then: Actual board moves correct, one report per intended move, no lost ordinary key, deliberate repeat works; no diagnosis without evidence.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.


## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
