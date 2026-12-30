#!/usr/bin/env python3
"""Exercise the actual *packaged* browser desk and companion from an already-verified Windows ZIP.

This follows interactive controls in isolated headless Chromium; it never captures an
owner's screen or contacts a market provider. The price oracle is the committed,
dated TWSE archive, not test-generated prices, and this is not a live quote test.
"""
import argparse
import csv
import io
import json
import pathlib
import sys
import tempfile
from decimal import Decimal
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright

SIZES=((320,568),(390,844),(844,390),(768,1024),(1440,900),(1920,1080))


def verify_dates(exe, scratch):
    """No clock manipulation. Calendar labels in UTC+14 need not be past UTC instants."""
    import datetime as dt, json, subprocess
    from stage_windows_candidate import HIDDEN,isolated,require
    now=dt.datetime.now(dt.timezone.utc)
    east=(now+dt.timedelta(hours=14)).date()
    def outcome(header, stamp, good, basis=None):
        data=scratch/"explicit-QA-calendar-check.csv"
        data.write_text(f"{header},Open,High,Low,Close,Volume\n{stamp},1,2,.5,1.12345678,0\n",encoding="ascii")
        proc=subprocess.run([exe,"inspect","--csv",data,"--json"],cwd=scratch,env=isolated(scratch),
                            capture_output=True,creationflags=HIDDEN,timeout=10)
        require((proc.returncode==0)==good,"incorrect calendar boundary for "+header+" "+stamp)
        if good:
            result=json.loads(proc.stdout)
            require(result["time_basis"]==basis and result["bars"]==1 and result["live"] is False
                    and result["currency"] is None and result["last_close"]=="1.12345678",
                    "date/instant basis, precision or provenance changed")
        else:require(not proc.stdout,"rejected row returned apparent data")
    outcome("Date",str(east),True,"exchange_session_date")
    outcome("timestamp",str(east),True,"exchange_session_date")
    outcome("Date",str(east+dt.timedelta(days=1)),False)
    outcome("Date","1964-01-02T13:29:00+02:00",False)
    outcome("timestamp",(now+dt.timedelta(minutes=5)).isoformat(),False)
    outcome("timestamp","1964-01-02T13:29:00+02:00",True,"unix_instant")
    return {"utc_check":now.isoformat(),"max_local_session_day":str(east),
            "exchange_and_utc_instant_controls":6,"synthetic_input":True}

def main(args):
    workspace=args.workspace.resolve(strict=True)
    sys.path[:0]=[str(workspace/"scripts"),str(workspace/"tests/site"),
                  str(workspace/"apps/candel-daemon/tests")]
    from verify_windows_candidate import unpack
    from stage_windows_candidate import clean,isolated,output,require
    from browser_smoke import wait_public_default, wait_text
    from browser_account_smoke import serve,free_port
    clean(workspace,args.expected_commit)
    tracked=json.loads((workspace/"apps/candel-site/open-data/twse-observations.json").read_bytes())
    rows={r["symbol"]:r for r in tracked["listings"]}
    dest=args.evidence_dir.resolve();dest.mkdir(parents=True,exist_ok=False)
    results=[]
    with tempfile.TemporaryDirectory(prefix="second unpack ",dir=dest) as tmp:
        tmp=pathlib.Path(tmp);files=tmp/"app";files.mkdir()
        unpack(args.archive,args.expected_sha256,files)
        m=json.loads((files/"candidate.json").read_bytes())
        require(m["source_commit"]==args.expected_commit and m["source_tree"]==output(["git","rev-parse","HEAD^{tree}"],workspace),
                "packaged browser lacks the expected exact source")
        node=tmp/"test profile";node.mkdir()
        cli_time=verify_dates(files/"candel.exe",node)
        with serve(files/"candel-daemon.exe",node,free_port(),None) as origin,sync_playwright() as pw:
            opts={"headless":True,"args":["--disable-background-networking","--disable-sync","--no-first-run",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost"]}
            if args.browser:opts["executable_path"]=str(args.browser)
            browser=pw.chromium.launch(**opts)
            try:
                for width,height in SIZES:
                    ctx=browser.new_context(viewport={"width":width,"height":height},device_scale_factor=1,
                        accept_downloads=True,service_workers="block",reduced_motion="reduce")
                    try:
                        errors=[];blocked=[];bad_http=[];prices=[]
                        ctx.route("**/*",lambda r: r.continue_() if urlsplit(r.request.url).netloc==urlsplit(origin).netloc
                                  else (blocked.append(urlsplit(r.request.url).hostname),r.abort())[-1])
                        page=ctx.new_page()
                        page.on("pageerror",lambda e: errors.append(str(e)))
                        page.on("response",lambda r: bad_http.append((urlsplit(r.url).path,r.status))
                                if r.status>=400 and urlsplit(r.url).path!="/api/v1/auth/session" else None)
                        route="/mobile/" if min(width,height)<600 else "/app/"
                        page.goto(origin+route,wait_until="domcontentloaded")
                        wait_public_default(page,blocked,spot="local")
                        require(page.locator("[data-candel-target]").get_attribute("data-candel-target")=="node","not a local node document")
                        table=page.locator("details").filter(has=page.locator("#bar-table")).last
                        if not table.evaluate("(e)=>e.open"):table.locator(":scope > summary").click()
                        for symbol in ("2330","1623","2330"):
                            page.locator("#open-listings button",has_text=symbol).click()
                            obs=wait_public_default(page,blocked,spot="local",symbol=symbol)
                            source=sorted(rows[symbol]["sessions"],key=lambda x:x["date"])
                            require(obs==source[-1],"served source or latest session differs from checkout")
                            with page.expect_download() as grab:page.locator("#export").click()
                            out=tmp/"downloaded session export.csv";grab.value.save_as(out)
                            wire=list(csv.DictReader(io.StringIO(out.read_text(encoding="utf-8-sig"))))
                            require(len(wire)==len(source),"actual table export length differs from source")
                            for day,bar in zip(source,wire):
                                require(bar["Date"]==day["date"],"export re-dated an exchange session")
                                for k in ("open","high","low","close","volume"):
                                    require(Decimal(bar[k.title()])==Decimal(day[k]),"wrong export "+k)
                            inspected=json.loads(output([files/"candel.exe","inspect","--csv",out,"--json"],tmp,env=isolated(tmp/"new CLI")))
                            require(inspected["bars"]==len(source) and inspected["time_basis"]=="exchange_session_date"
                                    and Decimal(inspected["last_close"])==Decimal(obs["close"])
                                    and inspected["currency"] is None and inspected["live"] is False
                                    and inspected["symbol_verified"] is False,
                                    "packaged CLI changed export price, time basis or source")
                            prices.append({"symbol":symbol,"latest_session":obs["date"],"close_TWD":obs["close"],
                                           "exported_sessions":len(wire)})
                        page.locator("#pin").click()
                        require(page.locator("#pins .listing").count()==1,"pin did not appear")
                        page.reload(wait_until="domcontentloaded");wait_public_default(page,blocked,spot="local")
                        require(page.locator("#pins .listing").count()==1,"the app lost a device pin on reload")
                        require(page.locator("#pin").get_attribute("aria-pressed")=="true","wrong selected pin state")
                        page.locator("#pin").click()
                        require(page.locator("#pins .listing").count()==0,"pin removal didn't take")
                        page.reload(wait_until="domcontentloaded");wait_public_default(page,blocked,spot="local")
                        require(page.locator("#pins .listing").count()==0,"removed device pin returned")
                        require(page.evaluate("document.documentElement.scrollWidth <= innerWidth+1"),"viewport overflow")
                        require(not errors and not blocked and not bad_http,
                                f"browser errors {errors}; external requests {blocked}; bad HTTP {bad_http}")
                        result={"viewport":[width,height],"route":route,"source_switches":prices,"device_pin_reload":True,
                                "external_requests":len(blocked),"page_errors":len(errors),"failed_resource_responses":len(bad_http)}
                        print(json.dumps(result),flush=True);results.append(result)
                    finally:ctx.close()
            finally:browser.close()
    clean(workspace,args.expected_commit)
    (dest/"packaged-journeys.json").write_text(json.dumps({"commit":args.expected_commit,
        "archive_sha256":args.expected_sha256,"observations":"published archive, not live","cli_time_basis":cli_time,"runs":results},
        indent=2)+"\n",encoding="utf-8")


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for n in ("archive","workspace","evidence-dir"):p.add_argument("--"+n,type=pathlib.Path,required=True)
    p.add_argument("--expected-sha256",required=True);p.add_argument("--expected-commit",required=True)
    p.add_argument("--browser",type=pathlib.Path)
    main(p.parse_args())
