#!/usr/bin/env python3
"""Real browser + dedicated worker + keyboard on a 50,000-row, clearly labeled QA-only file.
No live providers or private owner data. Establishes that all rows can be inspected with a bounded DOM,
and replay/CSV never disclose hidden future observations. Optional --offline tests installed mobile shell.
"""
import argparse,hashlib,json,os,tempfile
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base

N=50000;start=1400000000000000000
head='timestamp_ns,open,high,low,close,volume'
def row(i):
    return f'{start+i},1.00000001,2,.5,1.01000000,'+('' if i%2 else '0')
def source():return ('\n'.join([head]+[row(i) for i in reversed(range(N))])+'\n').encode()
def expected(limit):return ('\r\n'.join([head]+[row(i) for i in range(limit)])+'\r\n').encode()
def check_download(p,buf,folder):
    with p.expect_download() as e:p.locator('#export').click()
    dest=folder/'observed.csv';e.value.save_as(dest);got=dest.read_bytes()
    assert got==buf,(len(got),len(buf))
    return hashlib.sha256(got).hexdigest()
def upload(p,raw,name):
    p.locator('#csv-file').set_input_files({'name':name,'mimeType':'text/csv','buffer':raw})

def run(browser, url, surface, offline, folder, snapshots):
    mobile=surface=='mobile';viewport={'width':390,'height':844} if mobile else {'width':1440,'height':900}
    ctx=browser.new_context(viewport=viewport,reduced_motion='reduce',accept_downloads=True,
        service_workers='allow' if offline else 'block')
    requests=[];errors=[];apis=[];p=ctx.new_page();workers=[]
    p.on('worker',lambda w:workers.append(urlsplit(w.url).path));p.on('pageerror',lambda e: errors.append(str(e)))
    def route(r):
        loc=urlsplit(r.request.url)
        if loc.netloc!=urlsplit(url).netloc:requests.append(loc.netloc);r.abort();return
        if loc.path.startswith('/api/'):apis.append(loc.path);r.abort();return
        r.continue_()
    ctx.route('**/*',route)
    p.add_init_script("""(() => {
      const Original=window.Worker;
      window.Worker=class extends Original{
        postMessage(data,...args){if(data?.file?.name==='QA-delayed-big.csv'){this.waiting=true;window.qaBigPaused=true;return;}return super.postMessage(data,...args);}
        terminate(){if(this.waiting)window.qaBigWorkerReleased=true;return super.terminate();}
      };
    })()""")
    try:
        p.goto(url+'/'+surface+'/');base.wait_public_default(p)
        if offline:
            p.locator('#offline-copy summary').click();p.locator('#offline-save').click()
            base.wait_text(p,'#offline-state','local interface copy is installed')
            p.wait_for_function('!!navigator.serviceWorker.controller')
            ctx.set_offline(True);p.reload(wait_until='domcontentloaded')
            p.wait_for_function("!document.getElementById('offline-save').disabled")
        p.locator('summary',has_text='Open a local price file').click()
        raw=source()
        p.evaluate("""() => document.querySelector('#csv-file').addEventListener('change',()=>{window.readStart=performance.now();window.waitGaps=[];let last=readStart;window.hm=setInterval(()=>{let now=performance.now();waitGaps.push(now-last);last=now},12)},{capture:true,once:true})""")
        # A real temporary File avoids timing the test driver's base64 serialization overhead as if it were the app.
        inputfile=folder/'QA-50000-observed-shape.csv';inputfile.write_bytes(raw)
        p.locator('#csv-file').set_input_files(inputfile)
        base.wait_text(p,'#csv-state','Opened 50000');p.wait_for_timeout(30)
        timing=p.evaluate("""() => {clearInterval(hm);return {total_ms:Math.round(performance.now()-readStart),worst_heartbeat_ms:Math.round(Math.max(0,...waitGaps))}}""")
        assert any(w.endswith(surface+'/file-worker.mjs') for w in workers),workers
        p.locator('summary',has_text='Data table and export').click()
        assert p.locator('#bar-table tr').count()==30
        assert p.locator('#bars-range').inner_text()=='Rows 1 to 30 of 50000 observations, newest first.'
        assert '.000049999 UTC' in p.locator('#bar-table tr td').first.inner_text()
        assert p.locator('#bars-newer').is_disabled() and not p.locator('#bars-older').is_disabled()
        p.locator('#bars-older').focus();p.keyboard.press('Enter')
        base.wait_text(p,'#bars-range','Rows 31 to 60')
        assert '.000049969 UTC' in p.locator('#bar-table tr td').first.inner_text()
        p.locator('#bars-page').fill('1667');p.locator('#bars-page').press('Enter')
        base.wait_text(p,'#bars-range','Rows 49981 to 50000')
        assert p.locator('#bar-table tr').count()==20 and p.locator('#bars-older').is_disabled()
        assert '.000000000 UTC' in p.locator('#bar-table tr:last-child td').first.inner_text()
        assert p.locator('#bar-table tr:last-child td').last.inner_text()=='0'
        assert p.locator('#bar-table tr:nth-last-child(2) td').last.inner_text()=='Not supplied'
        h=check_download(p,expected(N),folder)
        if snapshots:
            snapshots.mkdir(parents=True,exist_ok=True);p.locator('#bars-pages').scroll_into_view_if_needed()
            p.screenshot(path=str(snapshots/f'{surface}-{"offline" if offline else "online"}-last-20-of-50000.png'))
        # Changing table page alone does not move replay cutoff or include later source observations.
        p.locator('#replay').click();p.locator('#replay-go').fill('31');p.locator('#replay-go').press('Enter')
        base.wait_text(p,'#bars-range','Rows 1 to 30 of 31');p.locator('#bars-older').click()
        assert p.locator('#bar-table tr').count()==1
        check_download(p,expected(31),folder)
        old=p.locator('#price').inner_text()
        bad=raw+((str(start)+',1,2,.5,1,1\n').encode());upload(p,bad,'QA-invalid-too-many.csv')
        base.wait_text(p,'#csv-state','No chart was changed');assert p.locator('#price').inner_text()==old
        assert p.locator('#bars-range').inner_text()=='Rows 31 to 31 of 31 observations, newest first.'
        if not offline:
            upload(p,raw,'QA-delayed-big.csv');p.wait_for_function('window.qaBigPaused===true')
            p.locator('#open-listings button',has_text='1623').click();base.wait_public_default(p,symbol='1623')
            p.wait_for_function('window.qaBigWorkerReleased===true')
            assert p.locator('#bars-pages').is_hidden()
        assert not requests and not errors and not apis,(requests,errors,apis)
        assert p.evaluate('document.documentElement.scrollWidth <= innerWidth+1')
        return dict(route=surface,offline=offline,rows=N,actual_workers=len(workers),exported_sha=h,network_providers=0,api_requests=0,page_errors=len(errors),**timing)
    finally:ctx.close()

if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));a.add_argument('--site-root',type=Path);a.add_argument('--offline',action='store_true');a.add_argument('--snapshots',type=Path);args=a.parse_args()
    if args.site_root:base.SITE=args.site_root.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix='candel-batched-ui-') as tmp,base.serve() as url,sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=args.browser)
        try:
            for surface,off in [('app',False),('mobile',False)]+([('mobile',True)] if args.offline else []):
                print(json.dumps(run(browser,url,surface,off,Path(tmp),args.snapshots)),flush=True)
        finally:browser.close()
