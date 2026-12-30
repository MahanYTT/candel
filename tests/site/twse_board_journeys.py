"""Exercise the actual dated board from the desktop and mobile chart headers. Only local requests.

Without --official-csv the UI is compared with the checked-in source data. With it, every
visible field must also agree with the independently retained original TWSE CSV and hash.
"""
import argparse
import csv
import hashlib
import io
import json
import os
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base


def expected_rows(site, original):
    report=json.loads((site/"open-data/twse-daily-report.json").read_bytes())
    rows=report["rows"]
    if original:
        raw = original.read_bytes()
        assert hashlib.sha256(raw).hexdigest()==report["source_sha256"]
        official = list(csv.reader(io.StringIO(raw.decode("utf-8-sig"), newline=""),strict=True))
        assert len(official)==len(rows)+1
        values = [[r[1],r[2],*[None if r[i] in ("","--") else r[i] for i in (5,6,7,8,3,10)]] for r in official[1:]]
        assert rows==values, "Every published row and ordered field must match the independent CSV"
    return report


def run(browser, url, report, route, width, height):
    ctx=browser.new_context(viewport={"width":width,"height":height}, service_workers="block", accept_downloads=False)
    external=[]; errors=[]; bad=[]; paths=[]; expected=[["Not reported" if v is None else v for v in r] for r in report["rows"]]
    try:
        p=ctx.new_page();p.on("pageerror",lambda e: errors.append(str(e)))
        def guard(r):
            u=urlsplit(r.request.url)
            if u.hostname!="127.0.0.1":
                external.append(u.hostname);r.abort();return
            paths.append(u.path);r.continue_()
        ctx.route("**/*",guard);p.on("response",lambda r:bad.append([r.status,r.url]) if r.status>=400 else None)
        p.goto(url+route); link=p.locator("#twse-board-link")
        with p.expect_popup() as report_page:
            link.focus();link.press("Enter")
        p=report_page.value;p.on("pageerror",lambda e: errors.append(str(e)))
        p.wait_for_load_state("domcontentloaded")
        p.locator("#query").wait_for(state="visible");p.wait_for_function("!document.querySelector('#query').disabled")
        assert p.locator("#edition").inner_text()==report["session_date"]
        assert report["source_sha256"] in p.locator("#retrieval").inner_text()
        assert p.locator("#credit").inner_text()==report["attribution"]
        assert p.evaluate("document.documentElement.scrollWidth <= window.innerWidth"), "Page overflows its viewport"
        all_rows=[]; pages=0
        def visible():
            return p.locator("#rows tr").evaluate_all("(xs)=>xs.map(tr=>[...tr.children].map(c=>c.textContent))")
        while True:
            sample=visible();assert 0<len(sample)<=30
            all_rows.extend(sample);pages+=1
            if p.locator("#next").is_disabled():break
            p.locator("#next").focus();p.locator("#next").press("Enter")
            assert pages<=1000
        assert all_rows==expected
        p.locator("#page-input").fill("1");p.locator("#page-input").press("Enter");assert visible()==expected[:30]
        for i in (0,len(expected)//2,len(expected)-1):
            p.locator("#query").fill(expected[i][0]);assert expected[i] in visible()
        p.locator("#query").fill("");p.locator("#filter").select_option("missing");missing=[r for r in expected if r[5]=="Not reported"]
        assert visible()==missing[:30]
        p.locator("#query").fill("not a real name in this edition");assert not visible() and p.locator("#next").is_disabled()
        p.locator("#query").fill("");p.locator("#filter").select_option("all");assert visible()==expected[:30]
        assert not external and not bad and not errors and not any(x.startswith("/api/") for x in paths),(external,bad,errors)
        return {"surface":route,"viewport":[width,height],"rows_matched":len(all_rows),"pages":pages,"without_close":len(missing),"source_sha256":report["source_sha256"],"external_requests":len(external),"page_errors":len(errors)}
    finally:
        ctx.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument("--browser",default=os.getenv("CANDEL_CHROMIUM"));parser.add_argument("--official-csv",type=Path);args=parser.parse_args()
    report=expected_rows(base.SITE,args.official_csv)
    with sync_playwright() as pw,base.serve() as url:
        browser=pw.chromium.launch(headless=True,executable_path=args.browser or None)
        try:
            print(json.dumps({"independent_original":args.official_csv is not None,"journeys":[run(browser,url,report,*r) for r in (("/app/",1440,900),("/mobile/",390,844),("/mobile/",320,640))]}))
        finally:
            browser.close()


if __name__=="__main__":
    main()
