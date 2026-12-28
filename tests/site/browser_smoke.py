#!/usr/bin/env python3
"""Real browser user journeys. Fixture mode uses local data only; --public reads selected public providers.
No accounts, order endpoints, real API keys or existing browser profiles are used."""
from contextlib import contextmanager
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
import argparse, csv, io, json, os, re, threading
from decimal import Decimal
from urllib.parse import urlsplit
from pathlib import Path
from playwright.sync_api import sync_playwright
ROOT=Path(__file__).resolve().parents[2]; SITE=Path(os.environ.get('CANDEL_TEST_SITE_ROOT',str(ROOT/'apps/candel-site'))).resolve()
class HTTP(SimpleHTTPRequestHandler):
    extensions_map={**SimpleHTTPRequestHandler.extensions_map,'.mjs':'text/javascript','.webmanifest':'application/manifest+json'}
    def log_message(self,*a):pass
    def __init__(self,*a,**kw):super().__init__(*a,directory=str(SITE),**kw)
    def do_GET(self):
        # Only used by the explicit mock-provider acceptance below. No persisted
        # source change, genuine network request, public deployment or rights claim.
        path=urlsplit(self.path).path
        if getattr(self.server,'qa_spot_fixtures',False) and path in ('/app/','/mobile/'):
            body=(SITE/path.strip('/')/'index.html').read_bytes()
            if body.count(b'data-candel-spot="restricted"')!=1:
                return self.send_error(500,'Refuse accidental licensed/public build')
            body=body.replace(b'data-candel-spot="restricted"',b'data-candel-spot="licensed"',1)
            self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body);return
        return super().do_GET()
@contextmanager
def serve(*,spot_fixtures=False):
    s=ThreadingHTTPServer(('127.0.0.1',0),HTTP);s.qa_spot_fixtures=spot_fixtures
    th=threading.Thread(target=s.serve_forever,daemon=True);th.start()
    try:yield f'http://127.0.0.1:{s.server_port}'
    finally:s.shutdown();s.server_close();th.join()
def instrument(sym,name='Fixture share',mic='XEXA',x='EXA',c='USD'):
    return {'symbol':sym,'instrument_name':name,'exchange':x,'mic_code':mic,'currency':c,'country':'Example','instrument_type':'Common Stock'}
def fixtures(route,tracked):
    from urllib.parse import urlsplit,parse_qs
    req=route.request;u=urlsplit(req.url);params=parse_qs(u.query)
    if u.hostname in ('127.0.0.1','localhost'):return route.continue_()
    if u.hostname not in ['api.twelvedata.com','api.exchange.coinbase.com']:raise AssertionError('Unexpected external request: '+u.hostname)
    tracked.append((req.method,u.path,params, bool(req.headers.get('authorization'))))
    headers={'access-control-allow-origin':'*','access-control-allow-headers':'Authorization, Accept'}
    if req.method=='OPTIONS':return route.fulfill(status=204,headers=headers)
    if u.path=='/symbol_search':
        data=[instrument('ASML','Fixture Amsterdam','XAMS','Euronext','EUR'),instrument('ASML','Fixture US','XNGS','NASDAQ','USD')] if params.get('symbol')==['ASML'] else []
    elif u.path=='/time_series':
        assert 'apikey' not in params and params.get('adjust')==['none']
        if not req.headers.get('authorization'):return route.fulfill(status=401,headers=headers,content_type='application/json',body='{}')
        mic=params['mic_code'][0];cur='EUR' if mic=='XAMS' else 'USD';x='Euronext' if mic=='XAMS' else 'NASDAQ';tf=params['interval'][0]
        intraday=tf not in ('1day','1week');rows=[{'datetime':'2026-03-16'+(' 09:00:00' if intraday else ''),'open':'25.9','high':'27','low':'25.5','close':'26.75','volume':None}]
        return route.fulfill(headers=headers,content_type='application/json',body=json.dumps({'meta':{'symbol':'ASML','type':'Common Stock','mic_code':mic,'currency':cur,'interval':tf,'exchange':x,'exchange_timezone':'Europe/Amsterdam'},'values':rows}))
    elif re.fullmatch(r'/products/(BTC|ETH)-USD',u.path):
        product=u.path.rsplit('/',1)[1]
        return route.fulfill(headers=headers,content_type='application/json',body=json.dumps({'id':product,'base_currency':product.split('-')[0],'quote_currency':'USD','status':'online','trading_disabled':False}))
    elif re.fullmatch(r'/products/(BTC|ETH)-USD/candles',u.path):
        from datetime import datetime
        def epoch(raw):
            return float(raw) if re.fullmatch(r'[+-]?\d+(?:\.\d+)?',raw) else datetime.fromisoformat(raw.replace('Z','+00:00')).timestamp()
        step=int(params['granularity'][0])
        assert step in (60,300,900,3600,21600,86400)
        if 'start' in params and 'end' in params:
            start,end=epoch(params['start'][0]),epoch(params['end'][0])
        else:
            # Supports the previous API caller as well. The contract test separately requires explicit bounds.
            from time import time
            end=time();start=end-240*step
        last=(int(end)//step-1)*step
        assert start<=last-step and last<=end
        bars=[[last,100,130,110,125.25,4],[last-step,90,120,105,110.50,3]]
        return route.fulfill(headers=headers,content_type='application/json',body=json.dumps(bars))
    elif u.path=='/products':return route.fulfill(headers=headers,content_type='application/json',body=json.dumps([{'id':'ETH-USD','base_currency':'ETH','quote_currency':'USD','display_name':'Ethereum / USD','status':'online','trading_disabled':False}]))
    elif u.path in ('/stocks','/etf'):
        hd='symbol;name;currency;exchange;mic_code;country;type\n'
        stock=u.path=='/stocks'
        rows=([f'S{i};Fixture Co {i};USD;TEST;XEXA;Example;Common Stock' for i in range(125)] if stock
              else [f'F{i};Index Fund {i};USD;TEST;XEXA;Example;ETF' for i in range(43)])
        csv_text=hd+'\n'.join(rows)
        return route.fulfill(headers=headers,content_type='text/csv',body=csv_text)
    else:raise AssertionError('Unrecognized public route: '+u.path)
    return route.fulfill(headers=headers,content_type='application/json',body=json.dumps({'data':data}))
def wait_text(pg,sel,text):pg.wait_for_function('([s,t])=>document.querySelector(s)?.textContent.includes(t)',arg=[sel,text],timeout=15000)
def wait_public_default(page, requests=None, *, spot='restricted', symbol='2330'):
    """Independent check of actual stamped opening chart. Never assumes today's price/date."""
    assert page.locator('[data-candel-spot]').get_attribute('data-candel-spot')==spot
    wait_text(page,'#source-status','Taiwan Stock Exchange');wait_text(page,'#symbol',symbol)
    source=page.request.get(page.url.split('/app/')[0].split('/mobile/')[0]+'/open-data/twse-observations.json')
    assert source.ok and source.headers.get('content-type','').startswith('application/json')
    data=source.json();official=next(r for r in data['listings'] if r['symbol']==symbol and r['mic_code']=='XTAI')
    assert data['source']=='twse_open_data' and data['dataset_url']=='https://data.gov.tw/en/datasets/11549'
    assert data['license_url']=='https://data.gov.tw/en/license' and official['currency']=='TWD'
    observation=max(official['sessions'],key=lambda x:x['date'])
    wait_text(page,'#observation',observation['date']);wait_text(page,'#price','TWD')
    value=page.locator('#price').inner_text();assert Decimal(re.sub(r'[^0-9.\-]','',value))==Decimal(observation['close']),value
    active=page.locator('#open-listings button[aria-pressed="true"]')
    assert active.count()==1 and active.inner_text().startswith(symbol), 'Selected source chips must match the rendered listing'
    credit=page.locator('#source-credit a').evaluate_all('(links)=>links.map(a=>a.href)')
    assert data['dataset_url'] in credit and data['license_url'] in credit,credit
    if requests is not None:assert not requests,'Market or external data was fetched before user action: '+repr(requests)
    return observation

def spot_fixture_flow(browser,base):
    # A *separate private loopback test build* with all provider calls intercepted.
    # This never lights up the restricted public default or uses genuine market data.
    c=browser.new_context(viewport={'width':1024,'height':768},service_workers='block')
    requests=[];errors=[];c.route('**/*',lambda route:fixtures(route,requests));p=c.new_page();p.on('pageerror',lambda e: errors.append(str(e)))
    try:
        p.goto(base+'/app/');wait_public_default(p,requests,spot='licensed')
        p.locator('#mode-pairs').click();p.locator('#query').fill('ETH');p.locator('#query').press('Enter');wait_text(p,'#search-status','1 match')
        p.locator('#results .listing').click();wait_text(p,'#identity','Coinbase Exchange');wait_text(p,'#price','125.25')
        assert 'USD' in p.locator('#price').inner_text()
        assert {path for method,path,query,auth in requests if method=='GET'} >= {'/products','/products/ETH-USD','/products/ETH-USD/candles'}
        assert not any(auth for _,_,_,auth in requests) and not errors
        return len(requests)
    finally:c.close()

def fixture_flow(browser,base,width):
    c=browser.new_context(viewport={'width':width,'height':845},accept_downloads=True);req=[];c.route('**/*',lambda route:fixtures(route,req));page=c.new_page();errs=[];page.on('pageerror',lambda e:errs.append(str(e)))
    path='/mobile/' if width<600 else '/app/'
    page.goto(base+path);wait_public_default(page,req)
    page.locator('#open-listings button',has_text='1623').click();wait_public_default(page,req,symbol='1623')
    page.locator('#open-listings button',has_text='2330').click();wait_public_default(page,req)
    assert not page.locator('[data-interval="4h"]').count()
    page.locator('#pin').click();assert page.locator('#pins .listing').count()==1
    page.reload();wait_public_default(page,req);assert page.locator('#pins .listing').count()==1
    page.locator('#query').fill('ASML');page.locator('#query').press('Enter');wait_text(page,'#search-status','2 matches')
    page.locator('#results [data-venue="XAMS"]').click();wait_text(page,'#chart-notice','Connect your Twelve Data key');assert page.locator('#open-listings [aria-pressed="true"]').count()==0;assert 'Not available' in page.locator('#price').inner_text()
    page.locator('#key').fill('fixture-only-123');page.locator('#key').press('Enter');wait_text(page,'#price','26.75 EUR')
    assert all('apikey' not in q for _,_,q,_ in req);assert any(path=='/time_series' and auth for _,path,_,auth in req)
    assert 'fixture-only-123' not in page.evaluate('JSON.stringify(localStorage)');assert page.locator('#key').input_value()==''
    page.locator('#pin').click();assert page.locator('#pins .listing').count()==2
    page.locator('#results [data-venue="XNGS"]').click();wait_text(page,'#price','26.75 USD')
    page.locator('#forget').click();wait_text(page,'#chart-notice','Connect your Twelve Data key');assert 'USD' not in page.locator('#price').inner_text()
    page.locator('summary',has_text='Open a local price file').click()
    page.locator('#csv-file').set_input_files({'name':'observed.csv','mimeType':'text/csv','buffer':b'date,open,high,low,close,volume\n2026-03-14,100,121,99,120,0\n2026-03-15,120,130,119,124.25,\n'})
    wait_text(page,'#price','124.25');wait_text(page,'#csv-state','Opened 2 rows');assert page.locator('#reload').is_disabled()
    page.locator('summary',has_text='Data table and export').click();assert page.locator('#bar-table tr').count()==2
    with page.expect_download() as dl:page.locator('#export').click()
    content=Path(dl.value.path()).read_text(encoding='utf-8');assert '124.25,' in content
    page.locator('#csv-file').set_input_files({'name':'invalid.csv','mimeType':'text/csv','buffer':b'date,open,high,low,close\n2026-03-15,120,10,119,124\n'})
    wait_text(page,'#csv-state','No chart was changed');wait_text(page,'#price','124.25')
    # The unentitled public site must not call a spot market while navigating charts.
    assert not any(path.startswith('/products') for _,path,_,_ in req)
    page.locator('#mode-list').click();page.locator('summary',has_text='Full stock and ETF directory').click();page.locator('#load-dir').click()
    wait_text(page,'#dir-status','etf:');page.locator('#query').fill('Fixture Co');page.locator('#query').press('Enter');wait_text(page,'#search-status','125 matches');page.locator('#next-page').click();wait_text(page,'#page-count','Page 2')
    page.locator('#query').fill('');page.locator('#query').press('Enter')
    wait_text(page,'#search-status','168 matches')
    assert page.locator('#results .listing').count()==30
    page.locator('#dir-filter [data-kind="etfs"]').click();wait_text(page,'#search-status','43 matches')
    assert 'Index Fund' in page.locator('#results').inner_text() and 'Fixture Co' not in page.locator('#results').inner_text()
    page.locator('#next-page').click();wait_text(page,'#page-count','Page 2 of 2')
    assert page.locator('#results .listing').count()==13
    page.locator('#dir-filter [data-kind="stocks"]').click();wait_text(page,'#search-status','125 matches')
    assert 'Fixture Co' in page.locator('#results').inner_text() and 'Index Fund' not in page.locator('#results').inner_text()
    assert page.locator('#dir-filter [data-kind="stocks"]').get_attribute('aria-pressed')=='true'
    page.locator('#next-page').click();wait_text(page,'#page-count','Page 2 of 5')
    page.locator('#dir-filter [data-kind="all"]').click();wait_text(page,'#search-status','168 matches')
    if width<600:page.locator('#node summary').click();page.locator('#check-node').click();wait_text(page,'#node-state','No compatible')
    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth+1');assert not errs,errs
    c.close();return len(req)
def public_flow(browser,base):
    c=browser.new_context();p=c.new_page();req=[]
    p.on('request',lambda r:req.append(r.url) if urlsplit(r.url).netloc!=urlsplit(base).netloc else None)
    p.goto(base+'/app/');observed=wait_public_default(p,req)
    print('Bundled public Taiwan Stock Exchange observation:',p.locator('#price').inner_text(),observed['date'])
    p.locator('#query').fill('ASML');p.locator('#query').press('Enter');p.wait_for_function("!['Searching…','Waiting for your query…'].includes(document.querySelector('#search-status').textContent)",timeout=15000)
    print('Public search:',p.locator('#search-status').inner_text());print('First venues:',p.locator('#results .market').all_text_contents()[:10]);c.close()
def main():
    ap=argparse.ArgumentParser();ap.add_argument('--public',action='store_true');ap.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));ap.add_argument('--site-root',type=Path);a=ap.parse_args()
    global SITE
    if a.site_root:
        SITE=a.site_root.resolve(strict=True)
        if not (SITE/'app/index.html').is_file():ap.error('The supplied site root has no app/index.html')
    with serve() as base,sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=a.browser or None)
        try:
            if a.public:public_flow(browser,base)
            else:
                for w in [390,1440]:print('Restricted public website journeys OK:',w,'px,',fixture_flow(browser,base,w),'reference/data requests against fixtures')
                with serve(spot_fixtures=True) as private: print('Separately configured private mocked spot journey OK:',spot_fixture_flow(browser,private),'fixture requests')
        finally:browser.close()
if __name__=='__main__':main()
