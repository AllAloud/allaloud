"""Repackage exactly the separately qualified portable reader; no rebuild or source inference."""
import hashlib, json, pathlib, shutil, struct, sys, zipfile

ARCHIVE_SHA = 'c68f9cf37c1262c66eac914f349ea0e3e72e73cccf75cfdbb9c773c78db7295f'
READER_SHA = '42e2686098041b871b6b324431c0a5ef846bf6a0e7809708788abb3c10eff3b0'
UI_SHA = '5a49071ebadac03e41507828774be9f126602d409eae7a379bae30b3c379e466'
SOURCE = '867decb0163aa516212d1e97485c0db0b04fbdd2'
EXACT = {'AllAloud.exe', 'AllAloudUI.exe', 'AllAloud.png', 'BUILD.json', 'LICENSE', 'NOTICE', 'Launch-AllAloud-Private-Beta.ps1', 'ONBOARDING-GUIDE.txt', 'QUALIFICATION.md', 'READ-ME-FIRST.txt', 'SOURCE_COMMIT', 'upstream-colors-NOTICE.txt', 'verify-supervised-preview.ps1', 'xa11y-IA2-LICENSE.txt', 'xa11y-LICENSE', 'SHA256SUMS'}
OWNED = ['AllAloud.exe','AllAloudUI.exe','AllAloud.png','LICENSE','NOTICE','upstream-colors-NOTICE.txt','xa11y-IA2-LICENSE.txt','xa11y-LICENSE','QUALIFICATION.md']
def sha(data): return hashlib.sha256(data).hexdigest()
def pe(data):
    assert data[:2] == b'MZ'
    off = struct.unpack_from('<I', data, 0x3c)[0]
    assert data[off:off+4] == b'PE\0\0'
    return struct.unpack_from('<H',data,off+4)[0], struct.unpack_from('<H',data,off+24+68)[0]

def main():
    archive, launcher, notice, stage = map(pathlib.Path, sys.argv[1:])
    assert sha(archive.read_bytes()) == ARCHIVE_SHA
    stage.mkdir(parents=True, exist_ok=False)
    with zipfile.ZipFile(archive) as z:
        assert set(z.namelist()) == EXACT and len(z.namelist()) == len(EXACT)
        manifest={line.split(None, 1)[1].strip():line.split(None, 1)[0] for line in z.read('SHA256SUMS').decode('utf-8-sig').splitlines() if line.strip()}
        assert set(manifest)==EXACT-{'SHA256SUMS'}
        assert all(sha(z.read(name))==digest.lower() for name,digest in manifest.items())
        assert z.read('SOURCE_COMMIT').decode().strip()==SOURCE
        build=json.loads(z.read('BUILD.json'))
        assert build['source_commit']==SOURCE and build['architecture']=='x64' and build['build_profile']=='release'
        assert build['default_reader_state']=='off-until-user-starts' and build['native_activation_performed'] is False
        for name,digest in [('AllAloud.exe',READER_SHA),('AllAloudUI.exe',UI_SHA)]:
            assert sha(z.read(name))==digest and pe(z.read(name))[0]==0x8664
        for name in OWNED: (stage/name).write_bytes(z.read(name))
        (stage/'PORTABLE-BUILD.json').write_bytes(z.read('BUILD.json'))
    assert pe(launcher.read_bytes()) == (0x8664, 2), 'launcher must be native x64 GUI subsystem'
    shutil.copyfile(launcher,stage/'AllAloudLauncher.exe')
    for name in ['READ-ME-FIRST.txt','READ-ME-RU.txt']: shutil.copyfile(pathlib.Path(__file__).with_name(name),stage/name)
    shutil.copyfile(notice,stage/'NSIS-LICENSE.txt')
    manifest={'reader_source_commit':SOURCE,'portable_archive_sha256':ARCHIVE_SHA,'architecture':'x64','default_state':'Off','signing':'unsigned private-beta installer; not Authenticode-signed','package_source_commit':__import__('subprocess').check_output(['git','rev-parse','HEAD'],text=True).strip(),'files':{p.name:sha(p.read_bytes()) for p in sorted(stage.iterdir())}}
    (stage/'INSTALLER-MANIFEST.json').write_text(json.dumps(manifest,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(manifest,indent=2))
if __name__=='__main__': main()
