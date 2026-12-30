# Verify listing coverage independently

These are checks of source records, not a promise of universal market coverage.

Use the same candidate checkout as the app and public reference files from the same observation window. Do not redistribute provider files, add them to the repository, send requests per quote, or use a private account.

| Save as | Authoritative source |
| --- | --- |
| stocks.wire | https://api.twelvedata.com/stocks?format=CSV |
| etf.wire | https://api.twelvedata.com/etf?format=CSV |
| nasdaq.wire | https://www.nasdaqtrader.com/dynamic/SymDir/nasdaqlisted.txt |
| nasdaq-other.wire | https://www.nasdaqtrader.com/dynamic/SymDir/otherlisted.txt |
| taiwan.wire | https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL |

Run: **node scripts/compare-reference-snapshots.mjs . /path/to/observations**

The comparator uses the candidate's actual browsable catalog module and iterates through all selectable pages, not just provider text matches. It compares eligible official Nasdaq, NYSE/American/Arca securities and one Taiwan exchange trading-session file to the selected source's listing identity. The JSON reports exact matching segment and quote currency, aggregate-only/other-venue matches, mismatches, absences and source fingerprints. Missing includes genuine omissions, spelling differences or time differences between sources; do not conclude the security is nonexistent. A session file excludes instruments without a reported close that day. ETF coverage and stock-name heuristics are not a worldwide official census, nor a guarantee that history or intraday/real-time data is entitled. Reference membership and rights to prices are separate.

See [Nasdaq's field definitions](https://www.nasdaqtrader.com/trader.aspx?id=symboldirdefs) and [TWSE's API schema](https://openapi.twse.com.tw/).

## Offline complete-file acceptance, independent of price service

After obtaining the two official-format files you are authorized to use, run:

```sh
cargo build --locked --release -p candel-feed --example verify_us_import
node scripts/check-us-source-parity.mjs target/release/examples/verify_us_import nasdaqlisted.txt otherlisted.txt
node scripts/qa-us-qualified.mjs target/release/examples/verify_us_import nasdaqlisted.txt otherlisted.txt
```

On Windows use the example's `.exe`. No provider request, price, historical coverage, exchange currency or market-data entitlement is derived by this check. It walks every 100-row page in the native API and every item in the browser import, compares both to the official MIC/segment, ACT symbol, security name (trimmed outer whitespace only) and explicit ETF flag, and verifies importer categories agree. Foreign/unknown market codes, contradictory identities or upstream format changes are not silently treated as a perfect result.

In the two 2026-12-28 14:01 editions (timezone unspecified in the footer), 5,577/5,577 non-test Nasdaq-listed and 7,686/7,686 other-listed records matched, including all 32 Texas Stock Exchange records. Exactly 38 flagged test issues were excluded. All 13,263 preserved no supplied trading currency and no implied price access. This is coverage *of these two files* including unclassified non-ETF issues, not 13,263 newly priced stocks or a census of all US equities.


The separate spelling census tests exact ACT, CQS and Nasdaq spellings through the browser file index and the public native search and paging APIs. In the 2026-12-29 15:41 editions (no timezone supplied), all 13,262 identifiable non-test entries matched. The census independently verified 14,202 distinct venue-qualified source spellings and 5,573 operating-MIC lookups, retaining the actual Nasdaq segment in each result. A further ambiguous, case-folded lookup was withheld on both clients. These are lookups, not new securities or prices. If two issues on a venue differ only in their published capitalization, enter the exact source spelling. An alternate symbol can contain a literal `#`; that does not make it a price request.

## International ticker input is an exact listing lookup

For example, `AIR.NZ` must resolve to the NZX listing of Air New Zealand, not a company on another exchange with the words “air” and “NZ” in its name. `PTT.BK`, `BBCA.JK`, `WALMEX.MX` and `MTN.JO` likewise preserve each source’s ticker, actual venue and supplied unit. A venue-like exchange label without the matching MIC cannot satisfy the suffix. `.SG` here means Stuttgart; Singapore uses `.SI`. A user can always enter the source’s literal `MIC:TICKER`, including punctuation. A native or web `TICKER@MIC` is also supported; single-character suffixes in real JPX tickers such as `1401@F` remain part of the ticker.

The [documented Yahoo input suffixes](https://help.yahoo.com/kb/finance/SLN2310.html) are notation only. [ISO’s MIC register](https://www.iso20022.org/market-identifier-codes) identifies venues; neither source supplies a quote for this lookup. The private, independently parsed reference census from 2026-12-29 21:51–21:52 UTC contained 271,635 eligible identifiable rows. All 87,606 in the 26 additional markets listed in `crates/candel-feed/tests/fixtures/qualified-exchange-notation.tsv` were reopened by the suffix spelling on native and browser search. On web, display names remove outer whitespace; identifiers and currency case are preserved. These numbers measure existing reference records made findable by another spelling, **not additional listings or universally available prices**.

To repeat, capture a current catalog with the native `catalog_check --cache-dir DIR` example, run `python crates/candel-feed/tests/reference_oracle.py DIR`, then `node scripts/qa-qualified-corpus.mjs DIR` and the opt-in `reference_corpus` native test using `CANDEL_REFERENCE_CORPUS_DIR=DIR`. Keep directory files private.

### Incomplete issuer records are not a price source

When a commercial provider reports a ticker without a usable venue, a qualified search says so. It does not silently assign the venue, quote the instrument or substitute another issuer. To check a US listing independently, open **US exchange directory file** in the web desk (or load the official files in the native directory), and enter the exact symbol. This is a separate, local metadata source. A compact, unmapped dotted spelling now searches for the literal source ticker instead of fuzzy matching fragments against unrelated companies.

In the 2026-12-29 vendor snapshot there were four US ETF records with both venue fields missing. The separate US exchange file supplied four exact ticker/name/ETF-flag matches on TXSE. They are searchable in that independent file as reference-only, with no supplied quote currency or price access; nothing was added to the vendor’s price routing. Check current files with `node scripts/qa-unresolved-us-venues.mjs PATH_TO_catalog_check DIR nasdaqlisted.txt otherlisted.txt`. A later feed may add or remove a record. In the same editions, reading both published spellings of “American depositary/depository shares” restored 17 explicitly described shares to the stock-name filter; six explicitly when-issued descriptions stayed discoverable in All as conditional issues, not plain stocks. A description is not a guarantee of current trading status.


For a compiled daemon, `python scripts/qa-qualified-node.py --daemon PATH --cache-dir DIR` checks the real loopback listing endpoint using a fresh disposable data directory. Optionally add `--unresolved-venues MIC:TICKER ...` using absences independently confirmed for the same source edition, not assumed permanent. `tests/site/qualified_notation_journey.py` opens both shipping interfaces in an isolated browser, using a local replay of the two real reference downloads and actual local file inputs; it is not evidence that a remote public website was deployed or that providers allow production redistribution.

### Provider classes are not an exchange security master

An independent private reading of the [NZX Main Board](https://www.nzx.com/markets/NZSX) on 2026-12-29 at 22:12 UTC found 177 instrument links; 160 had an exact XNZE ticker in the 21:52 vendor snapshot. The remaining 17 are mixed instrument types, not 17 proven missing ordinary shares. The [Debt Market](https://www.nzx.com/markets/NZDX) had 136 different instrument codes; 115 were labeled Common Stock by the vendor. NZX itself identifies [ABB100](https://www.nzx.com/instruments/ABB100) as a corporate bond. The raw provider record is preserved, **not certified as equity**. Check both boards before using it. To reproduce privately, compare distinct instrument-link codes on the two official market pages to exact `mic == XNZE` and symbol in the timestamped local oracle. Count the raw reported type separately. Do not copy board records, prices or a static correction list into the product.

Reproduce without a network request: `python scripts/qa-nzx-reference-files.py authorized-main-board.html authorized-debt-board.html DIR/identity-oracle.tsv`. The output contains aggregate counts and input fingerprints, not a redistributable universe.

### Published TPEx rows and commercial XTAI labels are not interchangeable

For the 2026-12-29 Taiwan editions, the independent Taipei Exchange (ROCO) report and Taiwan Stock Exchange (XTAI) report expose a concrete venue contradiction, not a spelling alias. The commercial provider put all 877 separately published positive-close four-digit TPEx codes under XTAI, with none of those 877 under ROCO in that snapshot. The application preserves those raw provider identities as reference only rather than changing the venue or taking a price from a different exchange. Native exact ROCO and .TWO queries display the separately published original name, date and code when present; both desks link the filtered dated report. A daily row is not a class, quote entitlement, intraday feed or investment recommendation. Compare the licensed [Taipei Exchange dataset](https://data.gov.tw/en/datasets/11370) and [TWSE dataset](https://data.gov.tw/en/datasets/11549).
