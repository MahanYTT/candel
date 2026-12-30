#!/usr/bin/env python3
"""Verify no future source observations escape through actual rendered chart UI or exported CSV."""
import argparse
from datetime import date, timedelta
import os
from pathlib import Path
import tempfile
from playwright.sync_api import sync_playwright
from browser_smoke import fixtures, serve, wait_text, wait_public_default


def run(browser, url, surface, width):
    ctx = browser.new_context(viewport={"width": width, "height": 850}, accept_downloads=True)
    requests=[]
    ctx.route("**/*", lambda r: fixtures(r, requests))
    page = ctx.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(f"{url}/{surface}/");wait_public_default(page, requests)
    start = date(2020, 1, 1)
    data = ["Date,Open,High,Low,Close,Volume"]
    for i in range(25):
        d = (start + timedelta(days=i)).isoformat()
        v = "" if i < 10 else str(i)
        data.append(f"{d},{100+i},{102+i},{99+i},{101+i},{v}")
    buf = "\n".join(data).encode()
    page.locator("#csv-file").set_input_files({"name":"observed-series.csv","mimeType":"text/csv","buffer":buf})
    wait_text(page, "#price", "125")
    page.locator("#replay").click()
    wait_text(page, "#source-status", "viewing 1 of 25")
    page.locator("details").filter(has=page.locator("#bar-table")).last.locator(":scope > summary").click()
    assert page.locator("#bar-table tr").count() == 1
    assert page.locator("#price").inner_text() == "101"
    assert page.locator("#bar-table tr td").first.inner_text() == "2020-01-01"
    assert page.locator("#ema").is_disabled() and page.locator("#volume").is_disabled()
    wait_text(page, "#study-reading", "Reported volume: 0/1")
    page.locator("#chart").focus()
    page.keyboard.press("ArrowRight")
    wait_text(page, "#observation", "2020-01-02")
    assert page.locator("#bar-table tr").count() == 2
    with page.expect_download() as token:
        page.locator("#export").click()
    download = token.value
    with tempfile.TemporaryDirectory() as tmp:
        dest = Path(tmp) / "observed.csv"
        download.save_as(dest)
        rows = dest.read_text().splitlines()
        assert len(rows) == 3 and rows[0] == data[0] and rows[-1] == data[2], rows
    page.locator("#replay-go").fill("20")
    page.locator("#replay-form button").click()
    wait_text(page, "#observation", "2020-01-20")
    assert not page.locator("#ema").is_disabled() and not page.locator("#volume").is_disabled()
    wait_text(page, "#study-reading", "Reported volume: 10/20")
    page.locator("#chart").focus()
    page.keyboard.press("Home")
    wait_text(page, "#observation", "2020-01-01")
    page.locator("#replay").click()
    wait_text(page, "#price", "125")
    assert page.locator("#replay-controls").is_hidden()
    assert page.locator("#bar-table tr").count() == 25
    assert not errors, errors
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth+1")
    print(surface, width, "replay limited exact price, table, studies and exported data; keyboard and exit verified")
    ctx.close()


if __name__ == "__main__":
    arg = argparse.ArgumentParser(description=__doc__)
    arg.add_argument("--browser", default=os.environ.get("CANDEL_CHROMIUM"))
    args = arg.parse_args()
    with serve() as url, sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True, executable_path=args.browser)
        try:
            run(browser,url,"mobile",320)
            run(browser,url,"app",1440)
        finally:
            browser.close()
