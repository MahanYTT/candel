#!/usr/bin/env python3
"""Real self-hosted mobile account and offline-shell check.

Usage: python apps/candel-daemon/tests/browser_account_smoke.py --daemon <built executable>
Requires Python Playwright and its Chromium (or --browser-executable).
The server has disposable state, fresh browser context, a loopback-only SMTP
receiver and no inherited credentials or market-data keys. No real mail,
brokerage, trading, or user profile is used.
"""
import argparse
import contextlib
import json
import os
import pathlib
import queue
import re
import socket
import socketserver
import subprocess
import tempfile
import threading
import time
import urllib.request
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright


class TestSMTP(socketserver.StreamRequestHandler):
    def handle(self):
        if self.client_address[0] != "127.0.0.1":
            raise ValueError("fixture requires local client")
        self.request.settimeout(8)
        self.wfile.write(b"220 localhost fixture\r\n")
        body = False
        code = None
        for line in self.rfile:
            if len(line) > 16384:
                raise ValueError("unexpected oversized test mail")
            if body:
                if line.rstrip() != b".":
                    m = re.fullmatch(rb"Subject: ([0-9]{6}) is your Candel verification code", line.rstrip())
                    if not m:
                        m = re.fullmatch(rb"Recovery code: ([0-9]{8})", line.rstrip())
                    if m:
                        code = m[1].decode("ascii")
                    continue
                if code is None:
                    raise ValueError("test mail has no verification code")
                self.server.codes.put(code)
                body = False
                reply = b"250 message accepted\r\n"
            elif line.startswith((b"EHLO ", b"MAIL FROM:", b"RCPT TO:")):
                reply = b"250 OK\r\n"
            elif line.rstrip() == b"DATA":
                reply = b"354 enter data\r\n"
                body = True
            elif line.rstrip() == b"QUIT":
                return
            else:
                raise ValueError("unexpected SMTP step")
            self.wfile.write(reply)


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


@contextlib.contextmanager
def serve(daemon, state, port, smtp, public_demo=False):
    env = {k: os.environ[k] for k in ("PATH","SystemRoot","WINDIR","TEMP","TMP","TMPDIR") if k in os.environ}
    env.update(CANDEL_DATA_DIR=str(state), CANDEL_BIND=f"127.0.0.1:{port}", TOKIO_WORKER_THREADS="2")
    if public_demo:
        env["TWELVE_DATA_API_KEY"]="demo" # public vendor example, not an operator secret
    if smtp is not None:
        env.update(CANDEL_MAILCOW_HOST="127.0.0.1", CANDEL_MAILCOW_PORT=str(smtp),
                   CANDEL_MAILCOW_TLS_MODE="plain", CANDEL_MAILCOW_FROM="test-sender@example.test")
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    with subprocess.Popen([str(daemon)], cwd=state, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=flags) as child:
        try:
            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
            origin=f"http://127.0.0.1:{port}"
            for _ in range(120):
                if child.poll() is not None:
                    raise RuntimeError("private node stopped before readiness")
                try:
                    with opener.open(origin+"/health", timeout=1) as r:
                        assert json.load(r)["capabilities"]["browser_cookie_sessions"] is True
                    break
                except OSError:
                    time.sleep(.05)
            else:
                raise RuntimeError("private node did not report readiness")
            yield origin
        finally:
            child.terminate()
            try:
                child.wait(5)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


def text_appears(page, part):
    page.wait_for_function("(s)=>document.querySelector('#account-state').textContent.toLowerCase().includes(s)", arg=part.lower(),timeout=15000)


def expose_account_pins(page):
    panel=page.locator("#account-pins-panel")
    panel.wait_for(state="visible",timeout=10000)
    if panel.evaluate("(p)=>p.tagName==='DETAILS'&&!p.open"):panel.locator(":scope > summary").click()

def pin_status(page,s):
    page.wait_for_function("(s)=>document.querySelector('#account-pin-state').textContent.toLowerCase().includes(s)",arg=s.lower(),timeout=10000)

def run(daemon, browser_executable):
    with tempfile.TemporaryDirectory(prefix="candel-node-browser-test-") as tmp, \
            socketserver.ThreadingTCPServer(("127.0.0.1", 0), TestSMTP) as mail, \
            sync_playwright() as pw:
        mail.daemon_threads = True
        mail.codes = queue.Queue()
        thread=threading.Thread(target=mail.serve_forever, daemon=True)
        thread.start()
        state=pathlib.Path(tmp)
        port=free_port()
        options={"headless":True,"args":["--disable-background-networking","--disable-sync","--no-first-run",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost"]}
        if browser_executable:
            options["executable_path"]=str(browser_executable)
        email="local-fixture@example.test"
        password="Local browser fixture only 2026"
        browser=pw.chromium.launch(**options)
        try:
            ctx=browser.new_context(viewport={"width":390,"height":844},is_mobile=True,has_touch=True)
            ctx.route("**/*",lambda route:route.continue_() if urlsplit(route.request.url).hostname=="127.0.0.1" else route.abort())
            page=ctx.new_page()
            errors=[]
            page.on("pageerror",lambda e:errors.append(str(e)))
            with serve(daemon,state,port,mail.server_address[1]) as base:
                page.goto(base+"/mobile/",wait_until="domcontentloaded")
                page.locator("#account-panel > summary").click()
                text_appears(page,"no active account session")
                page.locator("#auth-mode").select_option("register")
                page.locator("#auth-email").fill(email)
                page.locator("#auth-name").fill("Browser fixture")
                page.locator("#auth-password").fill(password)
                page.locator("#account-do").click()
                text_appears(page,"the node accepted")
                otp=mail.codes.get(timeout=5)
                page.locator("#auth-code").fill(otp)
                page.locator("#account-do").click()
                text_appears(page,"signed in on this node as browser fixture")
                cookie=next(c for c in ctx.cookies() if c["name"]=="candel_session")
                assert cookie["httpOnly"] and cookie["sameSite"]=="Strict" and cookie["path"]=="/api/v1"
                snapshot=page.evaluate("JSON.stringify([Object.entries(localStorage),Object.entries(sessionStorage),document.cookie])")
                assert all(secret not in snapshot for secret in [password,email,cookie["value"],otp])
                assert not page.locator("#auth-password").input_value() and not page.locator("#auth-code").input_value()
                # Choose a reference-only result through the real file input.
                # This tiny source-format fixture exercises a literal ACT symbol;
                # a pin is not evidence that the instrument has a price feed.
                price_calls=[]
                page.on("request", lambda r: price_calls.append(r.url) if
                        urlsplit(r.url).path in ("/api/v1/market/history","/api/v1/market/quote","/api/v1/market/close") else None)
                page.locator("#us-files").set_input_files({
                    "name":"otherlisted.txt","mimeType":"text/plain",
                    "buffer":b"ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol\nABR$D|Fixture Preferred Series D|N|ABRpD|N|100|N|ABR-D\nFile Creation Time: 1228202614:01|||||||"})
                page.locator('#results button[data-symbol="ABR$D"]').click()
                page.locator("#pin").click()
                expose_account_pins(page)
                page.locator("#account-pin-preview").click()
                pin_status(page,"previewed 0 account pin(s), revision 0")
                page.locator("#account-pin-local label").filter(has_text="ABR$D").locator("input").check()
                with page.expect_response(lambda r:r.url.endswith("/api/v1/account/pins") and r.request.method=="PUT",timeout=15000) as changed:
                    page.locator("#account-pin-push").click()
                sent=changed.value.request.post_data_json
                assert changed.value.status==200 and set(sent)=={"owner_id","expected_revision","mode","pins"}
                assert len(sent["pins"])==1 and sent["pins"][0]["symbol"]=="ABR$D"
                assert not price_calls and sent["pins"][0]["market_provider"]=="reference" and sent["pins"][0]["currency"] is None
                assert not any(k in sent["pins"][0] for k in ["name","price","filename","token","referenceName"])
                pin_status(page,"revision 1 with 1 pin(s)")
                page.locator("#pin").click() # local removal, no implicit account change
                assert page.locator('#pins button[data-symbol="ABR$D"]').count()==0
                page.locator("#offline-copy > summary").click()
                page.locator("#offline-save").click()
                page.wait_for_function("()=>/local interface copy is installed/i.test(document.querySelector('#offline-state').textContent)", timeout=15000)
                keys=page.evaluate("async()=>{let out=[];for(let n of await caches.keys())for(let r of await(await caches.open(n)).keys())out.push(new URL(r.url).pathname);return out}")
                assert "/mobile/" in keys and not any(k.startswith("/api/") or k=="/health" for k in keys)
                ctx.set_offline(True)
                text_appears(page,"offline")
                assert page.locator("#account-signout").is_disabled()
                ctx.set_offline(False)
                text_appears(page,"signed in on this node as browser fixture")
            # Deliberately keep this same first-party browser context. Verify the
            # application only claims a session after the restarted node checks it.
            with serve(daemon,state,port,mail.server_address[1]) as base:
                page.reload(wait_until="domcontentloaded")
                if not page.locator("#account-panel").evaluate("(e)=>e.open"):
                    page.locator("#account-panel > summary").click()
                page.locator("#account-check").click()
                text_appears(page,"signed in on this node as browser fixture")
                # A second isolated browser starts signed out. Exercise the
                # actual UI without supplying a bearer/OTP through JS or a
                # synthetic API response, then recheck the first session.
                second=browser.new_context(viewport={"width":1280,"height":850})
                second.route("**/*",lambda route:route.continue_() if urlsplit(route.request.url).hostname=="127.0.0.1" else route.abort())
                recovery=second.new_page()
                recovery.on("pageerror",lambda e:errors.append(str(e)))
                recovery.goto(base+"/app/",wait_until="domcontentloaded")
                recovery.locator("#account-panel > summary").click()
                text_appears(recovery,"no active account session")
                assert recovery.locator("#account-pins-panel").is_hidden()
                recovery.locator("#auth-mode").select_option("login")
                recovery.locator("#auth-email").fill(email);recovery.locator("#auth-password").fill(password)
                recovery.locator("#account-do").click();text_appears(recovery,"signed in on this node as browser fixture")
                expose_account_pins(recovery);recovery.locator("#account-pin-preview").click();pin_status(recovery,"previewed 1 account pin(s), revision 1")
                assert recovery.locator('#pins button[data-symbol="ABR$D"]').count()==0
                recovery.locator("#account-pin-remote label").filter(has_text="ABR$D").locator("input").check()
                recovery.locator("#account-pin-pull").click();pin_status(recovery,"added 1 pin(s) to this browser")
                assert recovery.locator('#pins button[data-symbol="ABR$D"]').count()==1
                expose_account_pins(page);page.locator("#account-pin-preview").click();pin_status(page,"revision 1")
                page.locator("#account-pin-remote label").filter(has_text="ABR$D").locator("input").check()
                page.locator("#account-pin-remove").click();pin_status(page,"revision 2 with 0 pin(s)")
                recovery.locator("#account-pin-remote label").filter(has_text="ABR$D").locator("input").check()
                with recovery.expect_response(lambda r:r.url.endswith("/api/v1/account/pins") and r.request.method=="PUT",timeout=12000) as stale:
                    recovery.locator("#account-pin-remove").click()
                assert stale.value.status==409
                pin_status(recovery,"preview")
                recovery.locator("#account-pin-preview").click();pin_status(recovery,"previewed 0 account pin(s), revision 2")
                recovery.locator("#account-signout").click();text_appears(recovery,"signed out")
                assert recovery.locator("#account-pins-panel").is_hidden() and recovery.locator('#pins button[data-symbol="ABR$D"]').count()==1
                print("PASS rendered account pins: 390px /mobile pushed exact public ID; independent desktop /app pulled after restart, preserved local pin; stale revision 409; no prices, notes or tokens in transfer")
                recovery.locator("#auth-mode").select_option("recovery/request")
                recovery.locator("#auth-email").fill(email)
                recovery.locator("#account-do").click()
                text_appears(recovery,"if this email belongs")
                reset_code=mail.codes.get(timeout=8)
                assert len(reset_code)==8
                new_password="Replacement browser fixture only 2026"
                recovery.locator("#auth-code").fill(reset_code)
                recovery.locator("#auth-password").fill(new_password)
                recovery.locator("#account-do").click()
                text_appears(recovery,"password changed")
                assert not any(c["name"]=="candel_session" for c in second.cookies())
                page.locator("#account-check").click()
                text_appears(page,"no active account session")
                page.locator("#auth-mode").select_option("login")
                page.locator("#auth-email").fill(email)
                page.locator("#auth-password").fill(password)
                page.locator("#account-do").click()
                text_appears(page,"not accepted")
                page.locator("#auth-password").fill(new_password)
                page.locator("#account-do").click()
                text_appears(page,"signed in on this node as browser fixture")
                persisted=recovery.evaluate("JSON.stringify([Object.entries(localStorage),Object.entries(sessionStorage),document.cookie])")
                assert all(secret not in persisted for secret in [new_password,email,reset_code])
                second.close()
                page.locator("#account-signout").click()
                text_appears(page,"signed out")
                assert not any(c["name"]=="candel_session" for c in ctx.cookies())
                page.locator("#account-check").click()
                text_appears(page,"no active account session")
                assert not errors, "uncaught page error on actual node"
                print("PASS actual mobile: registration + loopback SMTP + HttpOnly verification; shell cached without API; offline actions disabled; reconnection, restart, separate 8-digit recovery, other-session revocation, old password rejection, new sign-in and logout verified")
            ctx.close()
        finally:
            browser.close()
            mail.shutdown()
            thread.join(3)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--daemon",type=pathlib.Path,required=True)
    parser.add_argument("--browser-executable",type=pathlib.Path)
    args=parser.parse_args()
    run(args.daemon.resolve(strict=True),args.browser_executable)
