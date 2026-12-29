#!/usr/bin/env python3
"""Exercise a real browser and file inputs with privately captured publisher metadata, not fixtures.
External requests are blocked. Only the two exact documented reference reads are replayed from
the local source corpus. This proves working UI/worker paths, not live browser CORS or entitlement."""
import argparse, csv, io, json, os, struct, time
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

def us_observations(docs, paths):
    # Test the artifacts we actually have, not a forever-hardcoded claim that a
    # specific listing or when-issued spelling is still present or missing.
    canon={};aliases={};folded={};exchange={'Q':'XNGS','G':'XNMS','S':'XNCM','N':'XNYS','A':'XASE','P':'ARCX','Z':'BATS','V':'IEXG','F':'TXSE'}
    for path in paths:
        with Path(path).open(encoding='utf-8-sig',newline='') as f:
            src=csv.DictReader(f,delimiter='|');nas='Symbol' in src.fieldnames
            for r in src:
                if r.get('Test Issue')!='N':continue
                code=r['Symbol' if nas else 'ACT Symbol'].strip();mic=exchange.get(r['Market Category' if nas else 'Exchange'])
                if not mic:continue
                canon[(mic,code)]=(r['Security Name'].strip(),r['ETF'])
                for a in [code]+([] if nas else [r['CQS Symbol'].strip(),r['NASDAQ Symbol'].strip()]):
                    if a: aliases.setdefault((mic,a),set()).add(code);folded.setdefault((mic,a.upper()),set()).add(code)
    candidates=[]
    identified=set()
    for wire in docs.values():
        for r in csv.DictReader(io.StringIO(wire.decode('utf-8-sig')),delimiter=';'):
            if len(r.get('mic_code',''))==4 and r.get('exchange') and r.get('currency'):identified.add((r['mic_code'],r['symbol']))
    for r in csv.DictReader(io.StringIO(docs['etf'].decode('utf-8-sig')),delimiter=';'):
        if r['country']!='United States' or r['exchange'] or r['mic_code']:continue
        matched=[(mic,k) for (mic,k),(n,t) in canon.items() if k==r['symbol'] and n==r['name'].strip() and t=='Y']
        if len(matched)==1 and matched[0] not in identified:candidates.append(matched[0])
    cases=[]
    for alias in ['TPC','TpC','TPC','KBR#']:
        m=aliases.get(('XNYS',alias),set());literal=('XNYS',alias) in canon
        if literal or len(m)==1:cases.append(('XNYS:'+alias,'XNYS',alias if literal else next(iter(m))))
    if ('XNGS','AAPL') in canon:cases.append(('XNAS:AAPL','XNGS','AAPL'))
    cases +=[(m+':'+t,m,t) for m,t in candidates]
    ambiguous=len(folded.get(('XNYS','TPC'),set()))>1 and ('XNYS','tpc') not in aliases
    return cases,candidates,ambiguous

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
        text=query('AIR.NZ','XNZE','AIR')
        assert 'Provider label:' in text and 'not NZX-verified' in text
        for board in ('NZSX','NZDX'):
            nz=page.locator('#directory-credit a[href="https://www.nzx.com/markets/'+board+'"]')
            assert nz.count()==1 and nz.get_attribute('target')=='_blank' and 'noopener' in nz.get_attribute('rel')
        # A made-up test query verifies the empty-state copy/links; no request is
        # sent to NZX and this is not evidence that an actual instrument exists.
        page.locator('#query').fill('NO-SUCH-QA-CODE.NZ')
        page.wait_for_function("document.querySelector('#search-status')?.textContent.includes('did not confirm XNZE:NO-SUCH-QA-CODE')")
        assert page.locator('#results button').count()==0
        for code in ('6488','5274','8299'):
            assert 'Provider venue: XTAI' in query('XTAI:'+code,'XTAI',code)
            for term in (code+'.TWO','ROCO:'+code):
                page.locator('#query').fill(term)
                ref=page.locator('#directory-credit a[href="/reports/tpex/?q='+code+'"]')
                page.wait_for_function("([code])=>document.querySelector('#search-status')?.textContent.includes('Check ROCO:'+code) && !document.querySelector('#results button')", arg=[code])
                assert ref.count()==1
        for code in ('006201','00679B','00687B','8349A'):
            query('XTAI:'+code,'XTAI',code)
            page.wait_for_function("document.querySelector('#results .market')?.textContent.includes('reference only')")
            for term in (code+'.TWO','ROCO:'+code):
                page.locator('#query').fill(term)
                full=page.locator('#directory-credit a[href="/reports/tpex/?scope=all&q='+code+'"]')
                page.wait_for_function("([code])=>document.querySelector('#search-status')?.textContent.includes('Check ROCO:'+code) && !document.querySelector('#results button')", arg=[code])
                assert full.count()==1 and full.get_attribute('target')=='_blank'
        page.locator('#query').fill('8299.TWO')
        page.locator('#directory-credit a[href="/reports/tpex/?q=8299"]').wait_for()
        # Import genuinely published sessions. A failed report on another page
        # must not replace a private, memory-only chart (including while offline).
        pub=Path(__file__).resolve().parents[2]/'apps/candel-site/open-data/twse-observations.json'
        sessions=json.loads(pub.read_bytes())['listings'][0]['sessions']
        fields=['date','open','high','low','close','volume']
        csv_bytes=(','.join(fields)+'\n'+'\n'.join(','.join(str(r[c]) for c in fields) for r in sessions)+'\n').encode()
        page.locator('#csv-file').set_input_files({'name':'observed-sessions.csv','mimeType':'text/csv','buffer':csv_bytes})
        page.wait_for_function("document.querySelector('#csv-state').textContent.includes('Opened') && document.querySelector('#csv-state').textContent.includes('observed-sessions.csv')")
        source_state=page.locator('#csv-state').text_content(); current_desk=page.url
        anchor=page.locator('#directory-credit a[href="/reports/tpex/?q=8299"]')
        for check in [anchor,page.locator('#directory-credit a[href="https://data.gov.tw/en/datasets/11370"]')]:
            assert check.get_attribute('target')=='_blank' and 'noopener' in check.get_attribute('rel') and 'new tab' in check.get_attribute('aria-label')
        if surface=='mobile':ctx.set_offline(True)
        with page.expect_popup() as opened: anchor.click()
        report=opened.value
        if surface=='app':
            report.wait_for_function("document.querySelector('#query')?.value==='8299' && document.querySelector('#rows th')?.textContent==='8299'")
        assert page.url==current_desk and page.locator('#csv-state').text_content()==source_state
        report.close()
        if surface=='mobile':ctx.set_offline(False)
        us_cases,unconfirmed,ambiguous=us_observations(docs,us_files)
        for mic,ticker in unconfirmed:
            query('AIR.NZ','XNZE','AIR')
            page.locator('#query').fill(mic+':'+ticker)
            page.wait_for_function("document.querySelector('#search-status')?.textContent.includes('no verified venue') && !document.querySelector('#results button')")
        assert sorted(replayed)==['etf','stocks']
        us=page.locator('#us-files')
        page.locator('summary').filter(has_text="US exchange directory file").evaluate("e => { if (!e.parentNode.open) e.click() }")
        us.set_input_files([{'name':name+'.txt','mimeType':'text/plain','buffer':Path(path).read_bytes()} for name,path in zip(('nasdaqlisted','otherlisted'),us_files)])
        page.wait_for_function("document.querySelector('#us-state')?.textContent.includes('source-identified listings')")
        for q,venue,symbol in us_cases:actual[q]=query(q,venue,symbol)
        if ambiguous:
            page.locator('#query').fill('XNYS:tpc')
            page.wait_for_function("document.querySelector('#search-status')?.textContent.includes('0 matches') && !document.querySelector('#results button')")
        assert sorted(replayed)==['etf','stocks'] and not denied and not errors,(replayed,denied,errors)
        return {'surface':surface,'labels':actual,'case_collision_checked':ambiguous,'independent_sources_for_unconfirmed_us':unconfirmed,'replayed_reference_requests':replayed,'other_external':denied,'page_errors':errors}
    finally:ctx.close()

if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.environ.get('CANDEL_CHROMIUM'));a.add_argument('--cache-dir',type=Path,required=True);a.add_argument('--us-files',nargs=2,required=True);x=a.parse_args()
    with serve() as u,sync_playwright() as pw:
        b=pw.chromium.launch(headless=True,executable_path=x.browser)
        try:
            print(json.dumps([run(b,u,p,x.cache_dir,x.us_files) for p in ('app','mobile')],ensure_ascii=True,indent=2))
        finally:b.close()
