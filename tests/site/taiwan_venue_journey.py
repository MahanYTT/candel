#!/usr/bin/env python3
"""Reopen four exact rows from a genuine vendor directory, then exercise the static desk's venue guard.
No remote traffic, no real price key: any non-local call is intercepted before it leaves this browser.
"""
import argparse,csv,json,os
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base

def read_pins(source):
    with source.open(encoding='utf-8-sig',newline='') as f:
        rows=[r for r in csv.DictReader(f,delimiter=';') if r['mic_code']=='XTAI' and r['symbol'] in {'6488','5274','8299','2330'}]
    assert len(rows)==4 and len({r['symbol'] for r in rows})==4
    return [dict(provider='twelve',symbol=r['symbol'],name=r['name'],exchange=r['exchange'],mic=r['mic_code'],country=r['country'],currency=r['currency'],type=r['type']) for r in rows]

def run(browser, url, surface, pins, mixed, extra=None, skip_links=False):
    ctx=browser.new_context(viewport={'width':390 if surface=='mobile' else 1440,'height':844},service_workers='block');p=ctx.new_page()
    seen=[];api=[];errors=[];p.on('pageerror',lambda e: errors.append(str(e)))
    origin=urlsplit(url).netloc
    def intercept(route):
        u=urlsplit(route.request.url)
        if u.netloc!=origin:
            seen.append(u.path);route.fulfill(status=403,headers={'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*'},content_type='application/json',body='{}');return
        if u.path.startswith('/api/'):api.append(u.path);route.abort();return
        if mixed and u.path=='/open-data/tpex-venue-evidence.json':
            original=route.fetch().json();original['twse_source_sha256']='0'*64;route.fulfill(json=original);return
        route.continue_()
    ctx.route('**/*',intercept)
    p.add_init_script("localStorage.setItem('candel.pins.v2',"+json.dumps(json.dumps(pins))+")")
    try:
        p.goto(url+'/'+surface+'/');base.wait_public_default(p)
        p.locator('#connection summary').click();p.locator('#key').fill('qa-local-no-financial-provider');p.locator('#key-form').evaluate('(form)=>form.requestSubmit()')
        allrows=p.request.get(url+'/open-data/tpex-venue-evidence.json').json()
        latest=allrows['session_date'];codes=['6488','5274','8299']+list(extra or {});opened=0
        for code in codes:
            p.locator('#pins button.listing[data-symbol="'+code+'"]').click()
            base.wait_text(p,'#chart-notice','could not be matched' if mixed else 'provider XTAI label conflicts')
            assert p.locator('#price').inner_text()=='Not available' and p.locator('#quote-card').is_hidden() and p.locator('#exchange-card').is_hidden()
            assert p.locator('#bar-table tr').count()==0 and p.locator('#export').is_disabled()
            a=p.locator('#source-credit a');dest='https://data.gov.tw/en/datasets/11370' if mixed and len(code)!=4 else '/reports/tpex/?q='+code
            assert a.get_attribute('href')==dest and a.get_attribute('target')=='_blank'
            if not mixed and not skip_links:
                assert latest in p.locator('#chart-notice').inner_text()
                expected=(extra or {}).get(code) or next(r for r in allrows['rows'] if r[0]==code)
                with ctx.expect_page() as page:a.click()
                report=page.value;report.wait_for_load_state('domcontentloaded');base.wait_text(report,'#edition',latest)
                assert report.locator('#query').input_value()==code and report.evaluate('window.opener===null')
                row=report.locator('#rows tr').filter(has=report.locator('th[scope="row"]',has_text=code))
                assert row.count()==1 and row.locator('th,td').all_inner_texts()==['Not reported' if x is None else str(x) for x in expected]
                assert p.locator('#symbol').inner_text()==code and p.locator('#price').inner_text()=='Not available'
                report.close();opened+=1
            p.locator('#reload').click();base.wait_text(p,'#chart-notice','withheld' if mixed else 'provider XTAI label conflicts')
            # Include direct DOM activation of hidden/disabled source actions: none may initiate a quote.
            p.locator('#quote-read').evaluate('b=>b.click()');p.locator('#exchange-close').evaluate('b=>b.click()')
            assert seen==[] and api==[],(code,seen,api)
        for control in (['2330','0050'] if extra else ['2330']):
            before=len(seen);p.locator('#pins button.listing[data-symbol="'+control+'"]').click()
            if mixed:
                base.wait_text(p,'#chart-notice','could not be matched');assert not seen
            else:
                p.wait_for_function("document.getElementById('chart-notice').textContent.includes('connected plan') || document.getElementById('chart-notice').textContent.includes('could not')")
                assert len(seen)==before+1 and all(s=='/time_series' for s in seen),(seen,p.locator('#chart-notice').inner_text())
        p.locator('#open-listings button',has_text='2330').click();base.wait_public_default(p)
        assert not errors and not api,(errors,api)
        return {'surface':surface,'mixed_editions':mixed,'blocked_official_codes':codes,'real_source_deep_links_opened':opened,'requests_for_blocked':0,'valid_XTAI_control_intercepted':len(seen),'real_external_calls':0,'page_errors':0}
    finally:ctx.close()
if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));a.add_argument('--site-root',type=Path);a.add_argument('--vendor-stock-csv',required=True,type=Path);a.add_argument('--vendor-etf-csv',type=Path);a.add_argument('--official-tpex-csv',type=Path);a.add_argument('--skip-deep-links',action='store_true');args=a.parse_args()
    if args.site_root:base.SITE=args.site_root.resolve(strict=True)
    pins=read_pins(args.vendor_stock_csv);extra={}
    if args.vendor_etf_csv:
        if not args.official_tpex_csv:a.error('--vendor-etf-csv needs --official-tpex-csv to compare the original fields')
        symbols={'00679B','00687B','006201','8349A'}
        for source,material,kind in [(args.vendor_stock_csv,{'8349A'},None),(args.vendor_etf_csv,symbols|{'0050'},'ETF')]:
            with source.open(encoding='utf-8-sig',newline='') as f:
                for r in csv.DictReader(f,delimiter=';'):
                    if r['symbol'] in material and r['mic_code']=='XTAI':
                        pins.append(dict(provider='twelve',symbol=r['symbol'],name=r['name'],exchange=r['exchange'],mic=r['mic_code'],country=r['country'],currency=r['currency'],type=kind or r['type']))
        with args.official_tpex_csv.open(encoding='utf-8-sig',newline='') as f:
            rows=csv.reader(f);header=next(rows);assert header[1:3]==['\u4ee3\u865f','\u540d\u7a31']
            for row in rows:
                if row[1] in symbols:
                    extra[row[1]]=[None if row[j].strip() in ('','---','--','-') else row[j].strip().replace(',','') if j>2 else row[j] for j in (1,2,5,6,7,3,9,11)]
        assert set(extra)==symbols and len({p['symbol'] for p in pins})==9
    with base.serve() as url,sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=args.browser)
        try:
            for surface in ('app','mobile'):
                for mixed in (False,True):print(json.dumps(run(browser,url,surface,pins,mixed,extra,args.skip_deep_links)),flush=True)
        finally:browser.close()

