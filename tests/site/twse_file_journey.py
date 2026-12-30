#!/usr/bin/env python3
"""Actual shipped /app/ and /mobile/ pages: real official issuer file, user controls,
all result pages and trading-data refusal. Explicit source fetch by QA only.
No account, existing browser profile, price credentials, trade or offsite upload.
"""
import argparse, csv, hashlib, io, json, math, re, threading, urllib.request
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright

parser=argparse.ArgumentParser()
choice=parser.add_mutually_exclusive_group(required=True)
choice.add_argument('--file',type=Path,help='an actual official government dataset 18419 CSV')
choice.add_argument('--fetch-official-csv',action='store_true',help='download the official CSV once, before running the browser')
parser.add_argument('--site-root',type=Path,default=Path(__file__).resolve().parents[2]/'apps/candel-site')
parser.add_argument('--channel',default='chrome')
parser.add_argument('--comparison',type=Path,help='optional independent TWSE missing-symbol details.json')
args=parser.parse_args()
limit=8*1024*1024
if args.file:
    assert args.file.stat().st_size<=limit
    wire=args.file.read_bytes()
else:
    req=urllib.request.Request('https://mopsfin.twse.com.tw/opendata/t187ap03_L.csv',headers={'User-Agent':'Candel QA (https://candel.app)','Accept':'text/csv'})
    with urllib.request.urlopen(req,timeout=22) as r: wire=r.read(limit+1)
assert 0<len(wire)<=limit
# Keep only public issuer facts used by the comparison, never log unrelated
# contact/officer fields in the raw government file.
rows={}
for r in csv.DictReader(io.StringIO(wire.decode('utf-8-sig'),newline='')):
    key,name=r['公司代號'],r['公司名稱'].strip()
    if key in rows and rows[key]!=name: raise AssertionError('Use an unambiguous source snapshot for the full-directory oracle.')
    rows[key]=name
assert '1623' in rows and len(rows)>100
expected=sorted(rows,key=str.upper)
codes=['1623']
if args.comparison:
    ref=json.loads(args.comparison.read_text(encoding='utf-8'))['benchmarks']['twse']
    codes=ref['examples']['no_same_venue_symbol']
    assert len(codes)==ref['no_same_venue_symbol'] and all(s in rows for s in codes)
source_hash=hashlib.sha256(wire).hexdigest()

class Static(SimpleHTTPRequestHandler):
    extensions_map={**SimpleHTTPRequestHandler.extensions_map,'.mjs':'text/javascript','.webmanifest':'application/manifest+json'}
    def log_message(self,*_): pass
    def __init__(self,*a,**kw):super().__init__(*a,directory=str(args.site_root),**kw)

server=ThreadingHTTPServer(('127.0.0.1',0),Static);th=threading.Thread(target=server.serve_forever,daemon=True);th.start()
origin=f'http://127.0.0.1:{server.server_port}'
try:
    with sync_playwright() as pw:
        browser=pw.chromium.launch(channel=args.channel,headless=True)
        for surface,width,height in [('app',1440,900),('mobile',390,844)]:
            ctx=browser.new_context(viewport={'width':width,'height':height},service_workers='block',reduced_motion='reduce')
            offsite=[];api=[];errors=[]
            def intercept(route):
                u=urlsplit(route.request.url)
                if u.netloc==urlsplit(origin).netloc:
                    if u.path.startswith('/api/'):api.append((route.request.method,u.path))
                    return route.continue_()
                offsite.append((route.request.method,u.hostname,u.path));route.abort()
            ctx.route('**/*',intercept)
            page=ctx.new_page();page.set_default_timeout(12000)
            page.on('pageerror',lambda exc:errors.append(str(exc)))
            page.goto(origin+'/'+surface+'/',wait_until='networkidle')
            assert page.locator('#twse-file-controls').count()==1, 'The shipping desk must mount the file controller, not a QA-only harness.'
            # The stock chart's pre-existing default boot request, if any, is
            # recorded independently; no network request is allowed as a result
            # of the file import, search/typing, page, selecting, pin or forget.
            before_offsite,before_api=len(offsite),len(api)
            page.get_by_text('Full stock and ETF directory',exact=True).click()
            page.locator('#twse-file-controls > summary').click()
            assert page.locator('#twse-file-controls a').count()==3
            page.locator('#twse-issuer-file').set_input_files({'name':'t187ap03_L.csv','mimeType':'text/csv','buffer':wire})
            page.wait_for_function("document.querySelector('#twse-file-state').textContent.includes('Nothing was uploaded.')")
            page.wait_for_function("document.querySelector('#search-status').textContent.includes('Taiwan listed issuers')")
            assert 'Download date and file authenticity are unknown' in page.locator('#dir-status').inner_text()
            assert re.search(r'\b'+str(len(rows))+r' matches',page.locator('#search-status').inner_text())
            n_pages=math.ceil(len(rows)/30);seen=[]
            for n in range(n_pages):
                if n:
                    page.locator('#next-page').click()
                    page.wait_for_function("n=>document.querySelector('#page-count').textContent==='Page '+n+' of '+document.querySelector('#goto-page').max",arg=n+1)
                got=page.locator('#results .listing').evaluate_all("ds=>ds.map(b=>[b.dataset.symbol,b.dataset.venue,b.querySelector('.name').textContent])")
                for symbol,venue,name in got:
                    assert venue=='XTAI' and rows[symbol]==name
                    seen.append(symbol)
            assert seen==expected and page.locator('#next-page').is_disabled()
            if n_pages>5:
                page.locator('#goto-page').fill('1');page.locator('#jump button').click()
                page.wait_for_function("document.querySelector('#page-count').textContent.startsWith('Page 1 of ')")
            def search(q,exact):
                page.locator('#query').fill(q);page.locator('#query').press('Enter')
                page.wait_for_function("s=>{const es=[...document.querySelectorAll('#results .listing')];return es.length===1&&es[0].dataset.symbol===s&&es[0].dataset.venue==='XTAI'}",arg=exact)
            for code in codes: search('XTAI:'+code,code)
            search(rows['1623'],'1623');page.locator('#results [data-symbol="1623"]').click()
            assert page.locator('#symbol').inner_text()=='1623' and rows['1623'] in page.locator('#identity').inner_text()
            assert 'not authenticated' in page.locator('#identity').inner_text()
            assert page.locator('#price').inner_text()=='Not available' and page.locator('#reload').is_disabled()
            assert page.locator('#quote-card').is_hidden() and page.locator('#exchange-card').is_hidden()
            assert not page.locator('#frames [data-interval]').count() and not page.locator('#bar-table tr').count()
            page.locator('#pin').click()
            assert page.locator('#pins .listing[data-symbol="1623"]').count()==1
            page.locator('#dir-filter [data-kind=etfs]').click()
            page.wait_for_function("document.querySelector('#search-status').textContent.includes('Choose All')")
            assert page.locator('#results .listing').count()==0
            page.locator('#dir-filter [data-kind=all]').click();search('1623.TW','1623')
            # Failed replacement must not erase the still active valid index.
            page.locator('#twse-issuer-file').set_input_files({'name':'bad.csv','mimeType':'text/csv','buffer':b'symbol,name\nwrong,format\n'})
            page.wait_for_function("document.querySelector('#twse-file-state').textContent.includes('previous directory is still available')")
            search('XTAI:1623','1623')
            page.locator('#forget-twse-file').click()
            page.wait_for_function("document.querySelector('#twse-file-state').textContent.includes('removed from this tab')")
            assert page.locator('#use-twse-file').is_hidden() and page.locator('#forget-twse-file').is_hidden()
            assert page.locator('#pins .listing[data-symbol="1623"]').count()==1
            page.wait_for_timeout(650)
            assert len(offsite)==before_offsite,('Local file operation triggered an external request',offsite[before_offsite:])
            assert len(api)==before_api,('Local file operation requested a server endpoint',api[before_api:])
            assert not errors,errors
            doc=page.evaluate("()=>[document.documentElement.clientWidth,document.documentElement.scrollWidth]")
            assert doc[0]==doc[1],('Horizontal overflow',doc)
            print(json.dumps({'surface':surface,'width':width,'height':height,'distinct_issuer_rows':len(seen),'all_pages':n_pages,
                  'complete_missing_code_set':len(codes) if args.comparison else None,'external_requests_during_file_flow':len(offsite)-before_offsite,
                  'server_api_requests_during_file_flow':len(api)-before_api,'page_errors':len(errors),'sha256':source_hash}))
            ctx.close()
        browser.close()
finally:server.shutdown();server.server_close();th.join()
