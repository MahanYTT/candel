#!/usr/bin/env python3
"""Real desk + real directory Web Worker; normal provider throttles are intercepted QA fixtures.
No account, paid key, external traffic or intentional real rate limits. The bundled public archive remains usable.
"""
import argparse,json,os
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base

def run(browser, url, surface, direction):
    size={'width':390,'height':844} if surface=='mobile' else {'width':1440,'height':900}
    ctx=browser.new_context(viewport=size,service_workers='block');p=ctx.new_page()
    seen=[];errors=[];p.on('pageerror',lambda e: errors.append(str(e)))
    marker='QA upstream detail must not be shown'
    def intercept(route):
        req=route.request;u=urlsplit(req.url)
        if u.netloc==urlsplit(url).netloc:return route.continue_()
        assert u.hostname=='api.twelvedata.com' and req.method=='GET',u
        seen.append(u.path)
        headers={'Access-Control-Allow-Origin':'*','Access-Control-Expose-Headers':'Retry-After','Retry-After':'172800'}
        # HTTP-200 service envelope on the directory; a real HTTP 418 on anonymous search.
        code=429 if u.path=='/stocks' else 418
        return route.fulfill(status=200 if code==429 else code,headers=headers,content_type='application/json',body=json.dumps({'status':'error','code':code,'message':marker}))
    ctx.route('**/*',intercept)
    try:
        p.goto(url+'/'+surface+'/');base.wait_public_default(p);assert seen==[]
        p.locator('summary',has_text='Full stock and ETF directory').click()
        def search():
            p.locator('#query').fill('ASML');p.locator('#query').press('Enter')
            base.wait_text(p,'#search-status','rate-limiting')
        def directory():
            p.locator('#load-dir').click()
            base.wait_text(p,'#dir-status','Earliest provider retry')
            p.wait_for_function("!document.getElementById('load-dir').disabled")
        if direction=='worker-first':directory();search();expected='/stocks'
        else:search();directory();expected='/symbol_search'
        assert seen==[expected], (direction,seen)
        assert 'Earliest provider retry' in p.locator('#search-status').inner_text()
        assert marker not in p.locator('body').inner_text()
        # A local published Taiwan observation is independent of the remote vendor's cooldown.
        p.locator('#open-listings button',has_text='1623').click();base.wait_public_default(p,symbol='1623')
        assert seen==[expected] and not errors,(seen,errors)
        return {'surface':surface,'order':direction,'intercepted_provider_calls':seen,'real_external_calls':0,'archive':'XTAI:1623','page_errors':len(errors)}
    finally:ctx.close()

if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));a.add_argument('--site-root',type=Path);args=a.parse_args()
    if args.site_root:base.SITE=args.site_root.resolve(strict=True)
    with base.serve() as url,sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=args.browser)
        try:
            for surface in ('app','mobile'):
                for direction in ('worker-first','desk-first'):print(json.dumps(run(browser,url,surface,direction)),flush=True)
        finally:browser.close()
