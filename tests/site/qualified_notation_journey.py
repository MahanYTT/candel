#!/usr/bin/env python3
"""Exercise a real browser and file inputs with privately captured publisher metadata, not fixtures.
External requests are blocked. Only the two exact documented reference reads are replayed from
the local source corpus. This proves working UI/worker paths, not live browser CORS or entitlement."""
import argparse, datetime, json, os, struct, time
from pathlib import Path
from urllib.parse import urlsplit, parse_qs
from playwright.sync_api import sync_playwright
from browser_smoke import serve

def load_cache(root,kind):
    data=(root/('stocks-v1.cache' if kind=='stocks' else 'etfs-v1.cache')).read_bytes()
    assert data[:8]==b'CNDRIDX1'
    seen=struct.unpack('<Q',data[8:16])[0]
    assert 0<=time.time()-seen<7200
    return data[16:]

def run(browser, url, surface, root, us_files):
    ctx=browser.new_context(viewport={'width':390 if surface=='mobile' else 1440,'height':844 if surface=='mobile' else 900},service_workers='block')
    page=ctx.new_page(); replayed=[]; denied=[]; errors=[]
    docs={k:load_cache(root,k) for k in ('stocks','etf')}
    page.on('pageerror',lambda e: errors.append(str(e)))
    def route(r):
        here=urlsplit(r.request.url)
        if here.scheme in ('blob','data') or r.request.url.startswith(url+'/'): return r.continue_()
        kind=here.path.lstrip('/')
        if here.hostname=='api.twelvedata.com' and here.scheme=='https' and r.request.method=='GET' and kind in docs and parse_qs(here.query)=={'format':['CSV']}:
            replayed.append(kind)
            return r.fulfill(status=200,headers={'Access-Control-Allow-Origin':'*','Content-Type':'text/csv; charset=utf-8'},body=docs[kind])
        denied.append((here.hostname,here.path));return r.abort()
    ctx.route('**/*',route)
    try:
        page.goto(f'{url}/{surface}/')
        page.locator('#load-dir').locator('xpath=ancestor::details').first.locator(':scope > summary').evaluate('e=>{if(!e.parentNode.open)e.click()}')
        page.locator('#load-dir').click()
        page.wait_for_function("document.querySelector('#load-dir')?.textContent.includes('Refresh')",timeout=60000)
        results=page.locator('#results button')
        actual={}
        def query(q,venue,symbol):
            page.locator('#query').fill(q)
            page.wait_for_function("""([mic,code])=>{
                const b=document.querySelectorAll('#results button');
                return b.length===1 && b[0].dataset.venue===mic && b[0].dataset.symbol===code;
            }""",arg=[venue,symbol],timeout=15000)
            return results.first.inner_text()
        for q,venue,symbol in [('AIR.NZ','XNZE','AIR'),('BBCA.JK','XIDX','BBCA'),('PTT.BK','XBKK','PTT'),('MTN.JO','XJSE','MTN'),('WALMEX.MX','XMEX','WALMEX')]:
            actual[q]=query(q,venue,symbol)
        assert sorted(replayed)==['etf','stocks']
        us=page.locator('#us-files')
        page.locator('summary').filter(has_text="US exchange directory file").evaluate("e => { if (!e.parentNode.open) e.click() }")
        us.set_input_files([{'name':name+'.txt','mimeType':'text/plain','buffer':Path(path).read_bytes()} for name,path in zip(('nasdaqlisted','otherlisted'),us_files)])
        page.wait_for_function("document.querySelector('#us-state')?.textContent.includes('source-identified listings')")
        for q,venue,symbol in [('XNYS:TPC','XNYS','TPC'),('XNYS:TpC','XNYS','T$C'),('XNYS:TPC','XNYS','TPC'),('XNYS:KBR#','XNYS','KBR.V'),('XNAS:AAPL','XNGS','AAPL')]:
            actual[q]=query(q,venue,symbol)
        page.locator('#query').fill('XNYS:tpc')
        page.wait_for_function("document.querySelector('#search-status')?.textContent.includes('0 matches') && !document.querySelector('#results button')")
        assert sorted(replayed)==['etf','stocks'] and not denied and not errors,(replayed,denied,errors)
        return {'surface':surface,'labels':actual,'ambiguous_hidden':True,'replayed_reference_requests':replayed,'other_external':denied,'page_errors':errors}
    finally:ctx.close()

if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.environ.get('CANDEL_CHROMIUM'));a.add_argument('--cache-dir',type=Path,required=True);a.add_argument('--us-files',nargs=2,required=True);x=a.parse_args()
    with serve() as u,sync_playwright() as pw:
        b=pw.chromium.launch(headless=True,executable_path=x.browser)
        try:
            print(json.dumps([run(b,u,p,x.cache_dir,x.us_files) for p in ('app','mobile')],ensure_ascii=True,indent=2))
        finally:b.close()
