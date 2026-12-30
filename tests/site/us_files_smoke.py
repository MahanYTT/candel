#!/usr/bin/env python3
"""Real browser + real file inputs, entirely in an isolated profile. No quotes, orders or account access."""
import argparse
import os
from pathlib import Path
from playwright.sync_api import sync_playwright
from browser_smoke import fixtures, serve, wait_text, wait_public_default

N_HEAD = "Symbol|Security Name|Market Category|Test Issue|Financial Status|Round Lot Size|ETF|NextShares"
O_HEAD = "ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol"
END = "File Creation Time: 1228202614:01|||||||"


def payload(name, text):
    return {"name": name, "mimeType": "text/plain", "buffer": text.encode()}


def run(browser, url, page_name="mobile", files=None):
    ctx = browser.new_context(viewport={"width": 390 if page_name == "mobile" else 1440, "height": 850})
    page = ctx.new_page()
    tracked, errors = [], []
    page.on("pageerror", lambda e: errors.append(str(e)))
    ctx.route("**/*", lambda route: fixtures(route, tracked))
    page.goto(f"{url}/{page_name}/")
    wait_public_default(page, tracked)
    input_ = page.locator("#us-files")
    input_.locator("xpath=ancestor::details").first.locator(":scope > summary").evaluate("e => { if (!e.parentNode.open) e.click() }")
    page.locator("summary").filter(has_text="US exchange directory file").evaluate("e => { if (!e.parentNode.open) e.click() }")
    calls = len(tracked)
    if files:
        input_.set_input_files([str(Path(p).resolve(strict=True)) for p in files])
    else:
        listed = "\n".join([N_HEAD] + [f"Q{n:02}|Sample {n} Common Stock|Q|N|N|100|N|N" for n in range(40)] + [END])
        other = "\n".join([O_HEAD, "ABR$D|Example Preferred Series D|N|ABRpD|N|100|N|ABR-D",
                           "ETFZ|Example ETF|P|ETFZ|Y|100|N|ETFZ", END])
        input_.set_input_files([payload("nasdaqlisted.txt", listed), payload("otherlisted.txt", other)])
    wait_text(page, "#us-state", "source-identified listings")
    wait_text(page, "#search-status", "Imported US directory")
    total = page.locator("#search-status").inner_text()
    assert page.locator("#results button").count() == 30
    page.locator("#next-page").click()
    wait_text(page, "#page-count", "Page 2")
    page.locator("#query").fill("XNYS:ABRpD")
    wait_text(page, "#search-status", "1 match.")
    page.locator('#results button[data-symbol="ABR$D"]').click()
    wait_text(page, "#chart-notice", "does not establish a chart price source")
    assert page.locator("#reload").is_disabled()
    assert page.locator("#frames button").count() == 0
    page.locator("#pin").click()
    state = page.evaluate("JSON.parse(localStorage.getItem('candel.pins.v2'))")
    assert state[-1]["symbol"] == "ABR$D" and state[-1]["provider"] == "reference" and not state[-1]["currency"]
    input_.set_input_files(payload("otherlisted.txt", O_HEAD + "\nmissing footer"))
    wait_text(page, "#us-state", "No replacement")
    assert page.locator('#results button[data-symbol="ABR$D"]').count() == 1
    page.locator("#forget-us").click()
    wait_text(page, "#us-state", "removed from this tab")
    assert page.locator("#query").input_value() == ""
    assert len(tracked) == calls, (tracked, calls)
    assert not errors, errors
    print(page_name, total, "No provider/stock-price requests during file selection, search, pin, failure or removal.")
    ctx.close()


if __name__ == "__main__":
    arg = argparse.ArgumentParser(description=__doc__)
    arg.add_argument("--browser", default=os.environ.get("CANDEL_CHROMIUM"))
    arg.add_argument("--existing-public-files", nargs=2, metavar=("NASDAQ", "OTHER"), help="optional owner-supplied original NasdaqTrader files")
    options = arg.parse_args()
    with serve() as url, sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True, executable_path=options.browser)
        try:
            for surface in ("mobile", "app"):
                run(browser, url, surface, options.existing_public_files)
        finally:
            browser.close()
