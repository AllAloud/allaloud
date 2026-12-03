# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W5-QUALIFY-WIN: Windows release evidence; prerequisites W0-LAB;W1-WINDOWS;W2-VOICE;W2-CONFIG;W3-APP-WIN;W3-BB; owner Cross-platform qualification owner; exclusive scope Windows evidence and runbooks; no core changes; gate G2/G3 Windows x64 and ARM64, G4 only with device evidence.
- W5-QUALIFY-MAC: macOS release evidence; prerequisites W1-MAC;W2-OUTPUT;W2-CONFIG;W3-APP-MAC; owner Cross-platform qualification owner; exclusive scope Mac native/physical evidence and runbooks; no core changes; gate G2/G3 supported Mac hardware; G4 separate.
- W5-QUALIFY-LINUX: Linux release evidence; prerequisites W1-LINUX;W2-OUTPUT;W3-APP-LINUX; owner Cross-platform qualification owner; exclusive scope Linux X11/native evidence; no core changes; gate G2/G3 only if claimed; independent of Win/Mac.
- W5-QUALIFY-BRL: Braille-first qualification; prerequisites W4-BRL; owner Cross-platform qualification owner; exclusive scope actual device/user evidence; no core edits; gate G4 only per supported OS/device.

## Capability cases

No primary canonical capability is owned exclusively by this change; this change owns cross-cutting native or packaging gate specified in its spec and staged dependency plan.

## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.


## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
