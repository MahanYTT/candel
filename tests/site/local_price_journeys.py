#!/usr/bin/env python3
"""Exercise the actual public desk + mobile in isolated headless Chromium. No external requests.
Uses genuine shipped TWSE observations; the distinct instant/volume and concurrency inputs are
explicit QA fixtures, not product data. --cli checks the actual Windows/Linux candel executable.
"""
import argparse, csv, hashlib, io, json, os, subprocess, tempfile
from decimal import Decimal
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base

def opened(p,raw,name):
    p.locator('#csv-file').set_input_files({'name':name,'mimeType':'text/csv','buffer':raw})

def save(p,folder,stem):
    with p.expect_download() as token:p.locator('#export').click()
    dest=folder/(stem+'.csv'); token.value.save_as(dest)
    return dest,token.value.suggested_filename

def note(p,folder,stem,csvfile):
    with p.expect_download() as e:p.locator('#export-note').click()
    dest=folder/(stem+'.source.json');e.value.save_as(dest)
    n=json.loads(dest.read_bytes());wire=csvfile.read_bytes()
    assert n['csv_sha256']==hashlib.sha256(wire).hexdigest() and n['csv_bytes']==len(wire)
    assert e.value.suggested_filename.endswith('.source.json') and not n['live_quote']
    return n

def inspect(cli,path,ok=True):
    env={k:v for k,v in os.environ.items() if not k.endswith('API_KEY')}
    a=subprocess.run([str(cli),'inspect','--csv',str(path),'--json'],env=env,capture_output=True,timeout=12,
                     creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
    if not ok:
        assert a.returncode!=0 and not a.stdout.strip(),(a.returncode,a.stdout)
        return
    assert a.returncode==0,a.stderr.decode()
    d=json.loads(a.stdout);assert d['source']=='local_csv' and not d['live'] and not d['symbol_verified'] and d['currency'] is None
    return d

def run(browser, url, surface, width, height, folder, cli, native_export):
    ctx=browser.new_context(viewport={'width':width,'height':height},accept_downloads=True,
        reduced_motion='reduce',service_workers='block',locale='en-US');pg=ctx.new_page()
    offsite=[];errors=[];apis=[]
    def route(r):
        loc=urlsplit(r.request.url)
        if loc.netloc!=urlsplit(url).netloc:offsite.append(loc.netloc);r.abort();return
        if loc.path.startswith('/api/'):apis.append(loc.path);r.abort();return
        r.continue_()
    ctx.route('**/*',route);pg.on('pageerror',lambda e: errors.append(str(e)))
    try:
        # Don't delay real system I/O. Only names explicitly assigned by the concurrency fixture wait.
        pg.add_init_script("""(() => {
          const real=File.prototype.text, release=new Map();window.qaReadWait=release;
          File.prototype.text=async function(){if(this.name.startsWith('race-'))await new Promise(r=>release.set(this.name,r));return real.call(this)};
        })()""")
        pg.goto(url+'/'+surface+'/');base.wait_public_default(pg);pg.locator('#pin').click()
        # Browser export contains exactly the original source dates and OHLCV of the real bundled stock.
        archive=pg.request.get(url+'/open-data/twse-observations.json').json()
        original=next(x for x in archive['listings'] if x['mic_code']=='XTAI' and x['symbol']=='2330')
        expected=[[x[k] for k in ('date','open','high','low','close','volume')] for x in original['sessions']]
        pg.locator('summary',has_text='Data table and export').click()
        official,_=save(pg,folder,surface+'-official-observed')
        with official.open(newline='') as f:actual=list(csv.reader(f))
        assert actual[1:]==expected, (actual,expected)
        origin_note=note(pg,folder,surface+'-official-source',official)
        assert origin_note['provenance']['venue_figi']==original['venue_figi'] and origin_note['provenance']['currency']=='TWD'
        assert [x['session_date'] for x in origin_note['provenance']['included_source_reports']]==[r[0] for r in expected]
        pg.locator('#replay').click();public_prefix,_=save(pg,folder,surface+'-published-prefix')
        limited_note=note(pg,folder,surface+'-official-prefix',public_prefix)
        assert limited_note['observations']==1 and limited_note['historical_replay']
        assert len(limited_note['provenance']['included_source_reports'])==1 and limited_note['last_time']==expected[0][0]
        base.wait_text(pg,'#source-status','Exchange report retrieved');pg.locator('#replay').click()
        if cli:
            d=inspect(cli,official);assert d['bars']==len(expected) and d['time_basis']=='exchange_session_date' and Decimal(d['last_close'])==Decimal(expected[-1][4])
        # Once the file is re-opened, there is no evidence of a ticker/currency, even if the filename resembles one.
        pg.locator('summary',has_text='Open a local price file').click()
        opened(pg,official.read_bytes(),'2330-local-copy.csv');base.wait_text(pg,'#csv-state','Opened '+str(len(expected))+' rows')
        assert 'TWD' not in pg.locator('#price').inner_text() and pg.locator('#pin').is_disabled()
        assert pg.locator('#pins .listing').count()==1
        H='datetime,open,high,low,close,volume\n';r=lambda t,z: t+',1.00000001,2,.5,1.01000000,'+z+'\n'
        A='2024-11-03T01:30:00.000000001-04:00';B='2024-11-03T01:30:00.000000002-04:00';C='2024-11-03T01:30:00.000000001-05:00'
        raw=(H+r(C,'3')+r(B,'0')+r(A,'')).encode()
        opened(pg,raw,'qa-mixed-time.csv');base.wait_text(pg,'#csv-state','Opened 3 rows')
        assert pg.locator('#bar-table tr td:first-child').all_text_contents()==[
          '2024-11-03 06:30:00.000000001 UTC','2024-11-03 05:30:00.000000002 UTC','2024-11-03 05:30:00.000000001 UTC']
        assert pg.locator('#bar-table tr td:last-child').all_text_contents()==['3','0','Not supplied']
        assert '06:30:00.000000001' in pg.locator('#readout').inner_text() and not pg.locator('#volume').is_disabled()
        pg.locator('#replay').click();base.wait_text(pg,'#readout','05:30:00.000000001')
        assert pg.locator('#volume').is_disabled() and pg.locator('#bar-table tr').count()==1
        p1,suggest=save(pg,folder,surface+'-only-first')
        assert '1day' not in suggest and 'replay' in suggest and 'qa-' not in suggest, suggest
        lines=p1.read_text().splitlines();assert lines==['timestamp_ns,open,high,low,close,volume','1730611800000000001,1.00000001,2,.5,1.01000000,'],lines
        local_note=note(pg,folder,surface+'-missing-volume',p1);provenance=local_note['provenance']
        assert local_note['first_time']==local_note['last_time']=='1730611800000000001' and local_note['missing_volume']==1
        assert provenance['ticker'] is provenance['currency'] is provenance['provider_interval'] is None
        assert 'qa-mixed-time' not in json.dumps(local_note) and local_note['historical_replay']
        if cli:inspect(cli,p1,False)  # strict CLI needs an observed volume, never silently zero
        pg.locator('#chart').focus();pg.keyboard.press('ArrowRight');base.wait_text(pg,'#observation','05:30:00.000000002');assert not pg.locator('#volume').is_disabled()
        pg.locator('#replay').click();base.wait_text(pg,'#observation','06:30:00.000000001')
        p3,_=save(pg,folder,surface+'-mixed');opened(pg,p3.read_bytes(),'qa-roundtrip.csv');base.wait_text(pg,'#csv-state','qa-roundtrip.csv')
        p4,_=save(pg,folder,surface+'-reopened');assert p3.read_bytes()==p4.read_bytes()
        duplicate=(H+r(A,'')+r('2024-11-03T05:30:00.000000001Z','1')).encode()
        opened(pg,duplicate,'qa-ambiguous.csv');base.wait_text(pg,'#csv-state','duplicate');assert pg.locator('#bar-table tr').count()==3
        assert 'qa-roundtrip.csv' in pg.locator('#source-status').inner_text()
        # A complete independent fixture reaches the strict CLI without losing nanoseconds.
        full=(H+r(C,'3')+r(B,'0')+r(A,'1')).encode();opened(pg,full,'qa-with-volume.csv');base.wait_text(pg,'#csv-state','qa-with-volume.csv')
        complete,_=save(pg,folder,surface+'-with-volume')
        if cli:
            d=inspect(cli,complete);assert d['bars']==3 and d['time_basis']=='unix_instant' and d['first_timestamp_ns']=='1730611800000000001' and d['last_timestamp_ns']=='1730615400000000001'
        if native_export:
            before=inspect(cli,native_export);opened(pg,native_export.read_bytes(),'qa-produced-by-native.csv')
            base.wait_text(pg,'#csv-state','qa-produced-by-native.csv');again,_=save(pg,folder,surface+'-native-roundtrip')
            after=inspect(cli,again);assert before==after,(before,after)
            # Summary agreement alone can miss changed highs/lows/volume in the middle.
            # Compare the native CSV's source times and all five numeric fields, every row.
            def canonical(path):
                with path.open(encoding='utf-8-sig',newline='') as f:header,*rows=list(csv.reader(f))
                return [name.strip().lower() for name in header],[(row[0],*[None if x=='' else Decimal(x) for x in row[1:]]) for row in rows]
            assert canonical(native_export)==canonical(again),('Native source rows changed on browser roundtrip',surface)
        # Simultaneous reads: first picked finishes first, but the newer choice must win.
        opened(pg,full,'race-old.csv');pg.wait_for_function("qaReadWait.has('race-old.csv')")
        opened(pg,raw,'race-latest.csv');pg.wait_for_function("qaReadWait.has('race-latest.csv')")
        pg.evaluate("qaReadWait.get('race-old.csv')()");pg.evaluate("qaReadWait.get('race-latest.csv')()")
        base.wait_text(pg,'#csv-state','Opened 3 rows from race-latest.csv');assert 'race-latest.csv' in pg.locator('#source-status').inner_text()
        # Selecting a different stock during a read wins; a late completion/error cannot replace it.
        opened(pg,duplicate,'race-invalid.csv');pg.wait_for_function("qaReadWait.has('race-invalid.csv')")
        pg.locator('#open-listings button',has_text='1623').click();base.wait_public_default(pg,symbol='1623')
        pg.evaluate("qaReadWait.get('race-invalid.csv')()")
        pg.evaluate('() => new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok)))')
        assert 'TWD' in pg.locator('#price').inner_text() and 'duplicate' not in pg.locator('#csv-state').inner_text()
        assert not pg.evaluate("Object.entries(localStorage).some(([k,v])=>v.includes('qa-roundtrip')||v.includes('race-'))")
        assert not errors and not apis and not offsite,(errors,apis,offsite)
        assert pg.evaluate('document.documentElement.scrollWidth <= innerWidth+1')
        return dict(route=surface,width=width,height=height,official_rows=len(expected),private_fixture_rows=3,
                    provider_requests=len(offsite),api_requests=len(apis),page_errors=len(errors),
                    native_input=bool(native_export),cli=bool(cli),csv_sha256=hashlib.sha256(complete.read_bytes()).hexdigest())
    finally:ctx.close()

if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--browser',default=os.getenv('CANDEL_CHROMIUM'));a.add_argument('--cli',type=Path);a.add_argument('--native-export',type=Path,help='an actual consented QA replay export (never personal files)');a.add_argument('--site-root',type=Path);args=a.parse_args()
    if args.site_root:base.SITE=args.site_root.resolve(strict=True)
    if args.native_export and not args.cli:a.error('--native-export requires --cli')
    with tempfile.TemporaryDirectory(prefix='candel-exact-ui-') as tmp, base.serve() as url, sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,executable_path=args.browser)
        try:
            for surface,width,height in [('mobile',320,640),('app',1440,900)]:
                print(json.dumps(run(browser,url,surface,width,height,Path(tmp),args.cli,args.native_export)),flush=True)
        finally:browser.close()
