#!/usr/bin/env python3
"""Exercise offline installation, shell-only caches and verified account UI in a fresh headless browser.
Account responses here are controlled fixtures; test never sends email or uses real credentials."""
import argparse, json, os, time
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
from browser_smoke import SITE,serve,fixtures,wait_text,wait_public_default
def run(browser,base):
 ctx=browser.new_context(viewport={'width':390,'height':845});page=ctx.new_page()
 req=[];ctx.route('https://api.twelvedata.com/**',lambda r:fixtures(r,req));ctx.route('https://api.exchange.coinbase.com/**',lambda r:fixtures(r,req))
 page.goto(base+'/mobile/');wait_public_default(page,req)
 assert page.locator('#account-panel').is_hidden()
 page.locator('#pin').click()
 page.locator('#offline-copy summary').click();page.locator('#offline-save').click()
 wait_text(page,'#offline-state','local interface copy is installed')
 page.wait_for_function('!!navigator.serviceWorker.controller')
 cached=page.evaluate("""async()=>{const out=[];for(const k of await caches.keys())for(const req of await(await caches.open(k)).keys())out.push(req.url);return out;}""")
 assert all(urlsplit(a).netloc==urlsplit(base).netloc and not urlsplit(a).path.startswith(('/api','/open-data/')) for a in cached),cached
 assert base+'/mobile/' in cached and base+'/js/desk.mjs' in cached
 # The remembered shell must still work, but must never claim a lost
 # network observation (even a last-known bundled price) remains up to date.
 ctx.set_offline(True);page.reload(wait_until='domcontentloaded')
 page.wait_for_function(r"""()=>{const p=document.querySelector('#price')?.textContent||'',n=document.querySelector('#chart-notice')?.textContent||'',s=document.querySelector('#source-status')?.textContent||'';return !/\d/.test(p)&&(/unavailable|not available|could not|cannot|offline|open a local|couldn.t|no data|not loaded/i.test(n+' '+s));}""",timeout=12000)
 assert page.locator('#pins .listing').count()==1
 page.locator('summary',has_text='Open a local price file').click();page.locator('#csv-file').set_input_files({'name':'historical.csv','mimeType':'text/csv','buffer':b'Date,Open,High,Low,Close,Volume\n1965-08-03,3,7,2,6,9'})
 wait_text(page,'#price','6');assert page.locator('#bar-table tr').count()==1
 ctx.set_offline(False);page.locator('#offline-copy summary').click();page.locator('#offline-remove').click();wait_text(page,'#offline-state','removed')
 assert page.locator('#pins .listing').count()==1
 assert not page.evaluate('caches.keys()');ctx.close();print('Offline shell reopened without a network; CSV and pins worked; only public static files cached; removal verified.')
def account(browser,base):
 ctx=browser.new_context();page=ctx.new_page();flags={'signed':False,'bad':False};requests=[]
 ctx.route('https://api.exchange.coinbase.com/**',lambda r:fixtures(r,[]))
 ctx.route(base+'/mobile/',lambda r:r.fulfill(content_type='text/html',body=(SITE/'mobile'/'index.html').read_text(encoding='utf-8').replace('data-candel-target="static"','data-candel-target="node"')))
 def handler(route):
  req=route.request;action=urlsplit(req.url).path.split('/')[-1];requests.append(action)
  assert req.headers.get('x-candel-session')=='cookie';assert not req.headers.get('authorization')
  h={'Cache-Control':'no-store'}
  if action=='session':
   code=200 if flags['signed'] else 401;b={'profile':{'id':'fixture-id','email_verified':True,'display_name':'Fixture User'},'expires_at_ms':int(time.time()*1000)+3600000} if code==200 else {}
  elif action=='login':
   if not flags['bad']: flags['signed']=True
   code=200;b={'profile':{},'mailcow_sent':False,'session_token':'fixture-must-not-be-accepted' if flags['bad'] else None}
  elif action=='logout':flags['signed']=False;return route.fulfill(status=204,headers=h)
  elif action in ('register','resend'):code=503;b={}
  else:raise AssertionError(action)
  route.fulfill(status=code,headers=h,content_type='application/json',body=json.dumps(b))
 ctx.route(base+'/api/v1/auth/**',handler)
 page.goto(base+'/mobile/');page.locator('#account-panel summary').click();wait_text(page,'#account-state','No active')
 page.locator('#auth-mode').select_option('register');page.locator('#auth-email').fill('qa@example.invalid');page.locator('#auth-password').fill('not-a-real-password');page.locator('#account-do').click();wait_text(page,'#account-state','unavailable')
 page.locator('#auth-mode').select_option('login');page.locator('#auth-password').fill('not-a-real-password');page.locator('#account-do').click();wait_text(page,'#account-state','Signed in on this node as Fixture User')
 assert page.locator('#auth-password').input_value()=='';assert page.locator('#account-signout').is_visible()
 ctx.set_offline(True);wait_text(page,'#account-state','Offline');assert page.locator('#account-do').is_disabled()
 ctx.set_offline(False);wait_text(page,'#account-state','Signed in on this node');page.locator('#account-signout').click();wait_text(page,'#account-state','Signed out')
 flags['bad']=True;page.locator('#auth-password').fill('not-a-real-password');page.locator('#account-do').click();wait_text(page,'#account-state','could not confirm')
 for token in ['not-a-real-password','fixture-must-not-be-accepted','qa@example.invalid']:assert token not in page.evaluate('JSON.stringify(localStorage)')
 assert not page.locator('#account-signout').is_visible();assert requests.count('logout')==1
 ctx.close();print('Self-hosted-only account panel: register unavailable, verified session, offline denial, reconnect, sign-out and incompatible bearer fixture checked.')
def main():
 ap=argparse.ArgumentParser();ap.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));a=ap.parse_args()
 with serve() as base,sync_playwright() as pw:
  b=pw.chromium.launch(headless=True,executable_path=a.browser or None)
  try:run(b,base);account(b,base)
  finally:b.close()
if __name__=='__main__':main()
