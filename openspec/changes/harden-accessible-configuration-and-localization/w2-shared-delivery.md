# Shared product configuration — first functional slice

D0 consolidation issue6 comment7494700493 transfers shared host,
document, text, output and configuration to W2. Recovered accepted
common06ed1667 and qualification-only dca81f36 (merge7bce9fc3);
historical host/document/text worktrees preserved clean, no additional
unmerged owned runtime. Stable fixed lock unchanged. Work is on
review/w2-shared-configuration-12 in the existing W2 worktree.
Native platform owners retain native implementation; W5 independently
qualifies. Existing exact ARM64 experimental seal41e4e6bb unaffected.

## Demonstrated defects and implementation

Existing registry checked deserialization types but not direct Range
values, whereas CLI parse enforced ranges. Typed VoiceSettings and
ContextVoice accepted out-of-range persisted or imported levels.
Basic Settings, Voice Adjustment and Settings Center pane silently
clamped malformed numeric events (and basic voice selection could
turn an invalid index into default). Invalid setting diagnostics
printed arbitrary raw value and dynamic key. New implementation uses
existing typed levels and range registry, rejects invalid direct
settings mutations, validates signed rate/pitch -10..10 and volume
0..100 at deserialization including contexts/profiles. Ordinary
layer resolution retains valid lower-layer and sibling values.
All three UI paths restore prior control value/draft and announce
catalog-backed rejection; no altered valid key gestures, labels,
profile identity, modality or output authority. No native selection
claim. Existing per-context override remains on rejected change.
The first slice ef8e32e8 has hosted CI47928614341 (six enabled
jobs already passed at inspection, Windows/macOS portable pending)
and OpenSpec47928619799 PASS. Local scoped test blocked before
compilation by absent offline displaydoc0.2.7; heavy work hosted.
No dependency or lock change.

Existing SettingsFolder atomic primary write does not retain a
last-good layer; unreadable TOML is ignored and cannot be saved.
New per-file recovery keeps an exact last wholly readable layer
as local .toml.last-good only after successful primary save.
Validation uses original SettingsLayers default merge and typed
schema; unknown keys retained, no added authority. Partially
readable hand-edited values still follow existing tolerant primary
resolution, but cannot promote an invalid backup. At restart
unreadable/invalid UTF8 primary can recover validated backup
without mutating either file; missing/inaccessible files do not
silently recover, intentionally deleted primary stays deleted.
Explicit subsequent save after recovery preserves exact corrupt
bytes to exclusive sibling, then writes synced temporary and
atomic rename. Invalid/missing backup refuses replacement.
Snapshot/backup temporary files created exclusively with unique
names, Unix mode0600, Windows inherited directory ACL, only own
temporary file removed on failed write/rename. Abandoned files
not scanned as profiles or used as recovery. Existing known-value
cache still avoids unrelated rewrites; session remains unsaved.
No changes to other auxiliary stores, no migration of schemas,
no automatic startup writes, no multi-file atomic transaction or
power-loss guarantee beyond actual file sync and rename. A primary
saved successfully with failed backup update is not a validated
backup success. Preexisting untouched files acquire a backup only
after a successful eligible save. Native accessible startup
recovery status and background save result/rollback still need
integration; current recovery warning is content-free log only.
No claim that every invalid import is a whole transaction.

## Tests and acceptance boundary

Shared regressions: direct registry invalid/boundary values and
nested profiles; lower layer/sibling/context preservation; basic
settings/voice adjustment/Settings Center rejection and unchanged
draft; actual TOML restart with corrected application voice;
valid last-good recovery and exact preserved corrupt bytes,
abandoned temp ignored, intentional deletion not undone, invalid
backup refused, failed snapshot rename/owned temp cleanup.
Existing suite and catalog gates remain. Final combined exact
candidate hosted qualification is required before D0 adoption.
AC-AA-CFG-01/02/03 partially implemented in Q1, no native pass
until W5 actual keyboard/settings/restart/rollback and ordinary
selected native voice evidence. Profile collision, schema migration,
accessible persistence/recovery result, queued profile revision,
protected diagnostics, safe mode/installation and locale gates
remain open. W1-WINDOWS exact e5c81156 selected SAPI profile
metadata work is independent; coordinate real shared route
retirement and exact native readback at later actual integration,
not a fallback or automatic selected device change.

Large Edge x64 first fault b01f8a70/47905623683 passed with only
expected final DocumentRetired trace; no cause proved or fix.
Preserve both historical failures, no repeated blind runs or
lease/budget changes. ARM native completion still blocked on
verified dedicated console cooperative stop and original live
handle/acoustic witness; W1-WINDOWS/W5 own exclusive slot.
Mac/Linux external approvals still independent. No founder
device use, production activation, main merge or release.

## Corrected qualification and persistence receipts

D0 review issue6 comment7497855394: final19e9003a CI47929908242
seven enabled jobs passed, Windows structural gate failed
neutral_platform_cfg 1 vs baseline0. Actual failed-step log identifies
the Unix-only private file creation in shared settings_file.rs,
not a panicking call or native test failure. Earlier ef8e32e8
seven enabled passed, macOS portable cancelled; preserve both runs.

Corrected implementation uses already-locked tempfile3.27.0
for private exclusive siblings and atomic persist, no cfg or
ratchet change. Lock delta is exactly one existing dependency
edge from okur-runtime; all package versions/checksums unchanged.
Request D0 review of that explicit edge before adoption and
fresh exact audit. Windows uses the private configuration
directory ACL; no native security/permission changes. Complete
corrupt original bytes synced before persist_noclobber publishes
the preservation receipt; partial write fails before replacement
and temporary cleanup belongs to its original owner. Existing
directory/primary/backup errors are reported separately.

Added typed content-free SettingsSaveReport and SettingsLoadReport
to existing SettingsStore with default no-receipt behavior for
legacy stores. Existing background mailbox retains latest layer
generation only, drops superseded receipt, no added queue or
disk I/O on ordinary idle path. Primary saved but backup failed
reports both, removes stale cache entry to allow actual revert
or retry, not successful recovery. Failed primary or preservation
does not claim success; unavailable directory enumeration is
failure. Startup reports recovered/unavailable/invalid layer
counts with no names or data, no startup write. Ordinary existing
idle speech announces once, noninterrupting, after existing
work and when speech reports idle. Messages describe file
persistence only, never native configuration success. Existing
flush_within remains a writer completion barrier, not a save
receipt. No multi-file atomicity, schema migration, guaranteed
shutdown announcement, or new native application confirmation.
Muted or failed speech requires later visual/accessible status
integration; idle notification may be deferred during continuous
reading. Existing storage scope and auxiliary stores preserved.

New targeted regressions: actual restart and one-shot recovery
receipt; actual blocked primary via existing directory with
background flush completed but failed result; actual primary
committed/backup directory failed and reverting prior cached
profile; superseded layer generation no false success; injected
partial original preservation through real temp write then error
with original and last-good byte-identical and no published
receipt or leaked temporary; engine idle receipt once and distinct
backup failure. Source checks and hosted qualification required.
No additional local heavy build; original offline cache missing
displaydoc0.2.7. Local fmt/diff/OpenSpec29/29/locked metadata pass.

Native selected profile component e5c81156 independently accepted
by D0 (47928558666 audit and native3 each), not adopted into shared
runtime. Existing legacy SpeechThread::configure queues request;
TtsManager::apply caches requested voice and ignores certain
setter failures, may use available fallback. This is not a
native apply receipt and must not be used to assert selected
preview profile success. Coordinate W1-WINDOWS using original
OutputPort::replace_route, old exact native terminal/backing
drain, route_ready(expected), one serial native owner, exact
selected SAPI token/rate/volume readback, fresh manager binding
and independent health probe. Failed or uncertain native apply
must remain disarmed; no silent provider fallback or stale
revival. Do not persist candidate profile as successfully applied
before that gate. Legacy behavior not silently changed. Final
combined adoption only after corrected shared CI and W1/W5
native integration evidence. Existing ARM experimental seal and
exclusive console prerequisite remain separate.
