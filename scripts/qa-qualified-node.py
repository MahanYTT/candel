#!/usr/bin/env python3
"""Verify the packaged/local daemon through HTTP using only fresh, previously obtained reference
metadata. No account data, provider key, remote server, quote/order endpoint, or existing DB."""
import argparse, json, os, shutil, socket, struct, subprocess, tempfile, time
from pathlib import Path
from urllib.parse import urlencode
from urllib.request import build_opener, ProxyHandler

def main():
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--daemon',type=Path,required=True);a.add_argument('--cache-dir',type=Path,required=True);a.add_argument('--unresolved-venues',nargs='*',default=[],help='Optional venue:ticker omissions independently established for this same snapshot');opt=a.parse_args()
    daemon=opt.daemon.resolve(strict=True);source=opt.cache_dir.resolve(strict=True);http=build_opener(ProxyHandler({}))
    with tempfile.TemporaryDirectory(prefix='candel-exact-directory-') as tmp:
        base=Path(tmp);cache=base/'market-directory-v1';cache.mkdir()
        for f in ('stocks-v1.cache','etfs-v1.cache'):
            with (source/f).open('rb') as ch:
                assert ch.read(8)==b'CNDRIDX1' and 0<=time.time()-struct.unpack('<Q',ch.read(8))[0]<7200
            shutil.copyfile(source/f,cache/f)
        with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
        env={k:v for k,v in os.environ.items() if k.upper() in {'SYSTEMROOT','WINDIR','PATH','PATHEXT','TEMP','TMP','COMSPEC','LANG'}};
        env.update(CANDEL_DATA_DIR=str(base),CANDEL_BIND='127.0.0.1:'+str(port),RUST_LOG='error',
                   HTTPS_PROXY='http://127.0.0.1:1',HTTP_PROXY='http://127.0.0.1:1',NO_PROXY='localhost,127.0.0.1')
        p=subprocess.Popen([str(daemon)],cwd=tmp,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,
                           creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
        site='http://127.0.0.1:'+str(port)
        def get(url):return json.load(http.open(site+url,timeout=10))
        try:
            for n in range(120):
                if p.poll() is not None: raise RuntimeError('disposable node did not start')
                try:
                    with http.open(site+'/health',timeout=.4) as h:
                        if h.status==200:break
                except OSError:time.sleep(.1)
            else:raise RuntimeError('node readiness timeout')
            examples={}
            wanted={'AIR.NZ':('XNZE','AIR','NZD'),'BBCA.JK':('XIDX','BBCA','IDR'),'PTT.BK':('XBKK','PTT','THB'),'MTN.JO':('XJSE','MTN','ZAc'),'WALMEX.MX':('XMEX','WALMEX','MXN')}
            for q,v in wanted.items():
                res=get('/api/v1/market/listings?'+urlencode({'q':q,'kind':'all','page':0,'page_size':20}))
                assert not res['universe_complete'] and not res['partial'] and not res['stale']
                row,=res['listings'];actual=(row['mic_code'],row['symbol'],row['currency']);assert actual==v,(q,actual)
                assert row['reference_provider']=='twelve' and row['market_provider']=='twelve';examples[q]=actual
            for code in ('5274','6488','8299'):
                r=get('/api/v1/market/listings?'+urlencode({'q':'XTAI:'+code,'kind':'all','page_size':5}))
                row,=r['listings'];assert row['reference_provider']=='twelve' and row['market_provider']=='reference' and row['mic_code']=='XTAI' and row['symbol']==code
                assert '/reports/tpex/?q='+code in r['warning']
                for term in (code+'.TWO','ROCO:'+code):
                    otc=get('/api/v1/market/listings?'+urlencode({'q':term,'kind':'all','page_size':5}))
                    assert not otc['listings'] and 'published ROCO:'+code in otc['warning'] and '/reports/tpex/?q='+code in otc['warning']
            for q in opt.unresolved_venues:
                r=get('/api/v1/market/listings?'+urlencode({'q':q,'kind':'all','page_size':1}))
                assert not r['listings'] and 'no verified venue' in (r['warning'] or ''),q
            print(json.dumps({'actual_node_http':examples,'known_missing_venue_cases_withheld':len(opt.unresolved_venues),'reference_input':'previously captured public caches; non-loopback HTTP configured to an unused local proxy','price_calls_by_probe':0,'universe_complete':False},indent=2))
        finally:
            p.terminate()
            try:p.wait(timeout=8)
            except subprocess.TimeoutExpired:p.kill();p.wait()

if __name__=='__main__':main()
