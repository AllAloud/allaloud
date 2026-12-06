from pathlib import Path
import csv,json,hashlib,zipfile,struct,collections,subprocess
root=Path.cwd()
arch=root/'docs/allaloud/architecture'
out=root/'docs/allaloud/qualification'
out.mkdir(exist_ok=True)
e=root.parent/'allaloud-preview-qualification-evidence'/'47671617288'
sha='88d6ac5845cf0896e40bd6e66e2af26e6cb262f8'
run='47671617288'
def digest(b): return hashlib.sha256(b).hexdigest()
def read_csv(n):
    with (arch/n).open(newline='') as f:return list(csv.DictReader(f))
def write_csv(n,rows):
    with (out/n).open('w',newline='') as f:
        w=csv.DictWriter(f,fieldnames=list(rows[0]),lineterminator="\n");w.writeheader();w.writerows(rows)
caps=read_csv('capabilities.csv');cases=read_csv('acceptance-catalog.csv');sources=read_csv('source-crosswalk.csv');variants=read_csv('supplementary-acceptance.csv')
assert tuple(map(len,(caps,cases,sources,variants)))==(129,129,331,117)
assert len({c['capability_id'] for c in caps})==129
assert len({s['source_id'] for s in sources})==331
cm={c['capability_id']:c for c in cases}
assert set(cm)=={c['capability_id'] for c in caps}
assert len({v['variant_id'] for v in variants})==117
refs=collections.defaultdict(list)
for v in variants: refs[v['source_id']].append(v['variant_id'])
for s in sources:
    assert set(s['canonical_ids'].split(';'))<=set(cm)
assert set(refs)<={s['source_id'] for s in sources}
coverage=json.loads((e/'consolidated-windows-coverage/coverage.json').read_text())
assert coverage['commit']==sha and str(coverage['run_id'])==run and str(coverage['run_attempt'])=='1'
assert not coverage['complete_native_acceptance'] and not coverage['configured_suites_complete']
assert len(coverage['suites'])==68
suites={(s['arch'],s['suite']):s for s in coverage['suites']}
def notes(a,names):
    return '; '.join(n+': '+suites[(a,n)]['status']+' '+json.dumps(suites[(a,n)]['counts'],sort_keys=True,separators=(',',':')) for n in names if (a,n) in suites)
maps={
'AA-RUN-01':['Desktop','Package','Speech'],'AA-RUN-02':['Recovery','Switch'],'AA-RUN-03':['Emergency','Crash','Recovery'],'AA-RUN-04':['Storm','Performance','LargeDocument'],
'AA-OBJ-01':['Desktop','Advanced'],'AA-OBJ-02':['Desktop','Advanced'],'AA-OBJ-03':['Desktop'],'AA-OBJ-04':['Advanced'],
'AA-API-01':['FirefoxProviders','Desktop'],'AA-API-02':['FirefoxProviders','Chess'],'AA-API-03':['Recovery','FirefoxProviders'],
'AA-EVT-01':['Storm'],'AA-EVT-02':['Notification'],'AA-EVT-03':['Desktop','Keyboard'],
'AA-KEY-01':['Profiles','Keyboard'],'AA-KEY-02':['Keyboard'],'AA-KEY-03':['Keyboard'],'AA-KEY-04':['Keyboard'],'AA-KEY-05':['Emergency','Recovery'],
'AA-NAV-01':['Desktop','ChromeModes'],'AA-NAV-02':['Desktop'],'AA-NAV-03':['LargeDocument'],'AA-NAV-04':['Desktop','Switch'],
'AA-TXT-01':['Notepad','Advanced'],'AA-TXT-02':['Notepad'],'AA-TXT-03':['Notepad','Advanced'],'AA-TXT-04':['Advanced'],'AA-TXT-05':['Notepad'],
'AA-WEB-01':['ChromeModes','EdgeModes'],'AA-WEB-02':['LargeDocument','Chrome','Edge'],'AA-WEB-03':['Chrome','Edge','ChromeLandmarks','EdgeLandmarks'],'AA-WEB-04':['Chrome','Edge'],'AA-WEB-05':['Chrome','Edge'],'AA-WEB-06':['Chrome','Edge'],'AA-WEB-07':['Chrome','Edge','FirefoxProviders'],'AA-WEB-08':['Chrome','Edge'],
'AA-SPK-01':['Parity','Desktop'],'AA-SPK-02':['Speech','Emergency'],'AA-SPK-03':['Speech'],'AA-SPK-04':['Speech','Parity'],'AA-SPK-05':['Speech'],'AA-SPK-06':['Protected'],'AA-SPK-07':['Desktop'],'AA-SPK-09':['Profiles'],
'AA-APP-01':['Explorer','Settings','Switch'],'AA-APP-06':['Electron','Tauri','Chess'],'AA-APP-07':['Console'],'AA-APP-09':['Electron','Tauri','ChessHidden'],
'AA-CFG-01':['OwnUi','Settings'],'AA-CFG-02':['Profiles'],'AA-CFG-03':['OwnUi'],'AA-CFG-05':['Package'],
'AA-SEC-01':['Recovery','Switch'],'AA-SEC-02':['Protected','Emergency'],'AA-SEC-03':['Protected'],'AA-SEC-05':['Package','Recovery'],'AA-SEC-06':['Speech'],
'AA-VAL-01':['Parity'],'AA-VAL-02':['Speech'],'AA-PER-01':['Performance'],'AA-PER-02':['LargeDocument','Performance','Storm'],'AA-PER-03':['Recovery','Crash','Storm'],
'AA-NAV-DIALOG':['Desktop','Advanced'],'AA-NAV-MENU':['Advanced'],'AA-KEY-CTX':['Keyboard','ChromeModes'],'AA-KEY-PROFILE':['Profiles'],'AA-TXT-PROVIDER':['Notepad','FirefoxProviders'],
'AA-INGRESS':['Storm','LargeDocument'],'AA-EPOCH':['Recovery','Switch'],'AA-ADDR':['ChromeAddress','EdgeAddress'],'AA-ECHO':['Notification','Chess','Console'],'AA-VOICE':['Speech'],'AA-BB':['Chess','ChessHidden'],'AA-ARCH':['Package']}
fails={'AA-EVT-02','AA-PER-02','AA-INGRESS','AA-WEB-02'}
native_scoped={'AA-ADDR','AA-ARCH','AA-VAL-01'}
mnotes={'AA-MAC-AX':'Isolated 67af09f4 native full-field and structural fixture; run 47588203362; not integrated.',
'AA-MAC':'Isolated native API and passive fixture; physical input/audio/VoiceOver not run.',
'AA-API-03':'Isolated 6b1ee72a scalar broker run 47589305331; no general authority.',
'AA-NAV-03':'Local 2d0c61ac five portable committed-reading scenarios reported, not independently accessible.',
'AA-PER-02':'Isolated 67af09f4 1.1M UTF16 field traversal; no general revision or integrated recovery.',
'AA-SEC-03':'Historical guarded synthetic AX denial; no real permission revocation or complete cross-provider privacy.'}
lnotes={'AA-API-03':'Isolated 6a079692 connection retirement run 47622548798; general provider authority not qualified.',
'AA-INGRESS':'Isolated original shared retirement under writer contention; no general live acquisition.',
'AA-EPOCH':'Isolated 6a079692 negative retirement; no production positive authority.',
'AA-PER-02':'Native allocation and GTK mutation limits remain open; fixture reservations not comprehensive memory ceiling.'}
rows=[]
for c in caps:
    id=c['capability_id'];base=c['baseline_state_class'];scope=c['platform_applicability']
    deferred=c['disposition']=='Intentionally defer'
    maconly=scope.lower().startswith('macos only')
    winonly=id=='AA-API-01'
    for p in ['windows_x64','windows_arm64','macos_apple_silicon','linux_x11']:
        a='x64' if p=='windows_x64' else 'arm64'
        win=p.startswith('windows')
        st='';assess='NOT RUN';evidence='';tier='none';limit='No complete canonical case verified at the exact candidate.'
        if deferred or (maconly and p!='macos_apple_silicon') or (winonly and not win):
            st='Unsupported';assess='DEFERRED' if deferred else 'NOT APPLICABLE';limit='Deferred preview scope or explicit platform applicability; not a platform impossibility claim.'
        elif win:
            if base.startswith('Specified'):
                limit='Target implementation not established; no evidence to assign implementation maturity.'
            else:
                st='Inherited, not qualified' if base.startswith(('Partial/inherited','Implemented but')) else 'Implemented, not qualified'
                tier='source register only'
            evidence=notes(a,maps.get(id,[]))
            if evidence: tier='exact hosted suite; related only, not full canonical case'
            if id in fails or (id=='AA-ADDR' and a=='arm64') or (id=='AA-WEB-07' and a=='arm64'):
                st='Failed';assess='FAIL';limit='Related required assertion failed; downstream/other provider coverage remains incomplete.'
            elif id in native_scoped:
                st='Portable qualified' if id=='AA-VAL-01' else 'Native fixture qualified'
                limit='Scoped fixture/replay evidence only; complete canonical gate NOT RUN.'
            if id=='AA-WEB-07' and a=='x64':assess='BLOCKED';limit='Firefox foreground prerequisite blocked; downstream provider assertions not reached.'
            if id in ('AA-VAL-02','AA-SPK-05'):assess='BLOCKED';limit='Acoustic assertions blocked; API callbacks not actual sound.'
            if id=='AA-BB':limit='Synthetic chess only; actual BlindBase task not run.'
        else:
            n=(mnotes if p=='macos_apple_silicon' else lnotes).get(id)
            if n:
                st='Implemented, not qualified';tier='historical/isolated';evidence=n
            else:
                limit='Exact platform implementation maturity not independently established; blank is deliberately unknown, never PASS or unsupported.'
        rows.append(dict(capability_id=id,platform=p,purpose=c['purpose'],canonical_case=cm[id]['test_id'],source_ids=c['source_ids'],priority=c['priority'],applicability=scope,status=st,canonical_outcome=assess,evidence_tier=tier,related_evidence=evidence,limitation=limit,baseline_state=base,reader_sha=sha,hosted_run=run if win and evidence else ''))
assert len(rows)==516
write_csv('w5-capability-matrix.csv',rows)
ledger=[]
for s in sources:
    deferred='deferred' in s['scope_gate'].lower()
    for p in ('windows_x64','windows_arm64','macos_apple_silicon','linux_x11'):
        ledger.append(dict(source_id=s['source_id'],platform=p,canonical_ids=s['canonical_ids'],canonical_acceptance_ids=s['canonical_acceptance_ids'],source_scope=s['applicability'],gate=s['scope_gate'],variant_ids=';'.join(refs[s['source_id']]),assertion=s['source_acceptance_detail'],native_obligation=s['native_obligation'],shared_obligation=s['shared_obligation'],outcome='DEFERRED' if deferred else 'NOT RUN',reason='No independently matched full source-specific assertion; related canonical/fixture failures retained separately.',reader_sha=sha))
write_csv('w5-source-obligation-ledger.csv',ledger)
# Preserve all actual scenario outcomes; do not hand-edit evidence or copy raw speech text.
scenarios=[]
for s in coverage['suites']:
    for a in s['scenarios']:
        scenarios.append(dict(platform='windows_'+s['arch'],suite=s['suite'],scenario=a['name'],outcome=a.get('classification',a['status']),evidence_layer=a.get('evidence_layer',''),reader_sha=sha,run_id=run,attempt='1'))
write_csv('w5-hosted-scenario-index.csv',scenarios)
packages={}
for a,expected,artifact in [('x64',0x8664,15997495938),('arm64',0xaa64,15997441756)]:
    p=next((e/('allaloud-experimental-windows-'+a)).glob('*.zip'))
    with zipfile.ZipFile(p) as z:
        assert z.testzip() is None
        manifest=json.loads(z.read('BUILD.json'))
        assert manifest['commit']==manifest['compiled_commit']==sha and manifest['architecture']==a and manifest['pe_machine']==expected
        hashes={}
        for line in z.read('SHA256SUMS.txt').decode().splitlines():
            h,n=line.split(None,1);n=n.strip();assert digest(z.read(n))==h;hashes[n]=h
        assert set(hashes)==set(z.namelist())-{'SHA256SUMS.txt'}
        assert len(hashes)==12
        for n in ('okur.exe','okur-ui.exe'):
            b=z.read(n);offset=struct.unpack_from('<I',b,60)[0]
            assert b[:2]==b'MZ' and b[offset:offset+4]==b'PE\0\0' and struct.unpack_from('<H',b,offset+4)[0]==expected
        packages[a]=dict(artifact_id=artifact,zip_sha256=digest(p.read_bytes()),manifest=manifest,verified_internal_file_count=len(hashes),both_PE_machine_verified=True,zip_crc_verified=True)
summary=dict(reader_sha=sha,run=run,attempt=1,source_hashes={n:digest((arch/n).read_bytes()) for n in ('capabilities.csv','acceptance-catalog.csv','source-crosswalk.csv','supplementary-acceptance.csv')},canonical_capabilities=len(caps),matrix_rows=len(rows),unique_source_obligations=len(sources),source_platform_rows=len(ledger),supplemental_variants=len(variants),suite_status=dict(collections.Counter(s['status'] for s in coverage['suites'])),scenario_outcomes=dict(collections.Counter(s['outcome'] for s in scenarios)),matrix_status={p:dict(collections.Counter(r['status'] or 'UNKNOWN' for r in rows if r['platform']==p)) for p in ('windows_x64','windows_arm64','macos_apple_silicon','linux_x11')},coverage_sha256=digest((e/'consolidated-windows-coverage/coverage.json').read_bytes()),packages=packages,product_gate=False)
# Supplemental cases, exact package fingerprint and hosted successor receipts.
platforms=('windows_x64','windows_arm64','macos_apple_silicon','linux_x11')
write_csv('w5-supplementary-ledger.csv',[dict(platform=p,**v,independent_outcome='NOT RUN') for v in variants for p in platforms])
# PowerShell uses literal backslash+n in the pinned script, not linefeeds.
paths='Cargo.toml Cargo.lock rust-toolchain.toml .cargo .gitattributes crates corpus packaging README.md LICENSE NOTICE tests/windows/build-inputs.ps1 tests/windows/native-artifact.ps1'.split()
tree=subprocess.check_output(['git','ls-tree',sha,'--',*paths]).decode().splitlines()
fingerprint=digest((r'\n'.join(tree)+r'\nrelease --locked --bin okur --bin okur-ui --bin okur-lab;incremental=0;schema=2').encode())
for a,p in packages.items():
    assert p['manifest']['build_inputs']==fingerprint
    zpath=next((e/('allaloud-experimental-windows-'+a)).glob('*.zip'))
    with zipfile.ZipFile(zpath) as z:
        binary_hashes={n:digest(z.read(n)) for n in ('okur.exe','okur-ui.exe')}
    for s in coverage['suites']:
        b=s.get('build')
        if s['arch']==a and b:
            assert b['commit']==b['compiled_commit']==sha and b['build_inputs']==fingerprint
            assert all(b['executable_hashes'][n]==h for n,h in binary_hashes.items())
    p['executable_hashes_cross_checked_against_coverage']=binary_hashes
summary['build_inputs_independently_recomputed']=fingerprint
summary['supplementary_platform_rows']=len(variants)*4
summary['common_ci']={'run_id':47671491316,'conclusion':'success'}
successor=e.parent/'47673821750/consolidated-windows-coverage/coverage.json'
d=json.loads(successor.read_text())
assert d['commit']=='0db8b47ddfb68eac018dfc60842dbaa7d4d74ada' and str(d['run_id'])=='47673821750' and str(d['run_attempt'])=='1'
assert not d['complete_native_acceptance']
summary['successor']={'sha':d['commit'],'run_id':47673821750,'attempt':1,'conclusion':'failure','suite_status':dict(collections.Counter(s['status'] for s in d['suites'])),'coverage_sha256':digest(successor.read_bytes())}
appfile=e.parent/'47673659891/consolidated-windows-coverage/coverage.json'
app=json.loads(appfile.read_text())
assert app['commit']=='679ed81d8b0b7626f09e50152c39269cf9c25c8b' and str(app['run_id'])=='47673659891' and str(app['run_attempt'])=='1'
assert not app['complete_native_acceptance']
actual=[]
for s in app['suites']:
    for x in s['scenarios']:
        if x['name'] in ('notepad-save-effect','explorer-rename-effect','windows-settings-focus-stability','console-input-delivered','console-independent-output','console-provenance'):
            actual.append(dict(platform='windows_'+s['arch'],suite=s['suite'],scenario=x['name'],outcome=x.get('classification',x['status']),reader_sha=app['commit'],run_id=47673659891,attempt=1))
assert len(actual)==12
write_csv('w5-isolated-app-effects.csv',actual)
summary['isolated_app_effects']={'sha':app['commit'],'run_id':47673659891,'attempt':1,'product_gate':False,'coverage_sha256':digest(appfile.read_bytes()),'records':len(actual)}
# Preserve exact integrated DP gates as a separate register; partial evidence never PASS.
dp={
'DP-01':('NOT RUN','FAIL','Package/desktop/recovery fixtures passed; complete readiness and manual rollback not run. ARM64 startup exit in Firefox; not universal startup failure.'),
'DP-02':('NOT RUN','NOT RUN','Desktop and Advanced 20/20 each; full native focus task and no unrelated duplicate gate incomplete.'),
'DP-03':('NOT RUN','NOT RUN','Notepad fixture passed; Unicode actual caret/selection/deletion gate not run.'),
'DP-04':('FAIL','FAIL','LargeDocument readiness timeout and reader exit 1, 21 downstream assertions not reached per arch.'),
'DP-05':('NOT RUN','NOT RUN','Recovery 11/11, Crash 9/9, Emergency 5/5 each; physical interruption and late original output acceptance incomplete.'),
'DP-06':('BLOCKED','FAIL','Chrome/Edge ordinary fixtures passed; x64 Firefox foreground blocked; ARM64 Edge address and Firefox startup failed.'),
'DP-07':('NOT RUN','NOT RUN','Settings/OwnUi fixture passes, complete keyboard voice/rate/persistence/rollback not run.'),
'DP-08':('BLOCKED','BLOCKED','Speech 5 pass/2 blocked each; no attributable actual endpoint, physical audio not measured.'),
'DP-09':('NOT RUN','NOT RUN','Chess and ChessHidden passed; actual BlindBase not run.'),
'DP-10':('NOT RUN','NOT RUN','Protected 9/9 each; complete incumbent coexistence and all cache/export privacy variants not run.'),
'DP-11':('NOT RUN','NOT RUN','Actual ZIP/PE/hash/fingerprint verified; prior-package restoration and manual accessibility not run.'),
'DP-12':('FAIL','FAIL','LargeDocument faults and exits on both; no safe bounded completion demonstrated; other boundary variants unrun.'),
'DP-13':('DEFERRED','DEFERRED','Deferred modalities/extensions/compositor; no support claim.'),
}
dp_source=subprocess.check_output(['git','show','807b319a:docs/allaloud/architecture/developer-preview-acceptance.csv']).decode().splitlines()
dp_rows=[]
for case in csv.DictReader(dp_source):
    x,y,detail=dp[case['id']]
    for p,o in zip(platforms,(x,y,'DEFERRED' if case['id']=='DP-13' else 'NOT RUN','DEFERRED' if case['id']=='DP-13' else 'NOT RUN')):
        dp_rows.append(dict(id=case['id'],capability=case['capability'],platform=p,oracle=case['acceptance_oracle'],owner=case['owner'],outcome=o,evidence=detail if p.startswith('windows') else 'No exact integrated native workflow/physical evidence; isolated owner work not transferred.',reader_sha=sha,run_id=run if p.startswith('windows') else ''))
assert len(dp_rows)==52
write_csv('w5-preview-gates.csv',dp_rows)
summary['preview_gate_rows']=len(dp_rows)
summary['isolated_common_successor']={'sha':'f5276bf28ad80840affb066307a08740cc39c0a4','open_spec_run':47678231448,'open_spec_conclusion':'success','ci_run':47678222935,'ci_status_at_review':'in_progress','native_matrix':'NOT RUN','product_gate':False}
(out/'w5-evidence-receipt.json').write_text(json.dumps(summary,indent=2)+'\n')
print(json.dumps(summary,indent=2))
