# Shared aiserver inotify remediation proposal

Read-only evidence: debian inotify_init1 returns errno 24 (EMFILE);
max_user_instances is 128. Prior per-process descriptor limits were
1024/524288, consistent with exhaustion of per-user instances rather
than the individual probe's descriptor count. Latest prior aggregate
inventory counted 116 PPID1 dbus-daemon processes with one visible
inotify descriptor and 12 without. Earlier socket inspection showed
connected session peers; orphaned parentage is not proof of abandonment.
This affects private fixture bus warnings. Explicit fixture cleanup
remains scoped to fixture-owned processes.

## Proposed owner-approved procedure
1. Host owner coordinates all active agents and desktop sessions.
   Inventory only aggregate counts and each candidate session's
   ownership/liveness; do not infer expendability from PPID1.
2. Identify specific abandoned fixture sessions by their original
   launch records, ownership and absence of required active clients.
   Agree the exact process set with host owner before cleanup.
3. Shut down only individually verified abandoned sessions through
   their normal service/session lifecycle. Recheck inotify_init1 and
   the active desktop/agent services after each bounded batch.
4. If no safe abandoned-session cleanup is possible, host owner may
   explicitly approve a temporary per-user-instance limit adjustment
   after checking capacity and recording the previous setting and
   rollback. This is a mitigation, not proof of leak resolution.
5. Continue fixture-owned teardown tests; investigate launcher leak
   provenance rather than treating every session daemon as disposable.

No process termination, sysctl change, broad cleanup or external
host modification was authorized or performed by W1. Disk headroom
also fell below the hard floor; coordinate host space before further
local compilation. Use hosted qualification meanwhile.
