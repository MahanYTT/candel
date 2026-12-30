#!/usr/bin/env python3
"""Build a clean registered Windows candidate locally; no tags, uploads, credentials or signing.

Three actual production-feature artifacts. Attest Cargo's successful artifact stream, verify
each copied file, render native hidden, and exercise CLI & loopback daemon in disposable data.
The resulting directory/zip appear only after verification, beside a separately retained local log.
"""
import argparse, datetime as dt, hashlib, json, os, re, shutil, struct, subprocess, sys, tempfile, time, urllib.error, urllib.request, uuid, zipfile
from pathlib import Path
HIDDEN=getattr(subprocess,"CREATE_NO_WINDOW",0)
NAMES={"candel-desktop":"Candel-Desktop.exe","candel":"candel.exe","candel-daemon":"candel-daemon.exe"}
RESERVE=8_000_000_000
def run(args,cwd,**kw):
    return subprocess.run([str(x) for x in args],cwd=cwd,check=True,creationflags=HIDDEN,**kw)
def output(argv,cwd,**kw):
    return run(argv,cwd,stdout=subprocess.PIPE,stderr=subprocess.PIPE,**kw).stdout.decode("utf-8").strip()
def sha(p):
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def utc():return dt.datetime.now(dt.timezone.utc).isoformat()
def require(test,reason):
    if not test:raise RuntimeError(reason)
def free(p):
    require(shutil.disk_usage(p).free>=RESERVE,"Insufficient space to preserve the owner's 8 GB disk reserve. No new package is being staged.")
def clean(root,ref):
    require(output(["git","rev-parse","HEAD"],root)==ref,"source revision changed")
    require(not output(["git","status","--porcelain","--untracked-files=normal"],root),"working tree is not clean")
def isolated(path):
    keys={'systemroot','windir','systemdrive','comspec','path','pathext','number_of_processors','processor_architecture','programfiles','programfiles(x86)','programw6432'}
    env={k:v for k,v in os.environ.items() if k.lower() in keys and k.lower()!='path'}
    if os.name=='nt':
        windows=Path(os.environ['SystemRoot']);env['PATH']=os.pathsep.join(map(str,(windows/'System32',windows)))
    else:env['PATH']=os.defpath
    for key,tail in [('CANDEL_DATA_DIR','data'),('TEMP','temp'),('TMP','temp'),('LOCALAPPDATA','local'),('APPDATA','roaming'),('USERPROFILE','profile'),('HOME','profile')]:
        d=path/tail;d.mkdir(exist_ok=True,parents=True);env[key]=str(d)
    env.update(CANDEL_BIND='127.0.0.1:0',RUST_LOG='info',NO_COLOR='1',NO_PROXY='127.0.0.1,localhost,::1',HTTP_PROXY='http://127.0.0.1:1',HTTPS_PROXY='http://127.0.0.1:1',ALL_PROXY='http://127.0.0.1:1')
    return env
def is_x64_unsigned(file):
    with file.open('rb') as f:
        require(f.read(2)==b'MZ','not a Windows executable')
        f.seek(60);pe=struct.unpack('<I',f.read(4))[0];f.seek(pe)
        require(f.read(4)==b'PE\x00\x00' and struct.unpack('<H',f.read(2))[0]==0x8664,'not an x64 PE binary')
        opt=pe+24;f.seek(opt);require(f.read(2)==b'\x0b\x02','not PE32+')
        f.seek(opt+112+4*8);return f.read(8)==b'\x00'*8
def verify_cli(file,root,expected):
    env=isolated(root)
    require(output([file,'--version'],root,env=env)==f'candel {expected}','unexpected CLI version')
    sample=root/'explicitly-generated-acceptance.csv'
    sample.write_text('timestamp_ns,open,high,low,close,volume\n-1,1,3,.5,2.00000001,0\n1,2,4,1,3.12345678,10\n',encoding='utf-8')
    data=json.loads(output([file,'inspect','--csv',sample,'--json'],root,env=env))
    require(data['source']=='local_csv' and data['bars']==2 and data['last_close']=='3.12345678' and data['first_timestamp_ns']=='-1' and data['last_timestamp_ns']=='1' and data['currency'] is None and data['live'] is False,'CLI price/time or provenance mismatch')
    refusal=subprocess.run([file,'inspect','--symbol','NASDAQ:AAPL','--json'],env=env,cwd=root,creationflags=HIDDEN,capture_output=True,timeout=10)
    require(refusal.returncode!=0 and not refusal.stdout,'CLI manufactured a quote or result')
    return {'version':expected,'local_rows':2,'raw_close':'3.12345678','timestamp_ns':['-1','1'],'refused_ticker_only':True}
def verify_daemon(file,root,expected,check_web=None):
    env=isolated(root);log=root/'daemon-test.log'
    with log.open('wb') as stream:
        p=subprocess.Popen([file],cwd=root,env=env,stdout=stream,stderr=subprocess.STDOUT,creationflags=HIDDEN)
        try:
            url=None
            for _ in range(150):
                require(p.poll() is None,'daemon exited before reporting its loopback address')
                text=log.read_text(encoding='utf-8',errors='replace')
                m=re.search(r'listening on http://(127\.0\.0\.1:[1-9][0-9]{0,4})',text)
                if m:url='http://'+m[1];break
                time.sleep(.04)
            require(url,'no owned ephemeral loopback port found')
            client=urllib.request.build_opener(urllib.request.ProxyHandler({}))
            with client.open(url+'/health',timeout=5) as r:
                body=json.loads(r.read(65536))
            require(body['service']=='candel-daemon' and body['version']==expected and body['status']=='ok','invalid daemon health/service version')
            with client.open(url+'/api/v1/schema/commands',timeout=5) as r:
                schema=json.loads(r.read(1_048_576))
            require(isinstance(schema,(list,dict)) and bool(schema),'actual command schema did not load')
            result={'loopback_only':True,'preexisting_accounts':False,'service':body['service'],'version':body['version'],'health':body['status'],'command_schema_loaded':True}
            if check_web is not None:result['embedded_web']=check_web(client,url)
            return result
        finally:
            if p.poll() is None:p.terminate()
            try:p.wait(4)
            except subprocess.TimeoutExpired:p.kill();p.wait(3)
def build(a):
    require(os.name=='nt','Windows staging and rendering require a real Windows system')
    require(re.fullmatch('[a-f0-9]{40}',a.expected_commit),'an exact source commit is required')
    root=a.workspace.resolve(strict=True);target=a.target_dir.resolve(strict=True)
    evidence=a.evidence_dir.resolve();evidence.mkdir(parents=True,exist_ok=True)
    ev=evidence/uuid.uuid4().hex;ev.mkdir();out=a.out.resolve();out.parent.mkdir(parents=True,exist_ok=True);zip_path=out.with_suffix('.zip') if not out.suffix else Path(str(out)+'.zip')
    require(not out.exists() and not zip_path.exists(),'choose an unused delivery directory; no existing folder/archive is overwritten')
    require(not out.is_relative_to(root) and not ev.is_relative_to(root),'keep candidate evidence and binaries outside the source checkout')
    clean(root,a.expected_commit);free(target);free(out.parent)
    git_tree=output(['git','rev-parse','HEAD^{tree}'],root)
    cargo=['cargo']+(['+'+a.toolchain] if a.toolchain else [])
    meta=json.loads(output(cargo+['metadata','--locked','--offline','--no-deps','--format-version','1'],root))
    pkgs={p['name']:p['version'] for p in meta['packages']};version=pkgs['candel-desktop']
    require(pkgs['candel-cli']==pkgs['candel-daemon']==version,'versions not in lockstep')
    args=cargo+['build','--offline','--locked','--release','--target-dir',target,'--message-format=json-render-diagnostics','-p','candel-desktop','-p','candel-cli','-p','candel-daemon','--bins']
    log=ev/'cargo-build.jsonl'
    with log.open('wb') as messages,(ev/'cargo-stderr.txt').open('wb') as err:run(args,root,stdout=messages,stderr=err)
    results={}
    for line in log.read_text(encoding='utf-8').splitlines():
        obj=json.loads(line)
        if obj.get('reason')!='compiler-artifact' or not obj.get('executable') or 'bin' not in obj['target']['kind']:continue
        name=obj['target']['name'];require(name in NAMES and name not in results,'unexpected or ambiguous binary in cargo result: '+name)
        exe=Path(obj['executable']).resolve(strict=True);require(exe.parent==target/'release','unrecognized Cargo output')
        features=obj.get('features',[]);require(not set(features)&{'native-qa','legacy-server','simulation-lab'},'test/archive features leaked into a shipping binary')
        results[name]=(exe,obj['profile'],features)
    require(results.keys()==NAMES.keys(),'did not receive all three binaries');clean(root,a.expected_commit)
    with tempfile.TemporaryDirectory(prefix='candel-verified-',dir=ev) as temp:
        stage=Path(temp)/'candidate';stage.mkdir()
        entries={}
        for name,(exe,profile,features) in results.items():
            dest=stage/NAMES[name];shutil.copyfile(exe,dest)
            require(is_x64_unsigned(dest),'unexpected signing state; this script never signs or asserts public releases')
            entries[dest.name]={'sha256':sha(dest),'bytes':dest.stat().st_size,'cargo_profile':profile,'features':features,'authenticode':'unsigned'}
        (ev/'profile').mkdir();schema=verify_daemon(stage/NAMES['candel-daemon'],ev/'profile',version)
        cli=verify_cli(stage/NAMES['candel'],ev/'profile',version)
        shell=shutil.which('pwsh') or shutil.which('powershell');require(shell,'PowerShell is required for genuine hidden native first paint')
        with (ev/'native-launch.log').open('wb') as f:run([shell,'-NoLogo','-NoProfile','-File',root/'scripts/check-native.ps1','-Executable',stage/NAMES['candel-desktop'],'-EvidenceDir',ev/'native'],root,stdout=f,stderr=subprocess.STDOUT)
        for f,e in entries.items():require(sha(stage/f)==e['sha256'],'binary changed during runtime checks')
        clean(root,a.expected_commit);free(out.parent)
        flags={k:os.environ.get(k,'workspace/toolchain default') for k in ['CARGO_PROFILE_RELEASE_LTO','CARGO_PROFILE_RELEASE_CODEGEN_UNITS','CARGO_PROFILE_RELEASE_OPT_LEVEL','CARGO_PROFILE_RELEASE_DEBUG','CARGO_PROFILE_RELEASE_INCREMENTAL']}
        release={'version':version,'source_commit':a.expected_commit,'source_tree':git_tree,'platform':'Windows x86_64','kind':'private development candidate; not signed or deployed','verified_at_utc':utc(),'compiler':output(['rustc']+(['+'+a.toolchain] if a.toolchain else [])+['--version','--verbose'],root),'cargo':output(cargo+['--version'],root),'profile':'release','profile_overrides':flags,'executables':entries,'verification':{'desktop':'production features; hidden actual GPUI cold launch and first draw','cli':cli,'daemon':schema}}
        from verify_windows_candidate import LEGAL, qualify
        for name,source in LEGAL.items():shutil.copyfile(root/source,stage/name)
        (stage/'candidate.json').write_text(json.dumps(release,indent=2,ensure_ascii=False)+'\n',encoding='utf-8')
        (stage/'START-HERE.txt').write_text(f'Candel {version} | Private Windows x64 candidate\n\nExtract this ZIP first, then open Candel-Desktop.exe. The app itself does not install a service or need administrator rights. These Windows x64 builds use the Microsoft C++ runtime. If Windows reports VCRUNTIME140.dll is missing, use the x64 Visual C++ v14 Redistributable from Microsoft:\nhttps://learn.microsoft.com/cpp/windows/latest-supported-vc-redist\nDo not download individual DLLs from other sites. For the CLI, open PowerShell in this extracted folder and run .\\candel.exe --help.\n\nFor the browser desk or mobile layout on this PC, keep private node data outside the unpacked program. In PowerShell, use your existing node data directory if you already have one. For a new local node:\n  $env:CANDEL_DATA_DIR = Join-Path $env:LOCALAPPDATA \'Candel-Node\'\n  .\\candel-daemon.exe\nDo not share the node data directory. Leave the PowerShell window open and navigate to http://127.0.0.1:8787/app/ or http://127.0.0.1:8787/mobile/. These URLs assume the default port. Stop your local node with Ctrl+C. A phone cannot reach this PC via its own 127.0.0.1; do not make the listener public just to test mobile layout.\n\nThis unsigned development build is not a public release or a broker. The public directory identifies listings, not universal quote rights. Data source, currency and observation date must be checked for each instrument.\n\nSource: {a.expected_commit}\nSee candidate.json for production features, exact version, compiler settings, hashes and local verification.\n',encoding='utf-8')
        sums={f.name:sha(f) for f in sorted(stage.iterdir()) if f.is_file()};(stage/'SHA256SUMS.txt').write_text(''.join(f'{v}  {k}\n' for k,v in sums.items()),encoding='ascii')
        archive=Path(temp)/'candidate.zip'
        with zipfile.ZipFile(archive,'x',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
            for f in sorted(stage.iterdir()):z.write(f,arcname=f.name)
        with zipfile.ZipFile(archive) as z:
            require(set(z.namelist())=={f.name for f in stage.iterdir()} and z.testzip() is None,'archive member list or CRC failed')
            for n,h in sums.items():
                with z.open(n) as stream:require(hashlib.file_digest(stream,'sha256').hexdigest()==h,'archive integrity failed')
        digest=sha(archive)
        qualify(archive,digest,root,a.expected_commit,ev/'relocated-zip-proof')
        shutil.copytree(stage,out);require(all(sha(out/k)==v for k,v in sums.items()),'copy verification failed')
        # Never overwrite: the final archive is created exclusively, then the transferred bytes are checked.
        with archive.open('rb') as src,zip_path.open('xb') as dst:shutil.copyfileobj(src,dst)
        require(sha(zip_path)==digest,'delivery ZIP digest mismatch')
    (ev/'delivery.json').write_text(json.dumps({'commit':a.expected_commit,'folder':str(out),'zip':str(zip_path),'zip_sha256':digest,'bytes':zip_path.stat().st_size},indent=2),encoding='utf-8')
    print(f'Verified {version} from {a.expected_commit}: {out}\nArchive {zip_path} | SHA256 {digest}\nBuild and verification evidence: {ev}')
def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ['workspace','target-dir','out','evidence-dir']:p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--expected-commit',required=True);p.add_argument('--toolchain',default='stable-msvc');build(p.parse_args())
if __name__=='__main__':main()
