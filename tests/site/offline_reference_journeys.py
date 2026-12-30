#!/usr/bin/env python3
"""Actual installed desk and mobile PWA, network disconnected. Traverse every row of user-supplied public
US exchange files and public Taiwan issuer snapshot; check source names and canonical codes without prices.
A minimized Taiwan QA projection is accepted explicitly: its six retained public fields are restored to
their source column names without treating it as the original wire or fetching contact/officer fields.
"""
import argparse,collections,csv,hashlib,io,json,math,os,re
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base
H=['\u516c\u53f8\u4ee3\u865f','\u516c\u53f8\u540d\u7a31','\u516c\u53f8\u7c21\u7a31','\u82f1\u6587\u7c21\u7a31','\u51fa\u8868\u65e5\u671f','\u4e0a\u5e02\u65e5\u671f']
def us(path,symbol):
    data=path.read_bytes();assert 0<len(data)<=8*1024*1024;rows=csv.DictReader(io.StringIO(data.decode('utf-8-sig')),delimiter='|')
    assert all(x in rows.fieldnames for x in (symbol,'Security Name','Test Issue'))
    return data,[(r[symbol].strip(),r['Security Name'].strip()) for r in rows if r['Test Issue']=='N']
def traverse(p,expected):
    total=len(expected);pages=math.ceil(total/30);got=[]
    assert str(total)+' match' in p.locator('#search-status').inner_text()
    for page in range(pages):
        if page>0:
            p.locator('#next-page').click()
            base.wait_text(p,'#page-count',f'Page {page+1} of {pages}')
        items=p.locator('#results .listing').evaluate_all("bs=>bs.map(b=>[b.dataset.symbol,b.querySelector('.name').textContent])")
        assert 0<len(items)<=30 and (page==pages-1 or len(items)==30)
        got.extend((item[0],item[1]) for item in items)
    assert collections.Counter(got)==collections.Counter(expected),(len(got),len(expected))
    assert p.locator('#next-page').is_disabled()
    return pages
def run(browser, url, surface, nasdaq,other,twwire,usrows,twrows):
    ctx=browser.new_context(viewport={'width':390 if surface=='mobile' else 1440,'height':844 if surface=='mobile' else 900},service_workers='allow')
    p=ctx.new_page();calls=[];errors=[];p.on('pageerror',lambda e:errors.append(str(e)))
    origin=urlsplit(url).netloc
    def track(r):
        loc=urlsplit(r.url)
        if loc.netloc and (loc.netloc!=origin or loc.path.startswith('/api/')):calls.append((r.method,loc.netloc,loc.path))
    p.on('request',track)
    # External attempts would fail here even before going offline.
    ctx.route('https://**/*',lambda r:r.abort())
    try:
        p.goto(url+'/'+surface+'/');base.wait_public_default(p)
        p.locator('#offline-copy summary').click();p.locator('#offline-save').click()
        base.wait_text(p,'#offline-state','local interface copy is installed')
        p.wait_for_function('!!navigator.serviceWorker.controller');ctx.set_offline(True);p.reload(wait_until='domcontentloaded')
        p.wait_for_function("document.querySelector('#twse-issuer-file') && navigator.onLine===false")
        p.locator('summary',has_text='Full stock and ETF directory').click()
        p.locator('summary',has_text='US exchange directory file').click()
        p.locator('#us-files').set_input_files([{'name':'nasdaqlisted.txt','mimeType':'text/plain','buffer':nasdaq},{'name':'otherlisted.txt','mimeType':'text/plain','buffer':other}])
        base.wait_text(p,'#search-status','Imported US directory')
        uspages=traverse(p,usrows)
        p.locator('#query').fill('XNYS:ABRpD');base.wait_text(p,'#search-status','1 match.')
        p.locator('#results button[data-symbol="ABR$D"]').click()
        base.wait_text(p,'#chart-notice','does not establish a chart price source');assert p.locator('#reload').is_disabled()
        p.locator('#pin').click()
        p.locator('#twse-file-controls > summary').click()
        p.locator('#query').fill('');p.locator('#twse-issuer-file').set_input_files({'name':'t187ap03_L-minimized.json','mimeType':'application/json','buffer':twwire})
        base.wait_text(p,'#search-status','Taiwan listed issuers');twpages=traverse(p,twrows)
        p.locator('#query').fill('1623.TW');base.wait_text(p,'#search-status','1 match.')
        p.locator('#results button[data-symbol="1623"]').click();base.wait_text(p,'#chart-notice','does not establish a chart price source')
        assert p.locator('#price').inner_text()=='Not available' and p.locator('#reload').is_disabled()
        p.locator('#pin').click()
        pins=p.evaluate("JSON.parse(localStorage.getItem('candel.pins.v2'))")
        assert len(pins)==2 and all(r['provider']=='reference' and not r['currency'] for r in pins)
        assert not calls and not errors,(calls,errors)
        assert p.evaluate('document.documentElement.scrollWidth <= innerWidth+1')
        return dict(route=surface,offline=True,us_expected=len(usrows),us_exact_names_and_symbols=len(usrows),
                    us_pages=uspages,tw_issuer_expected=len(twrows),tw_issuer_exact_names_and_symbols=len(twrows),
                    tw_pages=twpages,source_prices=0,provider_or_api_calls=len(calls),page_errors=len(errors))
    finally:ctx.close()
if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));a.add_argument('--site-root',type=Path);a.add_argument('--nasdaq',type=Path,required=True);a.add_argument('--other',type=Path,required=True);a.add_argument('--twse-minimal',type=Path,required=True);a.add_argument('--surface',choices=('app','mobile','both'),default='both');args=a.parse_args()
    if args.site_root:base.SITE=args.site_root.resolve(strict=True)
    nd,nr=us(args.nasdaq,'Symbol');od,orr=us(args.other,'ACT Symbol')
    obj=json.loads(args.twse_minimal.read_text(encoding='utf-8-sig'));assert obj['source']=='https://openapi.twse.com.tw/v1/opendata/t187ap03_L'
    rows=obj['rows'];cols=['code','name','short_name','english_short','as_of','listed_date']
    twraw=json.dumps([dict(zip(H,[r[c] for c in cols])) for r in rows],ensure_ascii=False).encode()
    refs=[(r['code'],r['name'].strip()) for r in rows];print(json.dumps({'nasdaq_sha256':hashlib.sha256(nd).hexdigest(),'other_sha256':hashlib.sha256(od).hexdigest(),'original_twse_wire_sha256_from_minimized_capture':obj['wire_sha256'],'twse_input':'retained public issuer fields only'}),flush=True)
    with base.serve() as url,sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=args.browser)
        try:
            for surface in (('app','mobile') if args.surface=='both' else [args.surface]):print(json.dumps(run(browser,url,surface,nd,od,twraw,nr+orr,refs)),flush=True)
        finally:browser.close()
