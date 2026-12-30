#!/usr/bin/env python3
"""Exercise the actual old search->pin UI then reopen the untouched saved pin in the new desk.
One explicitly hypothetical case spelling in vendor metadata; no direct storage writes or provider calls."""
import argparse,os,json,subprocess,io,zipfile,tempfile
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base


def run(b,old,new,u,surface,expected):
 ctx=b.new_context(viewport={'width':320 if surface=='mobile' else 1440,'height':750},service_workers='block');p=ctx.new_page();calls=[]
 def route(r):
  x=urlsplit(r.request.url)
  if x.netloc==urlsplit(u).netloc:r.continue_();return
  hs={'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*'}
  if x.path=='/symbol_search':r.fulfill(headers=hs,json={'data':[{'symbol':'6488','instrument_name':'GlobalWafers Co., Ltd.','exchange':'TWSE','mic_code':'xtai','country':'Taiwan','currency':'TWD','instrument_type':'Common Stock'}]});return
  if x.path=='/time_series':calls.append(x.path)
  r.fulfill(status=403,headers=hs,json={'code':403,'status':'error'})
 ctx.route('**/*',route)
 try:
  base.SITE=old;p.goto(u+'/'+surface+'/');p.locator('#query').fill('6488');p.locator('#query').press('Enter')
  p.locator('#results .listing[data-symbol="6488"]').click();p.locator('#pin').click()
  assert p.locator('#pins .listing[data-symbol="6488"]').get_attribute('data-venue')=='xtai'
  base.SITE=new;p.reload();base.wait_public_default(p)
  p.locator('#connection summary').click();p.locator('#key').fill('QA-DISPOSABLE-NO-PROVIDER');p.locator('#key-form').evaluate('f=>f.requestSubmit()')
  p.locator('#pins .listing[data-symbol="6488"]').click()
  p.wait_for_function("document.querySelector('#chart-notice').textContent.includes('label conflicts') || document.querySelector('#chart-notice').textContent.includes('connected plan')")
  assert len(calls)==expected,(calls,p.locator('#chart-notice').inner_text())
  print(json.dumps({'surface':surface,'prior_real_ui_wrote_mic':'xtai','manually_written_pins':0,'intercepted_history_attempts':len(calls),'real_external_calls':0,'new_state':p.locator('#source-status').inner_text()}),flush=True)
 finally:ctx.close()
if __name__=='__main__':
 a=argparse.ArgumentParser(description=__doc__);a.add_argument('--site-root',type=Path,required=True);a.add_argument('--expected-attempts',type=int,default=0);args=a.parse_args()
 final=args.site_root.resolve(strict=True)
 with tempfile.TemporaryDirectory(prefix='candel-previous-desk-') as tmp:
  archive=subprocess.check_output(['git','archive','--format=zip','c51c709','apps/candel-site'],cwd=base.ROOT)
  old=Path(tmp).resolve()
  with zipfile.ZipFile(io.BytesIO(archive)) as z:
   for item in z.namelist():
    prefix='apps/candel-site/'
    if not item.startswith(prefix) or item.endswith('/'):continue
    dest=(old/item[len(prefix):]).resolve();assert dest.is_relative_to(old);dest.parent.mkdir(parents=True,exist_ok=True);dest.write_bytes(z.read(item))
  with base.serve() as url,sync_playwright() as pw:
   b=pw.chromium.launch(headless=True,executable_path=os.environ.get('CANDEL_CHROMIUM'))
   for sf in ('app','mobile'):run(b,old,final,url,sf,args.expected_attempts)
