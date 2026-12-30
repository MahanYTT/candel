#!/usr/bin/env python3
"""Actual shipped chart, actual bundled exchange sessions. No synthetic price, desktop capture, or external traffic.
Place, see, cancel, and clear a trend entirely by keyboard; hidden future data must remain outside replay.
"""
import argparse,json,os
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base

def draw(p):
    p.evaluate('() => new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok)))')
def annotation_samples(p,sessions):
    # Sample the actual low->high segment at ten interior positions. Repeated full-canvas
    # readback can change antialiasing of unrelated grid/text after the browser falls
    # back to software rendering. A genuine drawn line covers the previously clear pixels.
    draw(p);return p.locator('#chart').evaluate("""(c,s)=>{
      const W=c.clientWidth,H=c.clientHeight,scale=c.width/W,top=17,bottom=H-24-Math.min(53,H*.17),left=8,right=Math.max(30,W-(W<520?62:86));
      const lo=Math.min(...s.map(x=>+x.low)),hi=Math.max(...s.map(x=>+x.high)),pad=Math.max((hi-lo)*.09,Math.abs(hi)*.00001,1e-12);
      const py=v=>top+(hi+pad-v)*(bottom-top)/(hi-lo+2*pad),ctx=c.getContext('2d'),out=[];
      for(let j=1;j<=10;j++){const t=j/11,x=(left+(right-left)*(.5+(s.length-1)*t)/s.length)*scale,y=(py(+s[0].low)*(1-t)+py(+s.at(-1).high)*t)*scale;
        const d=ctx.getImageData(Math.round(x)-1,Math.round(y)-1,3,3).data;let max=0;for(let i=3;i<d.length;i+=4)max=Math.max(max,d[i]);out.push(max);}
      return out;
    }""",sessions)

def start(p):
    p.locator('#trend').focus();p.keyboard.press('Enter')
    base.wait_text(p,'#tools-message','Keyboard:')
    assert p.evaluate("document.activeElement.id")== 'chart'
    assert p.locator('#trend').get_attribute('aria-pressed')=='true'
def run(browser, url, surface):
    ctx=browser.new_context(viewport={'width':320 if surface=='mobile' else 1440,'height':660 if surface=='mobile' else 900},reduced_motion='reduce')
    p=ctx.new_page();err=[];outside=[];p.on('pageerror',lambda e:err.append(str(e)))
    origin=urlsplit(url).netloc
    def route(r):
        loc=urlsplit(r.request.url)
        if loc.netloc!=origin:outside.append(loc.netloc);r.abort();return
        r.continue_()
    ctx.route('**/*',route)
    try:
        p.goto(url+'/'+surface+'/');base.wait_public_default(p)
        d=p.request.get(url+'/open-data/twse-observations.json').json();s=next(x for x in d['listings'] if x['symbol']=='2330')['sessions'];first,last=s[0],s[-1]
        assert len(s)>=2 and first['date']!=last['date']
        # The chart must be visually different only after an annotation is committed.
        # Move the pointer off-canvas once; all actions below use the keyboard.
        p.mouse.move(0,0);p.locator('#chart').focus();original=annotation_samples(p,s)
        start(p);p.keyboard.press('Home');p.keyboard.press('ArrowDown')
        base.wait_text(p,'#tools-message',first['date']+' · Low '+first['low'])
        p.keyboard.press('Enter');base.wait_text(p,'#tools-message','Choose the second point.')
        p.keyboard.press('Enter');base.wait_text(p,'#tools-message','different second point')
        p.keyboard.press('End');p.keyboard.press('ArrowUp');base.wait_text(p,'#tools-message',last['date']+' · High '+last['high'])
        p.keyboard.press('Enter');base.wait_text(p,'#tools-message','Trend line added.')
        assert p.locator('#trend').get_attribute('aria-pressed')=='false'
        painted=annotation_samples(p,s);samples=[i for i in range(len(original)) if original[i]<32 and painted[i]-original[i]>72]
        assert len(samples)>=6,('Actual keyboard segment absent',original,painted)
        start(p);p.keyboard.press('Escape');base.wait_text(p,'#tools-message','cancelled')
        p.locator('#clear-lines').focus();p.keyboard.press('Enter');p.locator('#chart').focus()
        cleared=annotation_samples(p,s)
        assert all(abs(cleared[i]-original[i])<=3 for i in samples),('Keyboard segment not erased',original,painted,cleared)
        # An active draw cursor must NOT delegate arrow keys to the replay controller.
        p.locator('#replay').focus();p.keyboard.press('Enter');base.wait_text(p,'#source-status','viewing 1 of')
        start(p);p.keyboard.press('End');p.keyboard.press('ArrowRight');p.keyboard.press('o')
        base.wait_text(p,'#tools-message',first['date']+' · Open '+first['open'])
        assert p.locator('#replay-go').input_value()=='1' and last['date'] not in p.locator('#tools-message').inner_text()
        p.keyboard.press('c');base.wait_text(p,'#tools-message','Close '+first['close'])
        p.keyboard.press('Enter');p.keyboard.press('ArrowDown');p.keyboard.press('Enter')
        base.wait_text(p,'#tools-message','Trend line added.');assert p.locator('#replay-go').input_value()=='1'
        # Once drawing has finished, ordinary replay keys work again.
        p.keyboard.press('ArrowRight');assert p.locator('#replay-go').input_value()=='2'
        assert not outside and not err,(outside,err)
        assert p.evaluate('document.documentElement.scrollWidth <= innerWidth+1')
        return dict(route=surface,source='TWSE XTAI:2330',source_sessions=len(s),keyboard_on_canvas=True,replay_boundary=True,
                    committed_annotation_pixel_changed=True,cleared_segment_verified=True,missing_or_external_calls=len(outside),page_errors=len(err))
    finally:ctx.close()
if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));a.add_argument('--site-root',type=Path);args=a.parse_args()
    if args.site_root:base.SITE=args.site_root.resolve(strict=True)
    with base.serve() as url,sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=args.browser)
        try:
            for surface in ('app','mobile'):print(json.dumps(run(browser,url,surface)),flush=True)
        finally:browser.close()
