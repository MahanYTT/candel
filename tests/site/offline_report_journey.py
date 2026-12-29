#!/usr/bin/env python3
"""A real cached desk must never navigate away from a user-opened local chart for an offline report.
The exchange report itself and price data remain deliberately uncached; reconnect opens it separately.
"""
import argparse,json,os
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base

def run(browser, url, surface):
    ctx=browser.new_context(viewport={'width':390 if surface=='mobile' else 1440,'height':844 if surface=='mobile' else 900})
    p=ctx.new_page();errors=[];outside=[];p.on('pageerror',lambda e: errors.append(str(e)))
    origin=urlsplit(url).netloc
    def track(r):
        loc=urlsplit(r.url)
        if loc.netloc and loc.netloc!=origin:outside.append(loc.netloc)
    ctx.on('request',track)
    try:
        p.goto(url+'/'+surface+'/');base.wait_public_default(p)
        link=p.locator('#twse-board-link');assert link.count()==1,'Run against a site including the real board link, not an earlier branch.'
        p.locator('#offline-copy summary').click();p.locator('#offline-save').click();base.wait_text(p,'#offline-state','local interface copy is installed')
        p.wait_for_function('!!navigator.serviceWorker.controller')
        p.locator('summary',has_text='Open a local price file').click()
        p.locator('#csv-file').set_input_files({'name':'QA-temporary-not-on-server.csv','mimeType':'text/csv','buffer':b'Date,Open,High,Low,Close\n1964-01-02,1,2,.5,1.25\n'})
        base.wait_text(p,'#csv-state','Opened 1 rows');assert p.locator('#price').inner_text()=='1.25'
        original=p.url
        ctx.set_offline(True);base.wait_text(p,'#twse-board-link','unavailable offline')
        assert link.get_attribute('aria-disabled')=='true' and link.get_attribute('href') is None
        link.focus();p.keyboard.press('Enter');link.scroll_into_view_if_needed();rect=link.bounding_box();x=rect['x']+3;y=rect['y']+rect['height']/2
        p.mouse.click(x,y);p.mouse.click(x,y,button='middle')
        assert len(ctx.pages)==1 and p.url==original and p.locator('#price').inner_text()=='1.25'
        cache=p.evaluate("""async()=>{const out=[];for(const k of await caches.keys())for(const r of await(await caches.open(k)).keys())out.push(new URL(r.url).pathname);return out}""")
        assert not any(q.startswith(('/reports','/api/','/open-data/')) for q in cache)
        ctx.set_offline(False);p.wait_for_function("document.querySelector('#twse-board-link')?.hasAttribute('href')")
        assert link.get_attribute('aria-disabled') is None and link.get_attribute('target')=='_blank' and 'noopener' in link.get_attribute('rel')
        with ctx.expect_page() as q:link.click()
        report=q.value;report.wait_for_load_state('domcontentloaded');assert urlsplit(report.url).path=='/reports/taiwan/'
        assert report.locator('h1').inner_text() and report.evaluate('window.opener===null')
        assert p.url==original and p.locator('#price').inner_text()=='1.25' and 'QA-temporary' in p.locator('#source-status').inner_text()
        assert not outside and not errors,(outside,errors)
        return {'surface':surface,'offline_pointer_keyboard_middle_clicks':'chart retained','reconnected_report_path':urlsplit(report.url).path,'opener':False,'cached_market_or_report_responses':0,'external_requests':len(outside)}
    finally:ctx.close()
if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));a.add_argument('--site-root',type=Path);args=a.parse_args()
    if args.site_root:base.SITE=args.site_root.resolve(strict=True)
    with base.serve() as url,sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=args.browser)
        try:
            for surface in ('app','mobile'):print(json.dumps(run(browser,url,surface)),flush=True)
        finally:browser.close()
