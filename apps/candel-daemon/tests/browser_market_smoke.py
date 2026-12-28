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
                page.locator("details").filter(has=page.locator("#node-dir")).locator("summary").click()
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
                assert not errors, "uncaught page exception on a real public-source flow"
                print(f"PASS {path} {width}px: {snapshot['total']} source-qualified directory rows; 2330 official TWSE session {data['session_date']}, delivered close {data['close']} TWD with attribution; not live")
                ctx.close()
        finally:
            browser.close()


if __name__=="__main__":
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--daemon",type=Path,required=True)
    cli.add_argument("--browser-executable",type=Path)
    opts=cli.parse_args()
    run(opts.daemon.resolve(strict=True),opts.browser_executable)
