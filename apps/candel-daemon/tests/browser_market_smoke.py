#!/usr/bin/env python3
"""Opt-in real exchange/reference smoke for both node-based browser layouts.
The browser may reach only the temporary loopback daemon. On explicit user-
style actions that daemon reads official public market/reference data. No
provider key, account registration, external email or brokerage is used."""
import argparse
from pathlib import Path
import tempfile
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
from browser_account_smoke import free_port, serve


def run(daemon, executable):
    with tempfile.TemporaryDirectory(prefix="candel-node-market-test-") as scratch, \
            serve(daemon,Path(scratch),free_port(),None) as origin, \
            sync_playwright() as pw:
        launch={"headless":True,"args":["--disable-background-networking","--disable-sync","--no-first-run",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost"]}
        if executable: launch["executable_path"]=str(executable)
        browser=pw.chromium.launch(**launch)
        try:
            for width,path in [(390,"/mobile/"),(1366,"/app/")]:
                ctx=browser.new_context(viewport={"width":width,"height":864},is_mobile=width<400,has_touch=width<400)
                ctx.route("**/*",lambda route:route.continue_() if urlsplit(route.request.url).hostname=="127.0.0.1" else route.abort())
                page=ctx.new_page()
                errors=[]
                page.on("pageerror",lambda e: errors.append(str(e)))
                page.goto(origin+path,wait_until="domcontentloaded")
                page.locator("details").filter(has=page.locator("#node-dir")).locator(":scope > summary").click()
                with page.expect_response(lambda r:"/api/v1/market/listings?" in r.url,timeout=90000) as first:
                    page.locator("#node-dir").click()
                first=first.value
                assert first.status==200, f"node reference status {first.status}"
                snapshot=first.json()
                assert snapshot["source"]=="node_reference_catalog" and snapshot["universe_complete"] is False
                assert snapshot["page"]==0 and 1<=len(snapshot["listings"])<=snapshot["page_size"]<=100
                assert snapshot["total"]>snapshot["page_size"]
                page.locator("#results button.listing").first.wait_for(timeout=10000)
                if width<400:
                    with page.expect_response(lambda r:"/api/v1/market/listings?" in r.url,timeout=20000) as later:
                        page.locator("#next-page").click()
                    following=later.value.json()
                    assert following["page"]==1 and following["snapshot_id"]==snapshot["snapshot_id"]
                page.locator("#query").fill("XTAI:2330")
                item=page.locator('#results button[data-symbol="2330"][data-venue="XTAI"]')
                item.wait_for(timeout=25000)
                item.click()
                button=page.locator("#exchange-close")
                button.wait_for(timeout=6000)
                with page.expect_response(lambda r:"/api/v1/market/close?" in r.url,timeout=30000) as official:
                    button.click()
                official=official.value
                assert official.status==200, f"official close status {official.status}"
                data=official.json()
                assert data["source"]=="official_session_close" and data["is_intraday"] is False
                listing=data["listing"]
                assert listing["symbol"]=="2330" and listing["mic_code"]=="XTAI" and listing["currency"]=="TWD"
                page.wait_for_function("(d)=>document.querySelector('#exchange-value').textContent.includes(d)",arg=data["session_date"],timeout=8000)
                text=page.locator("#exchange-value").inner_text()
                assert data["close"]+" TWD" in text and "not an intraday quote" in text.lower()
                links=page.locator("#exchange-value a").evaluate_all("(a)=>a.map(n=>n.href)")
                assert data["dataset_url"] in links and data["license_url"] in links
                # Choose the official issuer reference independently. An unknown
                # class/unit remains non-priceable until a separate deliberate verification.
                with page.expect_response(lambda r:"/api/v1/market/listings?" in r.url and "reference=twse" in r.url,timeout=90000):
                    page.locator("#node-twse").click()
                with page.expect_response(lambda r:"/api/v1/market/listings?" in r.url and "1623" in r.url,timeout=20000) as found:
                    page.locator("#query").fill("XTAI:1623")
                row=next(h for h in found.value.json()["listings"] if h["symbol"]=="1623" and h["mic_code"]=="XTAI")
                assert row["reference_provider"]=="twse" and row["market_provider"]=="reference" and row["currency"] is None and row["instrument_type"] is None
                requests=[]
                page.on("request",lambda r:requests.append(urlsplit(r.url).path))
                page.locator('#results button[data-symbol="1623"][data-venue="XTAI"]').click()
                assert "/api/v1/market/close" not in requests and "/api/v1/market/history" not in requests
                with page.expect_response(lambda r:"/api/v1/market/close?" in r.url and "reference=openfigi" in r.url,timeout=55000) as separate:
                    page.locator("#exchange-close").click()
                assert separate.value.status==200, f"explicit independent reference returned {separate.value.status}"
                independently=separate.value.json()
                assert independently["reference_provider"]=="openfigi" and independently["provider"]=="TWSE"
                assert independently["listing"]["symbol"]=="1623" and independently["listing"]["currency"]=="TWD" and independently["is_intraday"] is False
                page.wait_for_function("(x)=>document.querySelector('#exchange-value').textContent.includes(x)",arg=independently["venue_figi"],timeout=10000)
                observed=page.locator("#exchange-value").inner_text()
                assert independently["session_date"] in observed and independently["close"]+" TWD" in observed
                verified_links=page.locator("#exchange-value a").evaluate_all("(a)=>a.map(n=>n.href)")
                assert independently["dataset_url"] in verified_links and independently["reference_url"] in verified_links and independently["reference_use_url"] in verified_links, "missing bibliographic/source link on independent closing price"
                if independently.get("resource_url"): assert independently["resource_url"] in verified_links, "download of stated published edition not exposed"
                print(f"PASS {path} {width}px: 1623 remained reference-only; separate TWSE {independently['session_date']} close {independently['close']} TWD through venue reference {independently['venue_figi']}")
                assert not errors, "uncaught page exception on a real public-source flow"
                print(f"PASS {path} {width}px: {snapshot['total']} source-qualified directory rows; 2330 official TWSE session {data['session_date']}, delivered close {data['close']} TWD with attribution; not live")
                ctx.close()
        finally:
            browser.close()


def run_public_demo_quote(daemon,executable):
    """Separate node session: never silently apply the public demo key to the Taiwan checks."""
    with tempfile.TemporaryDirectory(prefix="candel-node-public-quote-") as scratch, \
            serve(daemon,Path(scratch),free_port(),None,public_demo=True) as origin, \
            sync_playwright() as pw:
        launch={"headless":True,"args":["--disable-background-networking","--disable-sync","--no-first-run",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost"]}
        if executable: launch["executable_path"]=str(executable)
        browser=pw.chromium.launch(**launch)
        try:
            ctx=browser.new_context(viewport={"width":390,"height":864},is_mobile=True,has_touch=True)
            ctx.route("**/*",lambda route:route.continue_() if urlsplit(route.request.url).hostname=="127.0.0.1" else route.abort())
            page=ctx.new_page();page.goto(origin+"/mobile/",wait_until="domcontentloaded")
            page.locator("details").filter(has=page.locator("#node-dir")).locator(":scope > summary").click()
            with page.expect_response(lambda r:"/api/v1/market/listings?" in r.url,timeout=90000):
                page.locator("#node-dir").click()
            with page.expect_response(lambda r:"/api/v1/market/listings?" in r.url and "AAPL" in r.url,timeout=45000) as found:
                page.locator("#query").fill("AAPL")
            listing=next(r for r in found.value.json()["listings"] if r["symbol"]=="AAPL" and r["exchange"]=="NASDAQ" and r["currency"]=="USD" and r["instrument_type"]=="Common Stock" and r["market_provider"]=="twelve")
            # src price never comes from selected chart's most recent bar.
            page.locator(f'#results button[data-symbol="AAPL"][data-venue="{listing["mic_code"]}"]').click()
            with page.expect_response(lambda r:"/api/v1/market/quote?" in r.url,timeout=40000) as response:
                page.locator("#quote-read").click()
            assert response.value.status==200
            q=response.value.json();assert q["source"]=="regular_session_quote" and q["listing"]["mic_code"]==listing["mic_code"]
            page.wait_for_function("(d)=>document.querySelector('#quote-value').textContent.includes(d)",arg=q["session_date"],timeout=10000)
            text=page.locator("#quote-value").inner_text()
            assert "twelve data" in text.lower() and "not a trade timestamp" in text.lower()
            print(f"PASS /mobile/ 390px: genuine explicitly requested {listing['mic_code']}:AAPL source quote, session {q['session_date']}, {q['close']} USD; latest-minute time distinguished from receipt")
            ctx.close()
        finally: browser.close()


if __name__=="__main__":
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--daemon",type=Path,required=True)
    cli.add_argument("--browser-executable",type=Path)
    cli.add_argument("--public-demo-quote",action="store_true",help="also test one actual Twelve Data documented public demo quote on its own isolated node")
    opts=cli.parse_args()
    run(opts.daemon.resolve(strict=True),opts.browser_executable)
    if opts.public_demo_quote:run_public_demo_quote(opts.daemon.resolve(strict=True),opts.browser_executable)
