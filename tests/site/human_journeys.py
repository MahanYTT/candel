#!/usr/bin/env python3
"""Independent real-pointer/keyboard journeys on isolated headless page content only.

No desktop capture, owner sessions, broker, paid keys or live accounts. An optional
evidence folder receives *only the test app's own frames*. Default CSV rows are a
clearly labelled numerical test, generated at runtime, never part of shipped data.
"""
import argparse, csv, hashlib, io, json, os, sys
from pathlib import Path
from datetime import date,timedelta
from playwright.sync_api import sync_playwright
import browser_smoke as base
SIZES=[(320,568),(390,844),(844,390),(768,1024),(1440,900),(1920,1080)]
def after_draw(pg):
    pg.evaluate('() => new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok)))')
def snap(canvas):
    return hashlib.sha256(canvas.screenshot()).hexdigest()
def file_bytes():
    buf=io.StringIO();out=csv.writer(buf);out.writerow(['Date','Open','High','Low','Close','Volume'])
    for i in range(120):
        # Test-only rising and falling bars: enough detail and history for real pan/zoom.
        v=100+(i%17)*2+(i//17)%3;cl=v+(2 if i%2 else -1)
        out.writerow([(date(2023,1,1)+timedelta(days=i)).isoformat(),v,max(v,cl)+2,min(v,cl)-2,cl,i*10])
    return buf.getvalue().encode()
def run(browser, url, w,h, out=None):
    ctx=browser.new_context(viewport={'width':w,'height':h},device_scale_factor=1,locale='en-US',reduced_motion='reduce')
    pg=ctx.new_page();backend=[];errs=[]
    pg.on('pageerror',lambda e:errs.append(str(e)))
    ctx.route('**/*',lambda r:base.fixtures(r,backend))
    try:
        # Compact landscape still uses the companion; desktop/tablet use the chart desk.
        route='/mobile/' if min(w,h)<600 else '/app/'
        pg.goto(url+route);base.wait_public_default(pg,backend)
        if out and w in (320,390,1440):
            out.mkdir(parents=True,exist_ok=True)
            pg.locator('.instrument-head').scroll_into_view_if_needed()
            pg.screenshot(path=str(out/f'{w}x{h}-actual-published-2330.png'),animations='disabled')
        pg.locator('summary',has_text='Open a local price file').click()
        pg.locator('#csv-file').set_input_files({'name':'QA-generated-interaction-check.csv','mimeType':'text/csv','buffer':file_bytes()})
        base.wait_text(pg,'#csv-state','Opened 120 rows')
        assert pg.locator('#open-listings [aria-pressed="true"]').count()==0, 'An unrelated exchange stock is still highlighted for local CSV'
        assert pg.locator('#reload').is_disabled()
        assert 'currency' not in pg.locator('#price').inner_text().lower() and 'USD' not in pg.locator('#price').inner_text()
        assert 'not a streaming quote' in pg.locator('#source-status').inner_text().lower()
        assert pg.evaluate('document.documentElement.scrollWidth <= innerWidth+1')
        canvas=pg.locator('#chart');canvas.scroll_into_view_if_needed();after_draw(pg)
        box=canvas.bounding_box();assert box and box['width']>=195 and box['height']>=140,box
        if out:
            out.mkdir(parents=True,exist_ok=True)
            pg.screenshot(path=str(out/f'{w}x{h}-local-test-observations.png'),animations='disabled')
        # Native tabindex/accessible actions, actual canvas reraster and date readout.
        canvas.focus();pg.keyboard.press('Home');after_draw(pg);before=snap(canvas)
        pg.keyboard.press('ArrowLeft');after_draw(pg);panned=snap(canvas)
        assert before!=panned,'keyboard pan did not move chart pixels'
        pg.keyboard.press('Home');after_draw(pg)
        # Header buttons can be used without wheel or a mouse.
        volume=pg.locator('#volume');old=volume.get_attribute('aria-pressed');volume.focus();pg.keyboard.press('Enter')
        assert volume.get_attribute('aria-pressed')!=old
        volume.press('Enter');assert volume.get_attribute('aria-pressed')==old
        canvas.focus();pg.keyboard.press('=');after_draw(pg);zoomed=snap(canvas);assert before!=zoomed
        pg.locator('#fit').click();after_draw(pg)
        # Exercise two-point trend completion, Escape cancellation and clearing without internal state hooks.
        pg.locator('#trend').click();base.wait_text(pg,'#tools-message','Choose two points')
        canvas.scroll_into_view_if_needed();b=canvas.bounding_box();x1,y1=b['width']*.22,b['height']*.28;x2,y2=b['width']*.48,b['height']*.47
        canvas.click(position={'x':x1,'y':y1});base.wait_text(pg,'#tools-message','Choose the second')
        canvas.click(position={'x':x2,'y':y2});base.wait_text(pg,'#tools-message','Trend line added')
        assert pg.locator('#trend').get_attribute('aria-pressed')=='false'
        pg.locator('#trend').click();canvas.focus();pg.keyboard.press('Escape')
        assert pg.locator('#trend').get_attribute('aria-pressed')=='false'
        pg.locator('#clear-lines').click();after_draw(pg)
        canvas.scroll_into_view_if_needed();p=canvas.bounding_box();canvas.hover(position={'x':p['width']*.36,'y':p['height']*.35})
        assert pg.locator('#readout').inner_text().strip() and '2023' in pg.locator('#readout').inner_text()
        # Real pointer drag while canvas holds capture; moving over edge never freezes panning.
        a,b=p['x']+p['width']*.38,p['y']+p['height']*.34
        pg.mouse.move(a,b);pg.mouse.down();pg.mouse.move(a+min(130,p['width']*.45),b,steps=6);pg.mouse.up()
        # Re-import errors must not replace chart, selected file identity or latest observed close.
        prior=pg.locator('#price').inner_text()
        pg.locator('#csv-file').set_input_files({'name':'bad.csv','mimeType':'text/csv','buffer':b'Date,Open,High,Low,Close,Volume\n2023-02-01,12,10,9,10,20\n'})
        base.wait_text(pg,'#csv-state','No chart was changed');assert pg.locator('#price').inner_text()==prior
        pg.locator('summary',has_text='Data table and export').click();assert pg.locator('#bar-table tr').count()>0
        assert not errs,errs;return {'w':w,'h':h,'route':route,'fixture_http_requests':len(backend),'canvas':[round(box['width']),round(box['height'])]}
    finally:ctx.close()
def main():
    ap=argparse.ArgumentParser();ap.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));ap.add_argument('--site-root',type=Path);ap.add_argument('--evidence-dir',type=Path);a=ap.parse_args()
    if a.site_root:base.SITE=a.site_root.resolve(strict=True)
    results=[]
    with base.serve() as url,sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=a.browser or None)
        try:
            for w,h in SIZES:
                row=run(browser,url,w,h,a.evidence_dir);results.append(row);print('Real browser controls OK',row,flush=True)
        finally:browser.close()
    if a.evidence_dir:(a.evidence_dir/'journeys.json').write_text(json.dumps(results,indent=2),encoding='utf-8')
if __name__=='__main__':main()
