"""Verify the separate local TPEx publication, no key, API or outside requests."""
import argparse,json,os
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
import browser_smoke as base

def exercise(browser,origin,width,height):
    doc=json.loads((base.SITE/"open-data"/"tpex-venue-evidence.json").read_bytes())
    c=browser.new_context(viewport={"width":width,"height":height},service_workers="block")
    off=[];bad=[];api=[];errors=[]
    def intercept(route):
        path=urlsplit(route.request.url)
        if path.hostname!="127.0.0.1":off.append(path.hostname);route.abort();return
        if path.path.startswith("/api/"):api.append(path.path)
        route.continue_()
    c.route("**/*",intercept);p=c.new_page();p.on("pageerror",lambda e: errors.append(str(e)))
    p.on("response",lambda r:bad.append([r.url,r.status]) if r.status>=400 else None)
    def ready():
        p.wait_for_function("document.getElementById('query') && !document.getElementById('query').disabled")
    def table():
        return p.locator("#rows tr").evaluate_all("(a)=>a.map(r=>Array.from(r.children,x=>x.textContent))")
    try:
        p.goto(origin+"/reports/taiwan/");ready();p.locator("#tpex-report-link").focus();p.locator("#tpex-report-link").press("Enter");ready()
        assert p.locator("#edition").inner_text()==doc["session_date"] and doc["source_sha256"] in p.locator("#retrieval").inner_text()
        assert p.locator("#credit").inner_text()==doc["attribution"] and str(doc["source_row_count"]) in p.locator("#coverage").inner_text().replace(",","")
        assert p.evaluate("document.documentElement.scrollWidth <= innerWidth")
        data=[];pages=0
        while True:
            rows=table();assert 0<len(rows)<=30;data.extend(rows);pages+=1
            if p.locator("#next").is_disabled():break
            p.locator("#next").click()
        expected=[["Not reported" if x is None else x for x in row] for row in doc["rows"]]
        assert data==expected
        p.locator("#filter").select_option("missing");actual=table()
        assert actual==[r for r in expected if r[5]=="Not reported"][:30]
        for code in ["6488","5274","8299","2330"]:
            p.goto(origin+"/reports/tpex/?q="+code);ready()
            assert p.locator("#query").input_value()==code
            assert table()==[r for r in expected if code in r[0] or code in r[1]]
        assert not bad and not api and not errors and not off,(bad,api,errors,off)
        return {"width":width,"height":height,"session":doc["session_date"],"pages":pages,"rows":len(data),"original_rows":doc["source_row_count"],"offsite_or_api_requests":0,"page_errors":0}
    finally:c.close()
def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument("--browser",default=os.getenv("CANDEL_CHROMIUM"));a=parser.parse_args()
    with sync_playwright() as pw,base.serve() as origin:
        b=pw.chromium.launch(headless=True,executable_path=a.browser or None)
        try:print(json.dumps([exercise(b,origin,*size) for size in [(1440,900),(390,844),(320,640)]]))
        finally:b.close()
if __name__=="__main__":main()
