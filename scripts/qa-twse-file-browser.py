"""Opt-in Playwright QA of the shipped, same-origin issuer file worker.
The separate test process may download a public fixture on explicit request.
The WEBSITE never proxies this resource or bypasses its browser CORS headers.
No login, user profile, persistent browser profile, price or trade.
"""
import argparse
import hashlib
import json
import re
import threading
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright

act = argparse.ArgumentParser()
src = act.add_mutually_exclusive_group(required=True)
src.add_argument("--file", type=Path, help="a publicly downloaded government dataset 18419 CSV/JSON")
src.add_argument("--fetch-official-csv", action="store_true", help="download a public test fixture only, outside the browser")
act.add_argument("--comparison", type=Path, help="independent detailed comparator output with complete missing TWSE code list")
act.add_argument("--channel", default="chrome")
args = act.parse_args()
limit = 8 * 1024 * 1024
if args.file:
    assert args.file.stat().st_size <= limit
    wire = args.file.read_bytes()
else:
    req = urllib.request.Request("https://mopsfin.twse.com.tw/opendata/t187ap03_L.csv", headers={"User-Agent": "Candel QA (https://candel.app)", "Accept": "text/csv"})
    with urllib.request.urlopen(req, timeout=22) as resp:
        wire = resp.read(limit+1)
assert 0 < len(wire) <= limit
codes = []
if args.comparison:
    official = json.loads(args.comparison.read_text(encoding="utf-8"))["benchmarks"]["twse"]
    codes = official["examples"]["no_same_venue_symbol"]
    assert len(codes) == official["no_same_venue_symbol"], "supply the complete independently checked missing codes"
js_dir = Path(__file__).resolve().parents[1] / "apps" / "candel-site" / "js"
html = b"""<!doctype html><meta charset="utf-8"><input type="file" id="file"><output id="out"></output>
<script type="module">
import {LocalDirectoryClient} from '/js/us-file-client.mjs';
const lib=new LocalDirectoryClient('twse');
file.onchange=async()=>{try{window.summary=(await lib.call('import',{files:[...file.files]})).summary;out.textContent='ready';}
catch(e){out.textContent=e.message;}};
window.queryIssuer=(query,kind='all',page=0,pageSize=30)=>lib.call('query',{query,filter:kind,page,pageSize});
</script>"""


class Server(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        path = urlsplit(self.path).path
        if path == "/":
            data, mime = html, "text/html;charset=utf-8"
        elif re.fullmatch(r"/js/[a-z0-9-]+\.mjs", path):
            file = js_dir / path.rsplit("/", 1)[1]
            if not file.is_file():
                return self.send_error(404)
            data, mime = file.read_bytes(), "text/javascript;charset=utf-8"
        else:
            return self.send_error(404)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
thread = threading.Thread(target=server.serve_forever, daemon=True)
thread.start()
origin = f"http://127.0.0.1:{server.server_port}"
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=args.channel, headless=True)
        for width, height in [(375, 812), (1280, 800)]:
            ctx = browser.new_context(viewport={"width": width, "height": height})
            offsite, errors = [], []

            def route(req):
                if urlsplit(req.request.url).netloc == urlsplit(origin).netloc:
                    req.continue_()
                else:
                    offsite.append(req.request.url)
                    req.abort()

            ctx.route("**/*", route)
            page = ctx.new_page()
            page.on("pageerror", lambda exc: errors.append(str(exc)))
            page.goto(origin, wait_until="load")
            page.wait_for_function("typeof window.queryIssuer==='function'")
            page.locator("#file").set_input_files({"name":"official-listed-company-file.csv","mimeType":"text/csv","buffer":wire})
            page.wait_for_function("out.textContent!==''", timeout=20000)
            assert page.locator("#out").inner_text() == "ready"
            stats = page.evaluate("""async codes=>{
              const t=performance.now(),ids=new Set();let traversed=0;
              const a=await queryIssuer('','all',0,100);
              for(let n=0;n<Math.ceil(a.total/100);n++){
                const v=n?await queryIssuer('','all',n,100):a;
                if(v.total!==a.total)throw Error('unstable page total');
                for(const row of v.items){
                  if(row.provider!=='reference'||row.currency||row.mic!=='XTAI'||row.sourceVerified!==false||row.referenceProvider!=='user_file')throw Error('unverified local market identity');
                  if(ids.has(row.id))throw Error('duplicate in stable paging');
                  ids.add(row.id);traversed++;
                }
              }
              for(const code of codes){
                const v=await queryIssuer(code+'.TW');
                if(v.total!==1||v.items[0].symbol!==code||!v.items[0].name)throw Error('missing exact issuer: '+code);
              }
              const wrong=await queryIssuer('','etfs',0,10);
              if(wrong.total||!wrong.warning.includes('Choose All'))throw Error('source-only issuer classified as ETF');
              return {total:summary.total,report:summary.reportDate,verified:summary.verified,traversed,missingNowFound:codes.length,milliseconds:Math.round(performance.now()-t)};
            }""", codes)
            assert stats["total"] == stats["traversed"] and not stats["verified"] and not offsite and not errors
            print(json.dumps({"width":width,"height":height,"wire_sha256":hashlib.sha256(wire).hexdigest(),"offsite_requests":len(offsite),"page_errors":len(errors),**stats}))
            ctx.close()
        browser.close()
finally:
    server.shutdown()
    server.server_close()
