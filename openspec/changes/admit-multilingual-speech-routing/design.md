## Context

The prior portable research covered Unicode script evidence, bounded source
continuation, presentation mark transforms, actual-stream binding and serial
native-child retirement. The native reader already has its own focus and speech
owner. Preserve that single owner.

## Decisions

1. Use `okur-language` as the only implementation of the admitted portable
   algorithms. Keep the research corpus and harness separately reproducible.
2. The runtime's `multilingual-routing` feature is off by default. A
   SpeechFence captures the existing SessionGate epochs; native owners check
   current source/profile/manager and live target before each side effect.
3. Off bypasses the planner; protected/unknown source is not accepted. Caller
   reserves fixed planner credit and additional actual presentation/native
   backing, checks local token/rate readback and binds the returned stream.
4. Missing Started, uncertain native effect and stale marks are not success.
   Do not release charged backing on timeout; use verified release or exact
   owned process termination.
5. Explicit tags and script evidence are not general language identification.
   No cloud dependency, extra speech owner or implicit fallback.

## Risks / Trade-offs

Same-script ambiguity is recorded rather than hidden. Native platforms need
separate qualification of voice selection, audio, interruption, settings,
provider offsets, stale callbacks, exact authority and actual backing charges.
Compiler/portable evidence does not authorize active reading.
