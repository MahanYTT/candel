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
