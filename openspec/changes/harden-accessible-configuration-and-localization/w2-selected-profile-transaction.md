# Explicit selected native profile transaction

D0 binding issue6 comment7499615398 accepts exact shared
a4290402/47936499139 eight enabled jobs and OpenSpec47936504140;
accepted thirteenth integration ref. Prior structure failure
preserved. Windows26c0f4ef/47935526674 prepared-owner scope
accepted separately. Work in original W2 worktree, new branch
review/w2-selected-profile-13 direct parent a4290402.
No change to Cargo.lock, old Windows41e4e6bb seal, historical
platform qualification workflow or normal production opt-in.
W1-WINDOWS owns native source and actual selected endpoint;
W5 owns independent qualification.

## Actual shared implementation and interface

Core settings::selected_profile::SelectedProfile contains only
exact installed SAPI5 ID (None = actual default), rate and volume.
Range validation, nonempty ID <=4096 bytes, no NUL, no alias.
Native owner supplies complete verified initial selected profile
and bounded catalog to runtime speech::selected_profile::ProfileOwner::new
(original OutputPort, verified_initial, Vec<InstalledVoice>).
At most4096 entries, aggregate ID/name bytes <=256KiB, no duplicate
exact IDs or missing explicit initial token. One profile owner
claimed per original port/session. This is catalog metadata, not
speech payload or a larger output budget. Existing native owner
retains ProfileOwner; SharedReadingOwner::selected_profile_control
returns Some(Box::new(owner.control())) only when actually ready
and explicitly opting in. Default None preserves all old paths.
Host attaches after initial layers, store and UI, before source/hook
start. Initial actual selection must equal saved effective settings.
Unsupported startup cleans up using existing startup stop path.

Core request from existing Settings Center/basic settings/voice
adjustment/global existing profile choice is intercepted before
legacy configure, history or save. First explicit scope global SAPI5
voice/default/rate/volume, optionally associated existing profile
label, unchanged other voice and nonvoice values. No per-context,
application/site/session voice override; explicit unsupported
refusal. No new profile save/delete, sample or unsupported legacy
voice shortcuts in this opt-in. Actual independent emergency stop
and original native cancellation unchanged. Existing ordinary
legacy behavior remains for non-opt-in. Selected Settings Center
Apply closes the draft as OK does: a subsequent open shows actual
kept values rather than claiming an unverified draft. User-facing
status uses existing accessible message box on idle (including
muted speech), no forced speech interruption. Pending, rejected,
uncertain/restart recovery, applied then saved/backup/primary
failure are distinct catalog messages. Existing persisted receipts
are consumed separately, after selected apply notice. No guarantee
of a particular OS accessibility event/acoustics or focus retention
until native W5 testing. No extra scheduler; existing idle path
polls core receipt. During continuous work visual result may defer.

Runtime ProfileOwner::claim takes one exact native request;
NativeProfileChange::requested(), revision(); no supersession queue.
Before replacement native construction:
- optional native metadata validation may reject() before retirement
  if exact missing/unsupported, no native mutation.
- begin(actual original Route) retires through same replace_route
  implementation and increments both revisions exactly once, holds
  profile-specific gate. Busy retains request.
- Existing original owner cancels/services exact native terminals,
  backing and operation drainage. ready() checks shared route
  inventory only, never sufficient alone for actual owner finish.
  Keep original native manager and owner until independent native
  finish/readback proves release; no new manager before it.
- bind_verified(&actual observed SelectedProfile, &actual new
  TtsManager) only after exact selected token/default/rate/volume
  readback and original owner release. Shared gate requires zero
  original native/payload/ledger inventory, exact expected route,
  binds exact manager revision. No synthetic health. Existing
  health_ticket/report_health for fresh actual selected endpoint.
  Old pre-cut probe refused; no health probe before verified
  binding even when ledger drained. Existing W2 owner serializes
  actual operations; do not service new output while replacement
  is unverified. Manager identity includes original weak atomic
  generation; drop or mutation prevents successful receipt.
- applied() after genuine new health, same manager and route;
  Busy at publication retains exact token, no native invocation
  repeated. Control result(revision, still_current) rechecks
  manager generation, exact route and fresh health. Only this
  applied receipt commits core global layer and queues normal
  save. Core rechecks original voice and no overriding layers.
  Unrelated current settings retained, no stale full snapshot.
- fail() or abandoned/retired claimed owner fails closed; sticky
  gate and independent backend_lost, no provider fallback or
  revived old route, original native drain obligations unchanged.
  Explicit safe reader restart with prior recoverable settings,
  not automatic retry, is first recovery scope. Rejected queued
  request can be cancelled without touching original route. Wrong
  revision cannot consume another result. No replacement of old
  profile in storage until receipt. File failure is separate:
  actual native applied may remain in use while prior durable file
  remains, as reported by typed settings save receipt. No promise
  of multi-file transaction or automatic native rollback.

## Tests and scope

Added actual existing Settings Center event -> original request ->
controlled original output inventory and terminal -> exact new
manager identity and fresh controlled health -> applied receipt ->
actual TOML write and restart plus accessible pending/applied/saved
message box assertions. Controlled no-playback TtsEngine deliberately
cannot speak; this is shared transaction qualification, not native
SAPI/readback/drain/acoustic proof. Separate control test covers
duplicate owner, alias refusal before claim, rejection and queued
stale cancellation leaving old health, lost exact manager after
published candidate receipt causing sticky uncertainty and no
second request. Existing full CI including persistence failure
regressions and prior native ownership tests remains required.
No local build with limited disk/cache. Fmt/diff/locked metadata/
OpenSpec29/29 checked. Exact hosted result required, no product
acceptance until W1 integrates accepted native delta and W5
independently observes actual native selection, UI, active old
owner drain, fresh endpoint, restart and failure behavior.

## D0 third review corrections

D0 issue6 comment7500520515 withheld df435ef3: CI47949130982
five enabled jobs green; main Linux/Mac/Windows suites stopped
after core834 pass/3 ignored at catalog5 pass/2 fail. Registered
only the exact internal voice section key in existing literals
allowlist (no blanket relaxation); selected-profile-busy now used
only when no new revision accepted. New regression distinguishes
Busy/no pending/no save from exact retained pending request.
Initial native scope refuses unsupported nondefault pitch,
per-context settings, punctuation/text/caps configuration and
provider; existing label is metadata. Explicit selected lane
also refuses startup wizard preview. Existing Settings Center and
basic voice controls now hold InstalledVoice ID/name pairs; reuse
Voice Adjustment friendly labels, disambiguate duplicate names,
all choices store exact ID. Legacy name-only input remains
supported. New catalog-label and unsupported-initial regression.
Added controlled independent emergency stop after published apply
before receipt consumption, requires uncertainty and no rearm.
Actual native caller must preserve replacement manager/route until
exact receipt consumption; original independent stop remains.
Local targeted catalog attempt stopped before compilation due
missing offline aho-corasick1.1.5. Dedicated targeted workflow runs
catalog, selected-profile core and all three actual runtime
transaction selectors before broader CI; no ordinary workflow
change. W1 native reconciliation9db9f3e3 accepted as base delta,
W1 native adapter proceeds independently; shared interface
unchanged. No new package/lock, native execution or release.

Initial manual dispatch returned GitHub404 for new branch-only
workflow (not registered on default). Use the repository existing
exact review-branch push-trigger pattern; no default branch edits.

Receipt-fence review found an additional concrete gap: the original
applied receipt checked current route and manager, but a revoked
output epoch could gain fresh health on the same route and thereby
validate the old receipt. Applied completion now retains its exact
first verified health epoch (also across Busy publishing retries).
Consumption requires that epoch, live unchanged manager generation
and live owner; a new healthy epoch is insufficient. Controlled
regression revokes original epoch, renews actual shared health on
the same route, and proves rejection/sticky disarm. Independent
emergency-stop regression also retained. No external native API
signature change. Targeted workflow now covers four runtime
selected_profile_ regressions, not two. Native effect remains
outside controlled proof.

## Bounded settings-only host integration

D0 fourth milestone review issue6 comment7509110770; targeted
f75296a8/47954322510 actual catalog7/core3/runtime4 all pass.
Exact full CI48007541980 all8 enabled pass, optional soak skipped;
OpenSpec48007711075 pass. D0 owns formal common adoption.
New isolated host::run_with_selected_settings uses same argument
shape as run_with_shared_reading and existing host event task,
output port, selected owner and shutdown drain. Explicit private
validation also exposed as validate_selected_settings_config
(platform must run BEFORE native construction). Full speech,
exact supported SAPI global settings, no application/site/session/
until-focus override, no startup wizard, fixture, speech log,
console, action/clock/sounds/start options, required private
settings folder. Host repeats validation. No production caller.
Passive CommandAdmission only, no claim_input_owner, command
reducer, hook method call or native document binding. Owner
source.start must establish actual selected endpoint health;
host checks fresh original port health before directly opening
existing Settings Center, not via reader gesture or command.
Same bounded event task restricts ingress to exact current
private settings/question/status dialog IPC, faults non-UI
ingress, acknowledges initial DialogShown within10s, polls
existing profile owner and receipt path. Core retains old profile
until exact applied receipt and reports separate actual disk
outcome. Private draft closes after Apply/OK, status dialogs
must be acknowledged; normal close waits for pending result and
save receipt. No change to speech mode, unrelated settings,
secondary settings workflows or session scope. Reject rather
than claim a silent probe is acceptable. Independent stop
and original native retirement/drain unchanged, no synthetic
farewell speech in private scope. Strict existing ProcessUiHost
does not restart/replay after disconnect, failed write, encoding
or decoding error; UI loss is fault, not manufactured close.
NativeProfileChange::cut_route gives exact original committed
replacement route even if cancellation wins after cut.
Controlled regressions: private actual core dialog entry/close
and less-speech refusal, reject noncurrent/early messages,
no persistence or native request for refusal; preflight invalid
scope/mode, actual host partial attach drains with passive
admission and zero hook method calls. Not actual native keyboard,
UIA, acoustic, or active old speech drain proof. User may stop
independently at any time; emergency exit can preclude displaying
pending status. Ordinary paths and historical artifacts unchanged.
No new dependency or lock change. W1 implements native source
against this exact API; W1-MAC handles integrated packaging,
W5 independently qualifies actual keyboard and persisted
restart. New shared targeted run required; no claim new tests
passed before hosted results. Full baseline already green.

## Fifth review: shared compatibility reconciliation

D0 binding issue6 comment7523369661 adopts exact f75296a8
as fourteenth common (full48007541980 all8 enabled, OpenSpec
48007711075), accepts e5f28906 targeted scope only
(48009495996 catalog7/core4/runtime6). W5 isolated render
diagnostic5be327ae reported three real audible samples and
three START/END pairs with repeated stream1; no full native
reader claim. W57b8044df sealed reading candidate separate.

Reconciled exact ba49526c shared host and speech/thread diff
only, preserving current settings-only host. W5 found silent
legacy manager could receive actual SAPI5 configure request
and fail shared-reader startup. Both shared-reading and private
settings entry now use SpeechThread::start_shared_compatibility,
with actual NoSpeech manager; never enqueue Configure or Preview
to that compatibility worker. No ordinary provider mismatch
gate relaxation, no new backend, no false actual audible
feedback. Existing silent compatibility history/control remain;
only actual native selected owner proves native effect.
All three W5 controlled compatibility regressions retained
(including ordinary mismatch must fail and actual local owner
host startup with Sapi5 profile); they were qualified on W5
seal, must pass again on exact combined source. No separate
shared build or historical workflow repin. W1 reconciles
W5 native fresh-queue/terminal/PCM and foreground fixes with
its guarded current native owner; W2 composes only final
reviewed native delta on this shared candidate, W1-MAC owns
packaging. No blanket merge of 7b8044df.

Unexpected preexisting 15041 unstaged corpus deletions match
D0 observation, no staged or other changes before this
reconciliation. No corpus restore, deletion, reset, clean,
stage or commit; only exact owned shared paths staged.
Full native integration remains unqualified.

## Sixth review: integrated Windows settings source

D0 issue6 comment7526291520 and W1 acknowledgement7526536123.
W5 exact35c3f8c5 /48107803584 independently accepted focused
combined compilation and 43 assertions per architecture (catalog7,
core4, runtime6, compatibility3, native metadata3, owner4,
settings host4, foreground4, startup5, fresh queue2, private PCM1).
No native interactive settings or linked package claim.
Merged exact shared73ed4e01 and native d24ff8f2 (mergecefdeaea),
without conflict and without historical W5 workflow import.
Retained verbatim the stronger W5 helper-level configuration_valid
and route_proven guard in fresh_queue_position plus exact fourth
native_profile_owner_fresh_queue_requires_proven_valid_route
regression. The latter checks actual private prepared stream,
zero event count, unchanged PCM extent, refused health and
original disposal, not fabricated speech or terminal. W1 caller
guard, pre-invocation cooperative stop, exact route cut and finish,
foreground and PS5.1 correction preserved. Native active purge
remains independently unqualified. All shared compatibility,
settings-only, profile receipts and file persistence tests retained.
Exact Cargo.lock unchanged from accepted common f75296a8.
Normal combined full CI with command stress and audit, OpenSpec;
W1-MAC owns one coordinated focused package workflow on direct
packaging-only child after D0 review of exact source and manifest.
No duplicate W5 focused workflow, ordinary activation, old seal
repin, founder access or public release. Preexisting 15041 corpus
deletions unchanged in worktree, no corpus history delta. Root
20GiB, /tmp3.3GiB before work; heavy qualification hosted.

## Eighth milestone: one-way private reader/settings vertical

D0 issue6 comment7527307121. Exact b7eb4725 source correction
accepted, full48132296149 attempt1 seven enabled jobs pass,
macOS portable cancelled before runner allocation (no steps);
only that exact job rerun as attempt2. Approved build-only
packaging5b397c94 direct child b7eb4725, run48134612296; audit
passed, actual both packages pending. The immutable source
and packaging pins remain unchanged by this successor.

New explicit run_with_shared_preview entry reuses original
host, native owner, C1 reducer and W2 port. Private global Full
SAPI profile and real local settings folder, actual verified
profile control, typed scoped input owner and fresh selected
output required before startup. SharedReadingOwner explicitly
opts in via supports_preview_settings and independently verifies
original native release and selected endpoint retention via
preview_settings_ready. Defaults refuse. No production caller.
Ordinary admitted commands unchanged: native scalar focus
read, original verified Activate, browse SayAll and local bypass
only. New SettingsCenter command (existing Insert+6 binding)
is admitted solely under the explicit preview policy, original
native focus or browse authority and existing reducer readiness.
No new ordinary navigation/edit/native gesture claims.

Original settings command enters the existing C1 guarded
semantic phase, one-way input cut (sticky for this session,
positive later readiness cannot rearm, original physical
pairs retain releases), retires original reading and cuts
output epoch. No repeated native invocation. Same existing
event task services original acquisition/output cancellation
and retained terminal/backing; zero shared inventory is
necessary but insufficient. Require independent native owner
ready and actual fresh selected output health before opening
existing Settings Center. Bounded transition/readiness
deadlines 10s each, no extension of original command/health/
provider lease or shutdown limits. Original settings command
remains charged until actual current DialogShown; failures
never publish completed. Modal filters current UI only,
does not reduce ordinary source observations, no new page/
focus/output acquisition or settings fallback. Existing
native apply/verified receipt and persistence/recovery
workflow, statuses acknowledged, then exit and explicit
restart to ordinary reader; no automatic rearm. Independent
stop, actual original drain, source shutdown and UI fault
semantics preserved. Other host lanes and existing seals
unchanged. Startup recovery status deferred to modal rather
than an unsolicited dialog in the reader phase. No claimed
actual physical input, native navigation/edit or acoustic
acceptance. W1 must implement original native owner transition
and scoped physical route before linked private preview.

Two new controlled end-to-end regressions: actual C1 inherited
SettingsCenter pair on old vs new route, original releases
after sticky cut, later readiness cannot rearm; actual C1
command -> existing FocusRouteDriver -> original charged
W2 dispatch/cancel -> independent controlled native readiness
and fresh health -> existing Settings Center shown receipt ->
exact ProfileOwner replacement and actual TOML save/restart,
status acknowledgement and no rearm. Controlled no-playback
manager, not OS SAPI proof. Existing targeted workflow expanded
only for shared changes on authoritative integration branch;
full combined normal CI after native adapter reconciliation.
No dependency/lock changes, no global hook enablement,
no duplicate package or activation. Stock equal-text
notification limitation remains explicit pending real causal
provenance; no dedup bypass. Corpus15041 preexisting unstaged
deletions retained untouched.

### Eighth milestone exact original activation cut

Hosted83eb9405/48137293531 passed catalog7, core4 and runtime8
(19 total), including both new controlled preview regressions.
Exact previous b7eb full48132296149 attempt2 all8 enabled PASS.
Windows build-only5b397c94 actual48134612296 all3 PASS and both
bundles independently verified; separate supervised execution
requires D0/W5. No repin. Founder present and benign Ctrl+C
preflight established by W1; exclusive W1/W5 reading slot,
W2 no guest access.

Independent review found the settings input cut followed the
C1 guard rather than being inside it. A replacement activation
could win between original guard exit and unqualified cut.
Corrected: only running SettingsCenter work can cut; serializes
with native preparation/publication and invisible key commits,
validates exact original authority, CAS original armed token
to invalid, then sticky latch and zero readiness under existing
state lock. Independent disarm/stop can defeat CAS. No native
call under lock. Cut inside original C1 reduction guard;
stale without fault records cancelled, conflict/fault records
unknown and stops, never opens modal. Existing original pairs,
drain, health, UI shown and persistence gates unchanged.
New regression commits actual original SettingsCenter, replaces
activation, proves old work cannot cut/revoke replacement or
set latch, then actual replacement command alone can cut.
Prior old/new policy and original pair tests retained.
New targeted hosted run needed; no actual physical/GUI claim.
No change to approved package, lock, corpus, native adapters
or ordinary activation. Full combined CI after native successor.
